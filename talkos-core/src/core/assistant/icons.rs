//! Icons on the desktop: the home folder, the trash and drives, which are
//! settings of Ubuntu's desktop, and a shortcut to any app, file or folder.

use crate::t;
use std::path::{Path, PathBuf};

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::{call, Move};
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::preferences::{Ask, To};
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::core::undo::Set;

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Wish {
    /// What the icon is for, as it was said.
    pub what: String,
    pub on: bool,
    /// They said icon or shortcut, so a file itself stays where it is.
    pub shortcut: bool,
    /// "right", "bottom left" or "middle". Empty when they didn't say.
    pub place: String,
    /// Neither an icon nor the desktop was named, so it can be a window too.
    pub or_window: bool,
    /// "A home folder", which is one more and no window that is open.
    pub one_more: bool,
}

/// The part of Ubuntu's desktop that draws icons.
const SHOWS_ICONS: &str = "ding@rastersoft.com";

const ICON: &[&str] = &["icon", "icons", "shortcut", "shortcuts", "link", "launcher"];

/// Said around a side: "over on the right hand side of the screen".
const AROUND_A_SIDE: &[&str] = &[
    "on",
    "at",
    "in",
    "to",
    "into",
    "onto",
    "over",
    "down",
    "up",
    "toward",
    "towards",
    "the",
    "my",
    "its",
    "far",
    "very",
    "all",
    "way",
    "hand",
    "side",
    "corner",
    "edge",
    "half",
    "part",
    "of",
    "screen",
    "desktop",
    "desktop's",
    "and",
    "along",
    "near",
    "by",
];

/// Folders that everyone has.
const FOLDERS: &[&str] = &[
    "documents",
    "downloads",
    "music",
    "pictures",
    "photos",
    "videos",
    "movies",
    "templates",
    "public",
];

