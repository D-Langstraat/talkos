// ============================================================================
// File: talkos-core/src/core/assistant/launch.rs
// Module: Launching (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Opens apps, files and pages, and sees that they open.
//
//   - Why: a program that starts isn't a window yet, and "it's opening" is
//     worth nothing when none comes. So where the desktop says which windows
//     there are, Paco waits for the new one and brings it to the front.
//   - When none comes, he starts the app's own command, and when that fails
//     too, he says so and why.
//   - Limit: a desktop that doesn't tell its windows only shows errors that
//     come at once.
// ============================================================================

use super::engine::Assistant;
use super::everyday;
use super::reply::{OnScreen, Reply};
use super::windows::{self, Window};
use crate::core::desktop::apps::{self, App};
use crate::core::exec::door;
use crate::core::exec::journal::Record;
use crate::core::exec::plan::quote;
use crate::core::exec::runner::{self, Outcome};
use crate::core::exec::whole_screen::in_a_terminal;
use crate::core::files::media;
use crate::t;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long a window may take. A browser on a cold start needs a while.
pub(super) const PATIENCE: Duration = Duration::from_secs(20);
/// Shorter where another way is left to try.
const FIRST_TRY: Duration = Duration::from_secs(4);
/// The pause between two looks at the windows.
const BETWEEN_LOOKS: Duration = Duration::from_millis(120);

/// What was seen after something was started.
#[derive(Debug, PartialEq)]
enum Seen {
    /// Its window is there.
    Window(u64),
    /// The program ended with an error, and what it said.
    Failed(i32, String),
    /// It runs, or at least nothing went wrong, but no window came.
    NoWindow,
    /// This desktop doesn't tell.
    Unknown,
}

/// The file where a program that was started leaves its last words, in the
/// folder that lives as long as they are signed in. A second file beside it,
/// with the ending "exit", gets the code it ended with. Both go when this
/// value is dropped.
struct Notes(PathBuf);

// ============================================================================
// Internal Helpers: Starting a Program
// ============================================================================

impl Notes {
    /// Picks a name that no other start uses. The file is not made here.
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = crate::core::paths::runtime_dir();
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(folder.join(format!("talkos-start-{}-{number}", std::process::id())))
    }

    /// Returns the code the program ended with, or None while it still runs.
    fn ended(&self) -> Option<i32> {
        let text = std::fs::read_to_string(self.0.with_extension("exit")).ok()?;
        text.trim().parse().ok()
    }

    /// Returns what the program said, without space around it.
    fn words(&self) -> String {
        std::fs::read_to_string(&self.0)
            .unwrap_or_default()
            .trim()
            .to_string()
    }
}

impl Drop for Notes {
    /// Deletes both files. Rust calls this by itself when the value is no
    /// longer used.
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("exit"));
    }
}

/// Returns the words before a command that give a program its own place among
/// the user's programs, as the desktop gives each app. So it neither goes when
/// TalkOS restarts nor stays behind after a log out.
///
/// `id` is the name of the app, and signs that such a name can't have become
/// "_". `as_it_is` keeps a `${name}` in the command for Bash to read.
fn in_its_own_scope(id: &str, as_it_is: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() || "._".contains(c) {
            true => c,
            false => '_',
        })
        .collect();
    format!("systemd-run --user --scope --quiet --collect{as_it_is} --slice=app.slice --unit=app-talkos-{id}-$$.scope --")
}

