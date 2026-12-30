//! One window at a time: the quick key opens it, and closes it again.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};

use std::time::Duration;

use iced::futures::channel::mpsc;
use talkos_core::core::assistant::windows;
use talkos_core::core::desktop::key_list;
use talkos_core::core::paths;
use talkos_core::core::text::shorten;
use talkos_core::t;
use talkos_service::client::Client;
use talkos_service::who::Caller;

/// For the window that takes the place of this one.
pub fn make_room() {
    let _ = std::fs::remove_file(paths::socket_path().with_file_name("talkos-overlay.sock"));
}

/// What the window is called for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    /// From someone who has no say here.
    Nothing,
    /// The quick key.
    Key,
    /// "TalkOS settings" in the list of apps.
    Settings,
    /// Files that were let go over the window or over the taco in the dock.
    Here(Vec<String>),
    /// Files that are held over the window, and `None` when they are gone.
    Over(Option<Vec<String>>),
    /// A key of the person's own: these words, as if they were typed.
    Say(String),
    /// Words from somewhere else. They wait in the line for Enter.
    Write(String),
    /// From the menu on the taco: what was copied, and whether it goes right
    /// away. `None` when there was nothing, or only a picture.
    Paste(Option<String>, Then),
    /// Typed in the line that the taco opens over any desktop. Whoever typed
    /// it stays there.
    Ask(Asked),
}

/// What was handed over, and what is to be done with it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asked {
    pub files: Vec<String>,
    /// Empty when it was text that was copied, and nothing was typed.
    pub words: String,
    pub text: String,
}

impl Asked {
    /// As one message, the words before what they are about.
    pub fn says(&self) -> String {
        let both = [self.words.trim(), self.text.trim()];
        let both: Vec<&str> = both.into_iter().filter(|one| !one.is_empty()).collect();
        both.join("\n\n")
    }

    /// How many files there are, their names, the words in a line of their
    /// own, and the text.
    fn read<'a>(mut lines: impl Iterator<Item = &'a str>) -> Option<Self> {
        let count = lines.next()?.parse().ok()?;
        let files: Vec<String> = lines.by_ref().take(count).map(str::to_string).collect();
        let words = lines.next()?.to_string();
        let text = lines.collect::<Vec<_>>().join("\n");
        let asked = Self { files, words, text };
        (!asked.says().is_empty()).then_some(asked)
    }
}

/// What happens with what was pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// It waits for Enter.
    Wait,
    /// As if Enter was pressed.
    Go,
    /// There was a picture, and nothing to type.
    IsAPicture,
}

/// What a key of theirs says goes at once, since that key was their own idea.
/// The same words from any other program wait in the line, and so does what
/// asks for the rights of an administrator.
pub fn by_a_key(words: String) -> Press {
    let printed = said_by("sh", &["-c", key_list::OWN_ONES]);
    let is_admin = words.split_whitespace().any(|word| word == "sudo");
    match !is_admin && key_list::a_key_says(&printed, &words) {
        true => Press::Say(words),
        false => Press::Write(words),
    }
}

/// If a window is open, tell it what is wanted and return `None`: it closes
/// for the key when it can be typed in. Otherwise become the window, and hear
/// about later presses.
pub fn first_or_tell(press: &Press) -> Option<mpsc::UnboundedReceiver<Press>> {
    let path = paths::socket_path().with_file_name("talkos-overlay.sock");
    let tells = match press {
        Press::Key | Press::Nothing => None,
        Press::Settings => Some(SETTINGS.to_string()),
        Press::Here(files) => Some(format!("{HERE}\n{}", files.join("\n"))),
        Press::Say(words) => Some(format!("{SAY}\n{words}")),
        Press::Write(words) => Some(format!("{WRITE}\n{words}")),
        // Only the desktop says these, and to a window that is there.
        Press::Over(_) | Press::Paste(..) | Press::Ask(_) => None,
    };
    if let Some(tells) = tells {
        if let Ok(mut open) = UnixStream::connect(&path) {
            let _ = open.write_all(tells.as_bytes());
            // It reads until nothing more comes, and shows it only then.
            let _ = open.shutdown(std::net::Shutdown::Write);
            match press {
                Press::Settings => is_heard(&windows::place_command("settings")),
                _ => to_the_front(),
            };
            return None;
        }
    }
    // Behind another window or on another workspace, it is wanted, not in the
    // way.
    if path.exists() && (to_the_front() || is_heard(&windows::place_command("back"))) {
        return None;
    }
    if UnixStream::connect(&path).is_ok() {
        return None;
    }
    let (sender, receiver) = mpsc::unbounded();
    // Left behind if the last window was killed.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            // The folder is theirs alone already. This holds wherever it is.
            let only_mine = std::fs::Permissions::from_mode(0o600);
            let _ = std::fs::set_permissions(&path, only_mine);
            std::thread::spawn(move || {
                for caller in listener.incoming() {
                    if sender.unbounded_send(wanted(caller)).is_err() {
                        break;
                    }
                }
            });
        }
        // The window still works; only closing by key doesn't.
        Err(e) => eprintln!("talkos-overlay: {e}"),
    }
    Some(receiver)
}