/// Where on the desktop, and the words without that.
fn take_place<'w>(words: &[&'w str]) -> (Vec<&'w str>, String, bool) {
    let side = |at: usize| {
        let next = words.get(at + 1).copied().unwrap_or("");
        match words[at] {
            // "Right now" is no side, and "right there" isn't either.
            "right" if ["now", "there", "here", "away", "after"].contains(&next) => None,
            "right" | "righthand" => Some("right"),
            "left" | "lefthand" => Some("left"),
            "top" | "upper" => Some("top"),
            "bottom" | "lower" => Some("bottom"),
            "middle" | "center" | "centre" => Some("middle"),
            _ => None,
        }
    };
    let Some(at) = (0..words.len()).find(|at| side(*at).is_some()) else {
        return (words.to_vec(), String::new(), false);
    };
    let mut start = at;
    while start > 0 && AROUND_A_SIDE.contains(&words[start - 1]) {
        start -= 1;
    }
    let mut end = at;
    while end < words.len() && (side(end).is_some() || AROUND_A_SIDE.contains(&words[end])) {
        end += 1;
    }
    // "At the bottom of my documents" ends before "my documents".
    while end > at + 1 && ["my", "the", "to", "and", "in", "on"].contains(&words[end - 1]) {
        end -= 1;
    }
    let said: Vec<&str> = (start..end).filter_map(side).collect();
    let mut place: Vec<&str> = Vec::new();
    for one in ["top", "bottom", "left", "right"] {
        if said.contains(&one) {
            place.push(one);
        }
    }
    if place.is_empty() {
        place.push("middle");
    }
    let desktop = words[start..end].iter().any(|w| w.starts_with("desktop"));
    let rest = [&words[..start], &words[end..]].concat();
    (rest, place.join(" "), desktop)
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let words: Vec<&str> = low
        .split_whitespace()
        .map(|w| w.trim_end_matches(','))
        .filter(|w| !["please", "", "just"].contains(w))
        .collect();
    let (words, place, desktop) = take_place(&words);
    // "Can you", "I want", "let me have".
    let polite = [
        "can", "could", "would", "will", "you", "i", "i'd", "id", "want", "like", "need", "to",
        "let", "let's", "lets", "me", "have", "then", "now", "also",
    ];
    let start = words.iter().take_while(|w| polite.contains(w)).count();
    let wants = words[..start]
        .iter()
        .any(|w| ["want", "like", "need", "have"].contains(w));
    let (first, rest) = words[start..].split_first()?;
    let on = match *first {
        "put" | "add" | "make" | "create" | "show" | "place" | "pin" | "get" | "give" | "stick"
        | "set" | "drop" | "hang" | "bring" => true,
        // What is moved goes somewhere, so that has to be said.
        "move" | "shift" | "drag" | "slide" | "push" | "send" | "snap" if !place.is_empty() => true,
        "remove" | "take" | "hide" | "delete" => false,
        _ if wants && !place.is_empty() => true,
        _ => return None,
    };
    let is_verb = !(wants && is_a_thing(first));
    let rest = if is_verb { rest } else { &words[start..] };
    // "… on my desktop", also in the middle: "an icon on the desktop for home"
    let at = rest.iter().position(|w| *w == "desktop");
    let mut left: Vec<&str> = match at {
        Some(at) => {
            let mut start = at;
            while start > 0
                && ["on", "onto", "to", "from", "off", "the", "my", "of"].contains(&rest[start - 1])
            {
                start -= 1;
            }
            // "A desktop shortcut for the calculator."
            let kind = rest.get(at + 1).is_some_and(|w| ICON.contains(w)) && rest.len() > at + 2;
            if start == at && !kind {
                return None;
            }
            [&rest[..start], &rest[at + 1..]].concat()
        }
        None if place.is_empty() => return None,
        None => rest.to_vec(),
    };
    let named = at.is_some() || desktop;
    let shortcut = left.iter().any(|w| ICON.contains(w));
    // The dock, the clock and windows have sides of their own.
    let another = [
        "dock", "bar", "panel", "clock", "time", "window", "windows", "taskbar", "menu", "tab",
        "button", "buttons", "newest", "messages", "text", "all", "every",
    ];
    if !named && left.iter().any(|w| another.contains(w)) {
        return None;
    }
    left.retain(|w| {
        !ICON.contains(w)
            && ![
                "a", "an", "the", "my", "for", "to", "me", "off", "desktop", "app", "of", "it",
                "sit", "be", "go", "stay", "with", "in", "on", "as",
            ]
            .contains(w)
    });
    // "Desktop icons" as such, or a sentence about something else.
    if left.is_empty() || left.len() > 6 {
        return None;
    }
    let what = left.join(" ");
    if !named && !shortcut && !is_everyones(&what) {
        return None;
    }
    // The user's own spelling, for names of files.
    let what = text
        .to_lowercase()
        .find(&what)
        .and_then(|i| text.get(i..i + what.len()))
        .map_or(what.clone(), str::to_string);
    Some(Wish {
        what,
        on,
        shortcut,
        place: if on { place } else { String::new() },
        or_window: !named && !shortcut,
        one_more: *first == "add" || words[start..].iter().any(|w| ["a", "an"].contains(w)),
    })
}

fn is_a_thing(word: &str) -> bool {
    ["a", "an", "the", "my"].contains(&word) || is_everyones(word)
}

/// The home folder, the trash, or a folder that everyone has. Files is an app
/// as well, and that has a window.
fn is_everyones(what: &str) -> bool {
    let low = what.to_lowercase();
    let bare = low.trim_end_matches(" folder");
    low != "files" && (setting_for(&low).is_some() || FOLDERS.contains(&bare))
}

/// The setting that shows it, for what Ubuntu can put there itself.
fn setting_for(what: &str) -> Option<&'static str> {
    Some(match what.to_lowercase().as_str() {
        "home" | "home folder" | "home directory" | "directory" | "user folder"
        | "personal folder" | "files" => "home icon",
        "trash" | "trash can" | "trashcan" | "bin" | "recycle bin" | "wastebasket" | "garbage"
        | "garbage can" | "rubbish bin" => "trash icon",
        "drives" | "drive" | "disks" | "usb" | "usb drives" | "usb sticks" | "volumes" => {
            "drive icons"
        }
        _ => return None,
    })
}