/// Returns a command that starts a program by itself, and notes how it ends and
/// what it said by then in the file `notes`.
fn noted(scope: &str, command: &str, notes: &Path) -> String {
    // "$0" is the file for the notes. The first 4000 bytes are kept, and the
    // rest is read and thrown away, so that the program never waits for a
    // reader. The code is only written while the file is there, so nothing is
    // left behind once nobody waits any more.
    let script = format!(
        "{command} > >(head -c 4000 > \"$0\"; cat > /dev/null) 2>&1; s=$?; \
         [ -e \"$0\" ] && echo $s > \"$0.exit\""
    );
    let place = quote(&notes.to_string_lossy());
    format!(
        ": > {place} && setsid -f {scope} bash -c {} {place} >/dev/null 2>&1 </dev/null",
        quote(&script)
    )
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Opens an application and returns how it went.
    pub(super) fn launch_app(&mut self, app: &App) -> Reply {
        self.open_it(&app.name, Some(app), None)
    }

    /// Opens a file, folder or address in its usual program. `name` is what it is
    /// called in the answer.
    pub(super) fn launch_target(&mut self, name: &str, target: &str) -> Reply {
        if target.starts_with('/') {
            self.at_hand.note(Path::new(target));
            if let Some(reply) = self.by_what_is_in_it(name, Path::new(target)) {
                return reply;
            }
        }
        self.open_it(name, None, Some(target))
    }

    /// Runs a command that opens something of its own.
    pub(super) fn launch(&mut self, name: &str, command: &str) -> Reply {
        let before = self.window_list();
        let started = Instant::now();
        let outcome = self.run_quietly(command);
        let seen = match outcome.success() {
            true => self.wait_for(before.as_deref(), None, None, FIRST_TRY),
            false => failed(&outcome),
        };
        // It may have changed the page of a window that was there.
        self.say_how(name, command, &seen, started)
    }

    /// Opens a page of the desktop's settings. Returns whether it is to be seen
    /// yet, or the answer that says what went wrong.
    pub(super) fn bring_up(&mut self, name: &str, command: &str) -> Result<bool, Box<Reply>> {
        let before = self.window_list();
        let started = Instant::now();
        let outcome = self.run_quietly(command);
        // Settings may be open already, and then only turns to the page.
        let settings = (self.parts.apps)()
            .into_iter()
            .find(|app| app.id == "org.gnome.Settings");
        let seen = match outcome.success() {
            true => self.wait_for(before.as_deref(), settings.as_ref(), None, FIRST_TRY),
            false => failed(&outcome),
        };
        let reply = self.say_how(name, command, &seen, started);
        match seen {
            Seen::Failed(..) => Err(Box::new(reply)),
            seen => Ok(!matches!(seen, Seen::NoWindow)),
        }
    }

    /// Runs a command where it can draw: in a terminal window of its own, or in
    /// our window, when they asked from there and the settings allow it.
    ///
    /// `agreed` says that they saw the command and what it does to a folder, and
    /// said yes.
    pub(super) fn launch_in_a_terminal(
        &mut self,
        program: &str,
        command: &str,
        folder: &Path,
        agreed: bool,
        in_the_window: bool,
    ) -> Reply {
        // In there nothing of ours looks at it any more, so the last check comes
        // before it starts.
        let home = self.parts.home.clone();
        let checked = match door::check(command, folder, &home, agreed) {
            Ok(checked) => checked,
            Err(fallen) => return Reply::sorry(fallen.why()).details(command.to_string()),
        };
        if in_the_window && !self.settings.window.programs_apart {
            return Reply {
                screen: Some(OnScreen {
                    name: program.to_string(),
                    line: checked.command().to_string(),
                    typed: None,
                    folder: folder.to_path_buf(),
                }),
                ..Reply::say(t!("drawn.was_here", name = program))
            };
        }
        let before = self.window_list();
        let started = Instant::now();
        let line = in_a_terminal(&checked, folder);
        let seen = self.start(program, &line, before.as_deref(), None, PATIENCE);
        // They see the command, and not how a terminal is opened.
        if let Some(last) = self.ran.borrow_mut().last_mut() {
            *last = command.to_string();
        }
        match &seen {
            Seen::Failed(..) | Seen::NoWindow => self.say_how(program, command, &seen, started),
            _ => Reply::say(t!("launch.needs_a_whole_screen_to_draw", program = program))
                .stepping_aside(),
        }
    }

    /// Opens a terminal with something at its prompt. Nothing runs there yet.
    pub(super) fn launch_with_text(&mut self, line: &str) -> Reply {
        let name = t!("launch.the_terminal");
        let before = self.window_list();
        let started = Instant::now();
        let seen = self.start("terminal", line, before.as_deref(), None, PATIENCE);
        if let Some(last) = self.ran.borrow_mut().last_mut() {
            *last = t!("launch.opened_a_terminal").to_string();
        }
        match &seen {
            Seen::Failed(..) | Seen::NoWindow => self.say_how(name, line, &seen, started),
            _ => Reply::say(t!("typed_in.it_stands_there")).stepping_aside(),
        }
    }

    /// Opens an address in this browser.
    pub(super) fn launch_in(&mut self, name: &str, app: &App, address: &str) -> Reply {
        self.open_it(name, Some(app), Some(address))
    }

    /// Starts an app with its own command, with what it opens already in it.
    pub(super) fn launch_own(&mut self, name: &str, app: &App, command: &str) -> Reply {
        let before = self.window_list();
        let started = Instant::now();
        let seen = self.start(&app.id, command, before.as_deref(), Some(app), PATIENCE);
        self.say_how(name, command, &seen, started)
    }

    /// Opens an app, something in its usual program, or something in a certain
    /// app. At least one of `app` and `target` is there.
    fn open_it(&mut self, name: &str, app: Option<&App>, target: Option<&str>) -> Reply {
        let before = self.window_list();
        let started = Instant::now();
        // An app starts with its own command. The other way goes through a
        // service of the desktop, which says yes and may still do nothing.
        // One that runs as a service already would open a terminal in the
        // folder of that service, which is the top of the system.
        let is_terminal = |app: &&App| app.categories.iter().any(|c| c == "TerminalEmulator");
        let at_home = app
            .filter(is_terminal)
            .filter(|_| target.is_none())
            .map(|app| super::open_parts::in_that_folder(app, &self.parts.home.to_string_lossy()));
        let own = app.and_then(|app| apps::own_command(app, target));
        if let Some(command) = own.map(|own| at_home.unwrap_or(own)) {
            let id = app.map_or("app", |app| app.id.as_str());
            let seen = self.start(id, &command, before.as_deref(), app, PATIENCE);
            if seen != Seen::Unknown {
                return self.say_how(name, &command, &seen, started);
            }
            return Reply::say(t!(
                "launch.opening",
                name = name,
                place = std::mem::take(&mut self.opens_in)
            ))
            .stepping_aside();
        }
        let usual = match (app, target) {
            (Some(app), None) => apps::launch_command(app),
            (Some(app), Some(target)) => {
                format!("{} {}", apps::launch_command(app), quote(target))
            }
            (None, target) => apps::open_command(target.unwrap_or_default()),
        };
        let scope = self.scope(app.map_or("open", |app| app.id.as_str()));
        let command = usual.replacen(
            "gio ",
            &format!("{scope} gio ").trim_start().replace("  ", " "),
            1,
        );
        let outcome = self.run_quietly(&command);
        let seen = match outcome.success() {
            true => self.wait_for(before.as_deref(), app, None, FIRST_TRY),
            false => failed(&outcome),
        };
        if matches!(seen, Seen::NoWindow | Seen::Failed(..)) && before.is_some() {
            let usual = target.and_then(|target| self.usual_app_for(target));
            if let (Seen::NoWindow, Some(app)) = (&seen, &usual) {
                // It is there and shows the same as before, or it is slow.
                // Asking for the page a second time would open it twice.
                if self.is_running(app) {
                    let seen = self.wait_for(before.as_deref(), Some(app), None, PATIENCE);
                    return self.say_how(name, &command, &seen, started);
                }
            }
            let direct = usual.and_then(|app| Some((apps::own_command(&app, target)?, app)));
            if let Some((command, app)) = direct {
                self.log("WARN", &format!("no window for {name}, trying {}", app.id));
                let seen = self.start(&app.id, &command, before.as_deref(), Some(&app), PATIENCE);
                return self.say_how(name, &command, &seen, started);
            }
        }
        self.say_how(name, &command, &seen, started)
    }

    /// Starts a program of its own and returns what came of it. `before` are the
    /// windows that were open, and `patience` is how long to wait for a new one.
    fn start(
        &mut self,
        id: &str,
        command: &str,
        before: Option<&[Window]>,
        app: Option<&App>,
        patience: Duration,
    ) -> Seen {
        let notes = Notes::new();
        let scope = self.scope(id);
        let outcome = self.look_up(&noted(&scope, command, &notes.0));
        self.ran.borrow_mut().push(command.to_string());
        if !outcome.success() {
            return failed(&outcome);
        }
        self.wait_for(before, app, Some(&notes), patience)
    }

    /// Returns the words that give a program a place of its own, or an empty text
    /// where that doesn't work. This is tried once and then remembered.
    fn scope(&mut self, id: &str) -> String {
        const AS_IT_IS: &str = " --expand-environment=no";
        let works = *self.scopes.get_or_insert_with(|| {
            // Before systemd 254 there is no such option, and no need for it.
            let start = "systemd-run --user --scope --quiet --collect";
            let probe =
                format!("{start}{AS_IT_IS} echo as it is 2>/dev/null || {start} true 2>/dev/null");
            let outcome = self
                .parts
                .runner
                .run(&probe, &self.parts.home, Duration::from_secs(3));
            let option = match outcome.stdout.contains("as it is") {
                true => AS_IT_IS,
                false => "",
            };
            outcome.success().then_some(option)
        });
        works.map_or(String::new(), |option| in_its_own_scope(id, option))
    }

    /// Returns the open windows, or None where the desktop doesn't tell.
    fn window_list(&self) -> Option<Vec<Window>> {
        if !self.parts.desktop.has_preferences() {
            return None;
        }
        let outcome = self.look_up(&windows::list_command());
        (outcome.success() && outcome.stdout.trim_start().starts_with('('))
            .then(|| windows::read_windows(&outcome.stdout))
    }

    /// Waits until a window comes, the program fails or the time is over, and
    /// returns which of these it was. A new window is brought to the front,
    /// unless it goes to another desktop.
    fn wait_for(
        &self,
        before: Option<&[Window]>,
        app: Option<&App>,
        notes: Option<&Notes>,
        patience: Duration,
    ) -> Seen {
        let started = Instant::now();
        let patience = patience.min(self.patience);
        let Some(before) = before else {
            // Without windows to see, at least an error shows.
            let Some(notes) = notes.filter(|notes| notes.0.exists()) else {
                return Seen::Unknown;
            };
            while started.elapsed() < patience.min(Duration::from_millis(700)) {
                if let Some(code) = notes.ended().filter(|code| *code != 0) {
                    return Seen::Failed(code, notes.words());
                }
                std::thread::sleep(BETWEEN_LOOKS);
            }
            return Seen::Unknown;
        };
        loop {
            let now = self.window_list().unwrap_or_default();
            let ended = notes.and_then(Notes::ended);
            if let Some(code) = ended.filter(|code| *code != 0) {
                return Seen::Failed(code, notes.map(Notes::words).unwrap_or_default());
            }
            // One that wasn't there, or that shows something else now.
            let new = now.iter().find(|w| {
                before
                    .iter()
                    .find(|old| old.id == w.id)
                    .is_none_or(|old| app.is_none() && old.title != w.title)
            });
            // An app that was open already may show what was asked for in its
            // old window. That only counts once the start is over, or after a
            // quarter of the time, so that a new window goes first.
            let was_open = app.and_then(|app| now.iter().find(|w| w.app == app.name));
            // An app with one window for everything hands over to that one.
            let handed_over =
                was_open.filter(|_| ended.is_some() || started.elapsed() > patience / 4);
            if let Some(window) = new.or(handed_over) {
                // Bringing it up would take them to the desktop it went to.
                if !self.opens_elsewhere {
                    self.look_up(&windows::act_command(window.id, "show"));
                }
                return Seen::Window(window.id);
            }
            if started.elapsed() >= patience || runner::stopping() {
                return Seen::NoWindow;
            }
            std::thread::sleep(BETWEEN_LOOKS);
        }
    }

    /// Returns whether a program of this app runs for this user.
    fn is_running(&self, app: &App) -> bool {
        let mut letters = app.program.chars();
        let Some(first) = letters.next() else {
            return false;
        };
        // Written so that it doesn't find the shell that asks.
        let pattern = format!("[{first}]{}", letters.as_str());
        self.look_up(&format!("pgrep -u \"$(id -u)\" -f -- {}", quote(&pattern)))
            .success()
    }

    /// Returns the app that the desktop opens a file, folder or address with, or
    /// None when it has none.
    pub(super) fn usual_app_for(&self, target: &str) -> Option<App> {
        let kind = match target.split_once(':') {
            _ if Path::new(target).is_dir() => "inode/directory".to_string(),
            Some(("trash", _)) => "inode/directory".to_string(),
            Some((scheme, _)) if !target.starts_with('/') => format!("x-scheme-handler/{scheme}"),
            _ => {
                let info = self.look_up(&format!(
                    "gio info -a standard::content-type -- {}",
                    quote(target)
                ));
                let kind = info.stdout.split_once("standard::content-type:")?.1;
                kind.split_whitespace().next()?.to_string()
            }
        };
        // A sound or film of a rare kind has no program of its own, and still
        // plays in the one for all the others. One whose first bytes say
        // nothing is what its name says, or it would open in the text editor.
        let by_name = media::kind_of(Path::new(target));
        let (like, says_nothing) = match (kind.split_once('/'), by_name) {
            (Some(("audio", _)), _) => (Some("audio/mpeg"), false),
            (Some(("video", _)), _) => (Some("video/mp4"), false),
            (Some(("application", _)), Some(media::Kind::Audio)) => (Some("audio/mpeg"), true),
            (Some(("application", _)), Some(media::Kind::Video)) => (Some("video/mp4"), true),
            _ => (None, false),
        };
        (!says_nothing)
            .then_some(kind)
            .and_then(|kind| self.app_for_kind(&kind))
            .or_else(|| self.app_for_kind(like?))
    }

    /// Returns the app for a kind of file, such as "text/plain". The first line
    /// of what `gio mime` prints ends with its name.
    fn app_for_kind(&self, kind: &str) -> Option<App> {
        let answer = self.look_up(&format!("LC_ALL=C gio mime {}", quote(kind)));
        let id = answer
            .stdout
            .lines()
            .next()?
            .rsplit(' ')
            .next()?
            .strip_suffix(".desktop")?
            .to_string();
        (self.parts.apps)().into_iter().find(|app| app.id == id)
    }

    /// Returns an answer that says what really came of it, and notes it down.
    fn say_how(&mut self, name: &str, command: &str, seen: &Seen, started: Instant) -> Reply {
        let place = std::mem::take(&mut self.opens_in);
        let took = started.elapsed().as_millis();
        self.log(
            if matches!(seen, Seen::Failed(..)) {
                "WARN"
            } else {
                "INFO"
            },
            &format!("open {name}: {seen:?} after {took} ms"),
        );
        let capital = name
            .strip_prefix("your ")
            .map_or(name.to_string(), |rest| t!("launch.your", rest = rest));
        let capital = capital
            .strip_prefix("the ")
            .map_or(capital.clone(), |rest| t!("launch.the", rest = rest));
        // The name of a file stays as it is written.
        let capital = match capital.starts_with("a ") {
            true => everyday::capital(&capital),
            // A page of the settings is no name.
            false if name.ends_with(" settings") => everyday::capital(&capital),
            false => capital,
        };
        match seen {
            Seen::Unknown => {
                Reply::say(t!("launch.opening", name = name, place = place)).stepping_aside()
            }
            // Exactly what was asked for stands there, so there is no more to
            // say about it.
            Seen::Window(_) if names_it(&self.asked_for, &format!("{capital}{place}")) => {
                Reply::say(t!("launch.opened")).stepping_aside()
            }
            Seen::Window(_) => {
                Reply::say(t!("launch.is_open", capital = capital, place = place)).stepping_aside()
            }
            Seen::NoWindow => {
                self.on_its_way = true;
                Reply::sorry(t!("launch.is_on_its_way_but_i", capital = capital))
            }
            Seen::Failed(code, words) => {
                let outcome = Outcome {
                    exit_code: Some(*code),
                    stderr: words.clone(),
                    ..Outcome::default()
                };
                let record = Record::new(command, &self.parts.home, &outcome);
                self.parts.journal.append(&record);
                let why = words.lines().rev().find(|line| !line.trim().is_empty());
                let why = why.map_or(String::new(), |why| t!("launch.it_says", why = why.trim()));
                Reply::sorry(t!("launch.didnt_open", capital = capital, why = why))
                    .details(format!("$ {command}\nexit code {code}\n{words}"))
                    .choice(t!("launch.what_went_wrong"), "what went wrong")
            }
        }
    }
}

// ============================================================================
// Internal Helpers: Saying How It Went
// ============================================================================

/// Turns a command that failed into what was seen.
fn failed(outcome: &Outcome) -> Seen {
    Seen::Failed(
        outcome.exit_code.unwrap_or(-1),
        outcome.stderr.trim().to_string(),
    )
}
/// Returns whether every word of the name was said, small words aside.
fn names_it(asked: &str, name: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !["the", "a", "your", "my", "in", "for"].contains(w))
            .map(str::to_string)
            .collect()
    };
    let asked = words(asked);
    words(name).iter().all(|word| asked.contains(word))
}

// END OF FILE