/// Says whether it had to come from somewhere.
fn to_the_front() -> bool {
    is_heard(&windows::front_command())
}

fn is_heard(command: &str) -> bool {
    std::process::Command::new("sh")
        .args(["-c", command])
        .output()
        .is_ok_and(|said| {
            // A desktop that is too busy to answer hasn't said no, and closing
            // his window is not what they asked for.
            let busy = String::from_utf8_lossy(&said.stderr).contains("Timeout was reached");
            busy || said.stdout.starts_with(b"(true")
        })
}

/// "Restart" on the icon in the dock: the service and the window, both in the
/// version that is installed now. It doesn't ask the window anything, because
/// that may be what hangs. Returns `false` when it is better not to.
pub fn start_over() -> bool {
    let running = Client::for_typing(&paths::socket_path())
        .and_then(|mut client| client.going())
        .ok()
        .and_then(|now| now.job);
    if let Some(job) = running {
        let what = shorten(
            if job.command.is_empty() {
                &job.text
            } else {
                &job.command
            },
            60,
        );
        if !anyway(&t!("window.something_still_runs", what = what)) {
            return false;
        }
    }
    let me = std::process::id();
    let windows = || {
        let found = said_by("pgrep", &["-x", "-u", &user(), "talkos-overlay"]);
        found
            .lines()
            .filter_map(|line| line.trim().parse::<u32>().ok())
            .filter(|pid| *pid != me)
            .map(|pid| pid.to_string())
            .collect::<Vec<_>>()
    };
    for how in ["-TERM", "-KILL"] {
        for window in windows() {
            said_by("kill", &[how, &window]);
        }
        for _ in 0..15 {
            if windows().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    said_by("systemctl", &["--user", "restart", "talkosd.service"]);
    make_room();
    // The new one is there in a moment.
    for _ in 0..50 {
        if UnixStream::connect(paths::socket_path()).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn user() -> String {
    said_by("id", &["-u"]).trim().to_string()
}

fn said_by(program: &str, with: &[&str]) -> String {
    let said = std::process::Command::new(program).args(with).output();
    said.map_or(String::new(), |said| {
        String::from_utf8_lossy(&said.stdout).into_owned()
    })
}

/// Asked beside the windows, where it is seen whatever they do.
fn anyway(what: &str) -> bool {
    let yes = format!("yes={}", t!("window.restart_anyway"));
    let no = format!("no={}", t!("window.let_it_finish"));
    let with = [
        "-a", "TalkOS", "-u", "critical", "-A", &yes, "-A", &no, "TalkOS", what,
    ];
    said_by("notify-send", &with).trim() == "yes"
}

const SETTINGS: &str = "settings";
const HERE: &str = "here";
const SAY: &str = "say";
const WRITE: &str = "write";
/// Both come from the desktop, which is the only one to know of a drag.
const OVER: &str = "over";
const NOT_OVER: &str = "not over";
/// So do these, from a press in the menu of the taco.
const PASTE: &str = "paste";
const RUN: &str = "run";
const PICTURE: &str = "a picture";
const NOTHING: &str = "nothing";
const ASK: &str = "ask";
/// Names of files, and no more of them than anyone drops.
const MOST: u64 = 2_000_000;

fn wanted(caller: std::io::Result<UnixStream>) -> Press {
    let mut said = Vec::new();
    // Only someone's own press may run what was pasted, and the desktop is
    // where that press is made.
    let mut is_the_desktop = false;
    // Words come from the desktop as well, or from a key of theirs, which
    // starts this program once more.
    let mut is_theirs = false;
    if let Ok(caller) = caller {
        if let Some(who) = Caller::of(&caller).filter(|who| !who.comes_from_a_command()) {
            is_the_desktop = who.is_the_desktop();
            is_theirs = is_the_desktop || who.is_ours();
        }
        // Nobody holds the window up.
        let _ = caller.set_read_timeout(Some(std::time::Duration::from_millis(300)));
        let _ = caller.take(MOST).read_to_end(&mut said);
    }
    let said = String::from_utf8_lossy(&said);
    let mut lines = said.lines();
    match lines.next() {
        Some(_) if !is_theirs => Press::Nothing,
        Some(SETTINGS) => Press::Settings,
        Some(HERE) => Press::Here(lines.map(str::to_string).collect()),
        Some(OVER) => Press::Over(Some(lines.map(str::to_string).collect())),
        Some(NOT_OVER) => Press::Over(None),
        Some(what @ (PASTE | RUN)) => {
            let text = lines.collect::<Vec<_>>().join("\n");
            let go = what == RUN && is_the_desktop;
            Press::Paste(Some(text), if go { Then::Go } else { Then::Wait })
        }
        Some(ASK) if is_the_desktop => Asked::read(lines).map_or(Press::Nothing, Press::Ask),
        Some(ASK) => Press::Nothing,
        Some(PICTURE) => Press::Paste(None, Then::IsAPicture),
        Some(NOTHING) => Press::Paste(None, Then::Wait),
        Some(WRITE) => Press::Write(lines.collect::<Vec<_>>().join(" ")),
        Some(SAY) => Press::Say(lines.collect::<Vec<_>>().join(" ")),
        _ => Press::Key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_over_any_desktop_comes_with_what_was_copied() {
        let read = |said: &str| Asked::read(said.lines());
        let two = read("2\nfile:///a/b.pdf\nfile:///a/c.png\nwhat are these\n").unwrap();
        assert_eq!(two.files, ["file:///a/b.pdf", "file:///a/c.png"]);
        assert_eq!(two.says(), "what are these");
        let text = read("0\nmake this shorter\nFirst line.\n\nSecond line.").unwrap();
        assert_eq!(
            text.says(),
            "make this shorter\n\nFirst line.\n\nSecond line."
        );
        // Only what was copied is enough for a text, and nothing is nothing.
        assert_eq!(read("0\n\nls -l").unwrap().says(), "ls -l");
        assert_eq!(read("0\n\n"), None);
        assert_eq!(read("many\nwhat"), None);
    }

    #[test]
    fn the_window_hears_of_a_drag_and_never_waits_for_more() {
        let told = |words: &str| {
            let (mut desktop, window) = UnixStream::pair().unwrap();
            desktop.write_all(words.as_bytes()).unwrap();
            desktop.shutdown(std::net::Shutdown::Write).unwrap();
            let since = std::time::Instant::now();
            let press = wanted(Ok(window));
            assert!(since.elapsed() < Duration::from_millis(100));
            press
        };
        let file = "file:///home/sam/list.txt".to_string();
        assert_eq!(
            told("over\nfile:///home/sam/list.txt"),
            Press::Over(Some(vec![file.clone()]))
        );
        assert_eq!(told("over"), Press::Over(Some(Vec::new())));
        assert_eq!(told("not over"), Press::Over(None));
        // Several lines stay several, and only the desktop can say "run".
        let both = Some("echo 1\necho 2".to_string());
        assert_eq!(
            told("paste\necho 1\necho 2"),
            Press::Paste(both.clone(), Then::Wait)
        );
        assert_eq!(told("run\necho 1\necho 2"), Press::Paste(both, Then::Wait));
        assert_eq!(told("nothing\n"), Press::Paste(None, Then::Wait));
        assert_eq!(
            told("here\nfile:///home/sam/list.txt"),
            Press::Here(vec![file])
        );
        assert_eq!(told(""), Press::Key);
    }
}