/// Room on the desktop, as the TalkOS extension found it.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    x: i32,
    y: i32,
    /// "top right"
    there: String,
    /// Not under the window of TalkOS or the dock.
    seen: bool,
}

/// "(1703, 29, 'top right', true)"
fn read_spot(said: &str) -> Option<Spot> {
    let inner = said.trim().strip_prefix('(')?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let [x, y, there, seen] = parts[..] else {
        return None;
    };
    Some(Spot {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
        there: there.trim_matches('\'').to_string(),
        seen: seen == "true",
    })
}

fn in_words(there: &str) -> &'static str {
    match there {
        "top left" => t!("icons.at_the_top_left"),
        "top middle" => t!("icons.at_the_top"),
        "top right" => t!("icons.at_the_top_right"),
        "middle left" => t!("icons.on_the_left"),
        "middle right" => t!("icons.on_the_right"),
        "bottom left" => t!("icons.at_the_bottom_left"),
        "bottom middle" => t!("icons.at_the_bottom"),
        "bottom right" => t!("icons.at_the_bottom_right"),
        _ => t!("icons.in_the_middle"),
    }
}

/// Where Ubuntu's desktop keeps the place of an icon, with the thing itself.
const POSITION: &str = "metadata::nautilus-icon-position";
const ICONS: &str = "org.gnome.shell.extensions.ding";

/// The desktop reads the places again when any setting of it changes, and
/// this one does nothing else in between.
fn look_again() -> String {
    format!(
        "was=\"$(gsettings get {ICONS} show-drop-place)\"; \
         case \"$was\" in true) other=false;; *) other=true;; esac; \
         gsettings set {ICONS} show-drop-place $other; sleep 0.3; \
         gsettings set {ICONS} show-drop-place \"$was\""
    )
}

impl Assistant {
    /// `None` when it isn't about an icon after all: "put notes.txt on the
    /// desktop" moves the file.
    pub(super) fn icon(&mut self, wish: &Wish) -> Option<Reply> {
        if let Some(reply) = self.window_of_it(wish) {
            return Some(reply);
        }
        let mut reply = self.the_icon(wish)?;
        let side = ["left", "right"]
            .into_iter()
            .find(|s| wish.place.contains(s));
        if let Some(side) = side.filter(|_| wish.or_window && reply.ok) {
            reply = reply.choice(
                t!("icons.a_window_there"),
                format!("open {} on the {side}", wish.what),
            );
        }
        Some(reply)
    }

    /// "Put downloads on the right" with that folder open is about its window.
    fn window_of_it(&mut self, wish: &Wish) -> Option<Reply> {
        let to = match wish.place.as_str() {
            "left" => Move::Left,
            "right" => Move::Right,
            _ => return None,
        };
        if !wish.or_window || wish.one_more {
            return None;
        }
        let low = wish.what.to_lowercase();
        let open = self.windows();
        let window = self
            .named(&open, low.trim_end_matches(" folder"))
            .first()
            .map(|w| (w.id, w.label()))?;
        let mut reply = self.finish_windows(&[window.0], to);
        if reply.ok {
            let place = in_words(&format!("middle {}", wish.place));
            reply.text = t!("icons.the_window_is_there", name = window.1, place = place);
            reply = reply.choice(
                t!("icons.an_icon_there"),
                format!("put a {} icon on the desktop, {}", wish.what, place),
            );
        }
        Some(reply)
    }

    fn the_icon(&mut self, wish: &Wish) -> Option<Reply> {
        if let Some(setting) = setting_for(&wish.what) {
            return Some(self.own_icon(setting, wish));
        }
        let desktop = self.known_folder("desktop")?;
        if !wish.on {
            return self.take_off(&wish.what, &desktop);
        }
        if let Found::One(app) = apps::find(&(self.parts.apps)(), &wish.what) {
            return Some(self.app_icon(&app, &desktop, wish));
        }
        let is_folder = is_everyones(&wish.what);
        if !wish.shortcut && !(is_folder && !wish.place.is_empty()) {
            // It is there, and only has to go somewhere else on it.
            let there = desktop.join(&wish.what);
            if !wish.place.is_empty() && there.exists() {
                return Some(self.move_icon(&wish.what, &there, &wish.place));
            }
            // "Put my groceries on the desktop" is about something to see
            // there. A whole name with its ending moves that file.
            let one = self.one_called(&wish.what);
            if wish.what.contains('.')
                || wish.one_more
                || one.is_none_or(|p| p.starts_with(&desktop))
            {
                return None;
            }
        }
        let Some(target) = self.thing(&wish.what) else {
            let missed = Reply::sorry(t!("engine.i_cant_find_2", said = wish.what));
            return wish.shortcut.then_some(missed);
        };
        let name = target.file_name()?.to_string_lossy().into_owned();
        let place = desktop.join(&name);
        if place.symlink_metadata().is_ok() {
            return Some(match wish.place.is_empty() {
                true => Reply::say(t!("icons.is_on_the_desktop_already", name = name)),
                false => self.move_icon(&name, &place, &wish.place),
            });
        }
        let shown = match self.show_icons() {
            Ok(shown) => shown,
            Err(reply) => return Some(*reply),
        };
        let made = self.run_quietly(&format!(
            "ln -s -- {} {}",
            quote(&target.to_string_lossy()),
            quote(&place.to_string_lossy())
        ));
        Some(if made.success() {
            self.icon_made(&name, &place, shown, wish)
        } else {
            Reply::sorry(t!("icons.i_couldnt_put_there", name = name)).details(made.stderr)
        })
    }

    /// A free place at that side, or anywhere in sight.
    fn free_spot(&self, place: &str) -> Option<Spot> {
        let found = self.look_up(&call("Spot", &format!(" {}", quote(place))));
        read_spot(&found.stdout).filter(|_| found.success())
    }

    /// Where an icon is now, "1703,29", or empty when it never had a place.
    fn position(&self, file: &str) -> String {
        let info = self.look_up(&format!("gio info -n -a {POSITION} -- {}", quote(file)));
        let found = info.stdout.lines().find_map(|l| {
            let at = l
                .trim()
                .strip_prefix(POSITION)?
                .trim_start_matches(':')
                .trim();
            Some(at.to_string())
        });
        found.unwrap_or_default()
    }

    /// Gives an icon its place, and what puts it back.
    fn put_at(&self, file: &str, spot: &Spot) -> Option<Vec<String>> {
        let was = self.position(file);
        let file = quote(file);
        let set = |at: &str| match at {
            "" => format!("gio set -n -d -- {file} {POSITION}"),
            at => format!("gio set -n -- {file} {POSITION} {}", quote(at)),
        };
        let mut undo = vec![set(&was)];
        if !self
            .run_quietly(&set(&format!("{},{}", spot.x, spot.y)))
            .success()
        {
            return None;
        }
        // Kept in rows, every icon goes back to where it was.
        let rows = format!("gsettings get {ICONS} keep-arranged");
        if self.look_up(&rows).stdout.trim() == "true" {
            self.run_quietly(&format!("gsettings set {ICONS} keep-arranged false"));
            undo.push(format!("gsettings set {ICONS} keep-arranged true"));
        }
        Some(undo)
    }

    /// Says where it is, and what is in front of it.
    fn is_there(&self, name: &str, spot: &Spot) -> Reply {
        let place = in_words(&spot.there);
        if spot.seen {
            return Reply::say(t!("icons.is_there", name = name, place = place));
        }
        let away = match spot.there.contains("left") {
            true => ("right", t!("icons.move_me_right")),
            false => ("left", t!("icons.move_me_left")),
        };
        Reply::say(t!("icons.is_there_behind_me", name = name, place = place))
            .choice(away.1, format!("snap to the {}", away.0))
    }

    /// One that is on the desktop goes to another place.
    fn move_icon(&mut self, name: &str, file: &Path, place: &str) -> Reply {
        let shown = match self.show_icons() {
            Ok(shown) => shown,
            Err(reply) => return *reply,
        };
        self.move_it(name, &file.to_string_lossy(), place, shown)
    }

    fn move_it(&mut self, name: &str, file: &str, place: &str, shown: Vec<String>) -> Reply {
        let Some(spot) = self.free_spot(place) else {
            return Reply::sorry(t!("icons.is_there_but_not_where", name = name));
        };
        let Some(mut undo) = self.put_at(file, &spot) else {
            return Reply::sorry(t!("icons.is_there_but_not_where", name = name));
        };
        self.run_quietly(&look_again());
        undo.push(look_again());
        undo.extend(shown);
        let seen = spot.seen;
        let reply = self.noted(self.is_there(name, &spot), name, Vec::new(), undo);
        match seen {
            true => reply.in_a_word(t!("few_words.done"), ""),
            false => reply,
        }
    }

    /// Written down for "undo that", with the buttons of the answer.
    fn noted(&mut self, says: Reply, name: &str, set: Vec<Set>, undo: Vec<String>) -> Reply {
        let about = t!("icons.on_the_desktop", name = name);
        let mut reply = self.remember_change(&says.text, about, set, undo);
        reply.choices.extend(says.choices);
        reply
    }

    /// The home folder, the trash and drives.
    fn own_icon(&mut self, setting: &str, wish: &Wish) -> Reply {
        let ask = Ask {
            setting: setting.into(),
            to: if wish.on { To::On } else { To::Off },
        };
        if !wish.on {
            return self.change_setting(&ask);
        }
        let shown = match self.show_icons() {
            Ok(shown) => shown,
            Err(reply) => return *reply,
        };
        let (name, file, key) = match setting {
            "home icon" => (
                t!("icons.home"),
                self.parts.home.to_string_lossy().into_owned(),
                "show-home",
            ),
            "trash icon" => (t!("icons.the_trash"), "trash:///".to_string(), "show-trash"),
            _ => {
                let reply = self.turn_on(setting, &ask, shown);
                // One switch for all drives, and none for where they are.
                return match wish.place.is_empty() || !reply.ok {
                    true => reply,
                    false => Reply {
                        text: t!("icons.drives_go_where_they_go", says = reply.text),
                        ..reply
                    },
                };
            }
        };
        let is_on = self
            .look_up(&format!("gsettings get {ICONS} {key}"))
            .stdout
            .trim()
            == "true";
        if is_on && wish.place.is_empty() {
            let at = self.position(&file).replace(',', " ");
            let hidden =
                !at.is_empty() && self.free_spot(&format!("at {at}")).is_some_and(|s| !s.seen);
            if !hidden || self.free_spot("").is_none_or(|s| !s.seen) {
                return self.turn_on(setting, &ask, shown);
            }
        }
        if is_on {
            return self.move_it(name, &file, &wish.place, shown);
        }
        let spot = self.free_spot(&wish.place);
        let placed = spot.and_then(|spot| Some((self.put_at(&file, &spot)?, spot)));
        let Some((mut undo, spot)) = placed else {
            let reply = self.turn_on(setting, &ask, shown);
            return match wish.place.is_empty() || !reply.ok {
                true => reply,
                false => Reply {
                    text: t!("icons.is_there_but_not_where", name = name),
                    ..reply
                },
            };
        };
        let outcome = match self.hand().change(&ask) {
            Ok(outcome) => outcome,
            Err(problem) => return Reply::sorry(problem),
        };
        undo.extend(shown);
        self.noted(self.is_there(name, &spot), name, outcome.set, undo)
    }

    fn turn_on(&mut self, setting: &str, ask: &Ask, shown: Vec<String>) -> Reply {
        if shown.is_empty() {
            return self.change_setting(ask);
        }
        let outcome = match self.hand().change(ask) {
            Ok(outcome) => outcome,
            Err(problem) => return Reply::sorry(problem),
        };
        self.remember_change(
            &t!("icons.the_is_on_the_desktop", setting = setting),
            setting.to_string(),
            outcome.set,
            shown,
        )
    }

    /// Ubuntu's desktop icons can be off, as they are on the bare screen, and
    /// then a new one wouldn't show. Gives what puts that back.
    fn show_icons(&mut self) -> Result<Vec<String>, Box<Reply>> {
        let state = self.look_up(&format!("LC_ALL=C gnome-extensions info {SHOWS_ICONS}"));
        let missing = "doesn't exist";
        if state.stderr.contains(missing) || state.stdout.contains(missing) {
            return Err(Box::new(
                Reply::sorry(t!("icons.this_desktop_cant_show_icons_yet")).choice(
                    t!("icons.install_it"),
                    "sudo apt install gnome-shell-ubuntu-extensions",
                ),
            ));
        }
        if !state.stdout.contains("Enabled: No") {
            return Ok(Vec::new());
        }
        let on = self.run_quietly(&format!("gnome-extensions enable {SHOWS_ICONS}"));
        if on.success() {
            Ok(vec![format!("gnome-extensions disable {SHOWS_ICONS}")])
        } else {
            Err(Box::new(
                Reply::sorry(t!("icons.icons_on_the_desktop_are_off")).details(on.stderr),
            ))
        }
    }

    fn app_icon(&mut self, app: &App, desktop: &Path, wish: &Wish) -> Reply {
        let Some(file) = app.file.file_name() else {
            return Reply::sorry(t!("icons.i_cant_find_where_starts_from", name = app.name));
        };
        let place = desktop.join(file);
        if place.exists() {
            return match wish.place.is_empty() {
                true => Reply::say(t!("icons.is_on_the_desktop_already", name = app.name)),
                false => self.move_icon(&app.name, &place, &wish.place),
            };
        }
        let shown = match self.show_icons() {
            Ok(shown) => shown,
            Err(reply) => return *reply,
        };
        let to = quote(&place.to_string_lossy());
        // Ubuntu starts one from the desktop only when it is marked as
        // trusted, and it is: this is the file that the menu uses.
        let made = self.run_quietly(&format!(
            "cp -- {} {to} && chmod u+x -- {to} && gio set -- {to} metadata::trusted true",
            quote(&app.file.to_string_lossy())
        ));
        if made.success() {
            self.icon_made(&app.name, &place, shown, wish)
        } else {
            Reply::sorry(t!("icons.i_couldnt_put_there", name = app.name)).details(made.stderr)
        }
    }

    fn icon_made(&mut self, name: &str, file: &Path, shown: Vec<String>, wish: &Wish) -> Reply {
        let mut undo = vec![format!("gio trash -- {}", quote(&file.to_string_lossy()))];
        undo.extend(shown);
        let spot = self.free_spot(&wish.place);
        let placed = spot.filter(|spot| self.put_at(&file.to_string_lossy(), spot).is_some());
        let says = match placed {
            Some(spot) => {
                self.run_quietly(&look_again());
                self.is_there(name, &spot)
            }
            None if wish.place.is_empty() => Reply::say(t!("icons.is_on_the_desktop", name = name)),
            None => Reply::say(t!("icons.is_there_but_not_where", name = name)),
        };
        self.noted(says, name, Vec::new(), undo)
    }

    /// Only shortcuts go this way. A real file on the desktop is a file.
    fn take_off(&mut self, what: &str, desktop: &Path) -> Option<Reply> {
        let wanted = what.to_lowercase();
        let app = match apps::find(&(self.parts.apps)(), what) {
            Found::One(app) => app.file.file_name().map(|f| f.to_os_string()),
            _ => None,
        };
        let entry = std::fs::read_dir(desktop).ok()?.flatten().find(|entry| {
            let name = entry.file_name();
            let is_link = entry.file_type().is_ok_and(|t| t.is_symlink());
            app.as_ref() == Some(&name)
                || (is_link && name.to_string_lossy().to_lowercase().contains(&wanted))
        })?;
        let path = entry.path();
        let gone = self.run_quietly(&format!("gio trash -- {}", quote(&path.to_string_lossy())));
        Some(if gone.success() {
            Reply::say(t!("icons.off_the_desktop_what_it_points"))
        } else {
            Reply::sorry(t!("icons.i_couldnt_take_that_off")).details(gone.stderr)
        })
    }

    /// A folder or file by everyday name, path, or a name under home.
    fn thing(&self, said: &str) -> Option<PathBuf> {
        let bare = said
            .trim_end_matches(" folder")
            .trim_end_matches(" file")
            .trim_end_matches(" document");
        let direct = self.parts.home.join(paths::expand_home(bare));
        if direct.exists() && !bare.is_empty() {
            return Some(direct);
        }
        if let Some(folder) = self.known_folder(&bare.to_lowercase()) {
            return Some(folder);
        }
        let query = crate::core::files::find::Query {
            words: bare.split_whitespace().map(str::to_string).collect(),
            ..Default::default()
        };
        crate::core::files::find::search(&self.parts.home, &query, 1)
            .pop()
            .map(|hit| hit.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right_of(cases: &str) -> (usize, Vec<String>) {
        use crate::core::assistant::intent::Intent;
        use crate::core::assistant::understand::understand as intent;
        use crate::core::assistant::windows::{Order, Which};
        let mut wrong = Vec::new();
        let cases: Vec<&str> = cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        for case in &cases {
            let mut parts = case.split('\t');
            let mut next = || parts.next().unwrap_or("").trim();
            let (said, kind, thing, place) = (next(), next(), next(), next());
            let bare = |what: &str| match setting_for(what) {
                Some("home icon") => "home".to_string(),
                Some("trash icon") => "trash".to_string(),
                _ => what.trim_end_matches(" folder").to_string(),
            };
            let got = match (understand(said), intent(said)) {
                (Some(wish), _) => ("ICON", bare(&wish.what), wish.place),
                (None, Some(Intent::Windows(Order::Do(action, Which::Named(what))))) => {
                    ("WINDOW", what, format!("{action:?}").to_lowercase())
                }
                _ => ("ELSE", String::new(), String::new()),
            };
            if got != (kind, thing.to_string(), place.to_string()) {
                wrong.push(format!("{said}: {got:?}"));
            }
        }
        (cases.len(), wrong)
    }

    #[test]
    fn it_goes_where_they_said() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/on_the_desktop.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!(
            "../../../tests/people/on_the_desktop_unseen.tsv"
        ));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(all - wrong.len() >= 18, "{} of {all}", all - wrong.len());
    }

    #[test]
    fn a_place_is_read_as_the_desktop_gives_it() {
        let spot = read_spot("(1703, 29, 'top right', true)\n").unwrap();
        assert_eq!((spot.x, spot.y, spot.seen), (1703, 29, true));
        assert_eq!(in_words(&spot.there), "at the top right");
        assert_eq!(read_spot("Error: no such method"), None);
    }

    #[test]
    fn asked_for_in_plain_words() {
        for (said, wish) in [
            (
                "put a icon on the desktop for home",
                Some(("home", true, true)),
            ),
            ("put a home icon on my desktop", Some(("home", true, true))),
            ("put Firefox on the desktop", Some(("Firefox", true, false))),
            (
                "add a shortcut to Firefox on my desktop",
                Some(("Firefox", true, true)),
            ),
            (
                "make a desktop shortcut for the calculator",
                Some(("calculator", true, true)),
            ),
            ("hide the desktop icons", None),
            (
                "add an icon for my downloads folder to the desktop",
                Some(("downloads folder", true, true)),
            ),
            (
                "show the trash on the desktop",
                Some(("trash", true, false)),
            ),
            (
                "take the trash off the desktop",
                Some(("trash", false, false)),
            ),
            (
                "remove the home icon from my desktop",
                Some(("home", false, true)),
            ),
            ("show me the desktop", None),
            ("put the dock on the left", None),
            ("make a folder called trips", None),
        ] {
            let got = understand(said).map(|w| (w.what, w.on, w.shortcut));
            let want = wish.map(|(what, on, shortcut)| (what.to_string(), on, shortcut));
            assert_eq!(got, want, "{said}");
        }
    }
}
