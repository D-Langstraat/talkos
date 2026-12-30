// ============================================================================
// File: talkos-core/src/core/assistant/dock.rs
// Module: Dock (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What is on the dock and how it lies there: icons in the middle or at the
// start, all along the side or only as long as they need, and which apps are
// kept on it in which order.
//
//   - Way in: pieces.rs splits a sentence into words and asks this file. The
//     look of the dock is changed back there again, by the same code that
//     changes other pieces of the desktop.
//   - Apps: the list of pinned apps is a GNOME setting (favorite-apps). It is
//     read, changed and written as a whole, and the old list is the way back.
//   - Reading: a rule only counts when it knows every word of the sentence,
//     so "center the title in my document" is left alone.
// ============================================================================

use super::engine::Assistant;
use super::pieces::Wish as Piece;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::pieces::{self, Side, Wish as Change};
use crate::core::desktop::preferences::{Ask, To};
use crate::core::exec::plan::quote;
use crate::t;

/// What someone wants to have changed about the dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// How it looks: centered, long, or at another side.
    Change(Change),
    /// "The icons to the left": the start of a dock at the bottom, or the
    /// dock itself when they are there already.
    IconsLeft,
    /// Apps to keep on the dock, or to take off it, as they were said.
    Keep(Vec<String>, bool),
    /// An icon to another place on it.
    Beside(String, Spot),
}

/// A place on the dock. The names are the words that the person used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Spot {
    First,
    Last,
    Before(String),
    After(String),
}

/// How the icon of TalkOS looks, and so what it is called there.
const OURS: &str = "taco";
/// The desktop file of TalkOS, as it stands in the list of the dock.
const OUR_APP: &str = "talkos.desktop";

/// Words for the dock itself.
const DOCK: &[&str] = &["dock", "taskbar", "launcher", "sidebar"];
/// Words for the middle.
const MIDDLE: &[&str] = &[
    "center",
    "centre",
    "centered",
    "centred",
    "centering",
    "centring",
    "middle",
];
/// Words that turn a wish around: "don't center".
const NOT: &[&str] = &[
    "don't", "dont", "not", "stop", "no", "without", "hide", "never", "isn't", "uncenter",
    "uncentre",
];
/// Words that change nothing about what is wanted.
const SMALL: &[&str] = &[
    "the", "a", "an", "my", "to", "at", "on", "in", "of", "off", "please", "can", "could", "you",
    "i", "i'd", "like", "would", "it", "its", "screen", "desktop", "ubuntu", "ubuntu's", "me",
    "is", "are", "be", "all", "with", "and", "just", "now", "hey", "paco", "go", "for", "that",
    "so", "should", "instead", "bar", "along", "want", "need", "make", "put", "move", "set",
    "place", "have", "get", "show", "change", "keep", "side", "icons", "icon", "apps", "app",
    "programs", "them", "from", "again", "back", "align", "aligned", "line", "up", "bottom", "let",
    "this", "way", "whole", "entire", "as", "do", "turn", "switch", "over", "into", "bring",
    "items", "things", "stuff", "position", "located", "sit", "stay", "being",
];

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a wish about the dock, or returns None when it is about something
/// else.
///
/// `words` are lower case, and the dock is one word in them ("taskbar", not
/// "task bar"). `desktop` says that the desktop was named too.
pub(super) fn understand(words: &[&str], desktop: bool) -> Option<Wish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    // True when every word is a small one, a word for the dock, or in one of
    // the given lists. One unknown word means that the sentence says more than
    // we read.
    let fits = |more: &[&[&str]]| {
        words.iter().all(|w| {
            SMALL.contains(w) || DOCK.contains(w) || more.iter().any(|list| list.contains(w))
        })
    };
    let icons = has(&["icons", "icon", "apps"]);
    let dock = has(DOCK);
    if has(MIDDLE) || has(&["uncenter", "uncentre"]) {
        // Icons without another word are those on the dock: the ones on the
        // desktop lie in a grid.
        let about = dock || (icons && !desktop);
        return (about && fits(&[MIDDLE, NOT])).then(|| Wish::Change(Change::Centered(!has(NOT))));
    }
    if !dock {
        return None;
    }
    // An icon can be told to go left or to the start, but only while nothing
    // else is said about it.
    if icons && has(&["left", "start", "beginning"]) && fits(&[&["left", "start", "beginning"]]) {
        return Some(match has(&["left"]) {
            true => Wish::IconsLeft,
            false => Wish::Change(Change::Centered(false)),
        });
    }
    // The words of these lists only have to be known. Whether longer or shorter
    // is meant is decided by the shorter lists further down.
    const LONG: &[&str] = &[
        "stretch",
        "stretched",
        "stretches",
        "stretching",
        "full",
        "full-width",
        "width",
        "length",
        "height",
        "across",
        "edge",
        "longer",
        "long",
        "wider",
        "wide",
        "fill",
        "panel",
        "mode",
        "taller",
    ];
    const SHORT: &[&str] = &[
        "shorter", "short", "float", "floating", "shrink", "mac", "only", "long", "narrower",
        "fit", "than", "macbook", "wide", "their",
    ];
    let shorter = has(&["shorter", "float", "floating", "shrink", "narrower"])
        || has(&["mac"]) && has(&["like"]);
    if shorter && fits(&[SHORT]) {
        return Some(Wish::Change(Change::Long(false)));
    }
    let longer = has(&[
        "stretch",
        "stretched",
        "full",
        "full-width",
        "across",
        "longer",
        "wider",
        "edge",
        "fill",
    ]) || has(&["panel"]) && has(&["mode"]);
    if longer && fits(&[LONG, NOT]) {
        return Some(Wish::Change(Change::Long(!has(NOT))));
    }
    apps_to_keep(words)
}

/// Reads a wish to put one icon beside another or at an end of the dock: "put
/// Firefox left of the taco", "move Files to the end of the dock".
///
/// A window can be left of another too, so the sentence has to name the dock,
/// an icon or the taco. Otherwise the result is None.
pub(super) fn beside(words: &[&str]) -> Option<Wish> {
    const SMALL: &[&str] = &[
        "the", "my", "a", "icon", "icons", "app", "apps", "logo", "of", "to", "back",
    ];
    const POLITE: &[&str] = &[
        "please", "hey", "paco", "can", "could", "would", "you", "i", "want", "i'd", "like",
        "just", "now",
    ];
    // The longest first, so that nothing of it is left lying.
    const WHERE: &[(&str, bool)] = &[
        ("on the left side of", true),
        ("to the left side of", true),
        ("on the right side of", false),
        ("to the right side of", false),
        ("to the left of", true),
        ("to the right of", false),
        ("on the left of", true),
        ("on the right of", false),
        ("left of", true),
        ("right of", false),
        ("in front of", true),
        ("next to", false),
        ("beside", false),
        ("before", true),
        ("after", false),
        ("behind", false),
    ];
    const ENDS: &[(&str, bool)] = &[
        ("to the start of", true),
        ("at the start of", true),
        ("to the beginning of", true),
        ("at the beginning of", true),
        ("to the front of", true),
        ("to the end of", false),
        ("at the end of", false),
        ("first on", true),
        ("first in", true),
        ("last on", false),
        ("last in", false),
    ];
    let start = words.iter().position(|w| !POLITE.contains(w))?;
    let words = &words[start..];
    let verbs = ["put", "move", "place", "drag", "pin", "shift"];
    if !verbs.contains(words.first()?) {
        return None;
    }
    let about = words.iter().any(|w| DOCK.contains(w) || *w == OURS)
        || words.iter().any(|w| ["icon", "logo"].contains(w)) && !words.contains(&"desktop");
    if !about {
        return None;
    }
    let mut line = format!("{} ", words[1..].join(" "));
    line = line.trim_end_matches("please ").to_string();
    // The name without small words. None if nothing is left, or if it names the
    // dock itself: "move the dock left of ..." is about something else.
    let name = |said: &str| {
        let kept: Vec<&str> = said
            .split_whitespace()
            .filter(|w| !SMALL.contains(w))
            .collect();
        (!kept.is_empty() && !kept.iter().any(|w| DOCK.contains(w))).then(|| kept.join(" "))
    };
    for (end, first) in ENDS {
        let Some((what, dock)) = line.split_once(&format!(" {end} ")) else {
            continue;
        };
        let is_it = dock
            .split_whitespace()
            .all(|w| DOCK.contains(&w) || SMALL.contains(&w));
        let spot = if *first { Spot::First } else { Spot::Last };
        return name(what)
            .filter(|_| is_it)
            .map(|what| Wish::Beside(what, spot));
    }
    // "On the dock" at the end says where all of this is.
    for dock in DOCK {
        for there in ["on", "in"] {
            for whose in ["the", "my"] {
                let end = [" ", there, " ", whose, " ", dock, " "].concat();
                line = line.replace(&end, " ");
            }
        }
    }
    let (what, other, left) = WHERE.iter().find_map(|(at, left)| {
        let (what, other) = line.split_once(&format!(" {at} "))?;
        Some((name(what)?, name(other)?, *left))
    })?;
    let spot = if left {
        Spot::Before(other)
    } else {
        Spot::After(other)
    };
    Some(Wish::Beside(what, spot))
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Reads which apps go on the dock or off it: "pin Firefox and Files to the
/// taskbar", "take the help icon off the dock". Returns None for all else.
fn apps_to_keep(words: &[&str]) -> Option<Wish> {
    const BEFORE: &[&str] = &[
        "please", "hey", "paco", "can", "could", "would", "you", "i", "want", "to", "i'd", "like",
        "just", "now", "and", "need",
    ];
    let start = words.iter().position(|w| !BEFORE.contains(w))?;
    let words = &words[start..];
    let on = match words[0] {
        "pin" | "add" | "put" | "keep" | "stick" | "place" | "show" | "attach" => true,
        "unpin" | "remove" | "take" | "delete" | "hide" | "detach" | "lose" | "kick" => false,
        _ => return None,
    };
    let at = words.iter().position(|w| DOCK.contains(w))?;
    // Nothing but politeness may follow.
    let after = &words[at + 1..];
    if !after
        .iter()
        .all(|w| ["please", "for", "me", "too", "again", "now"].contains(w))
    {
        return None;
    }
    // Go back from the word for the dock over "to the", "off my" and the like.
    // What stands before that are the names. Without such a word ("pin the
    // dock") the sentence is about the dock itself.
    let mut end = at;
    let mut joined = false;
    while end > 1
        && [
            "to", "on", "onto", "in", "into", "from", "off", "of", "out", "the", "my", "ubuntu",
        ]
        .contains(&words[end - 1])
    {
        end -= 1;
        joined |= !["the", "my", "ubuntu"].contains(&words[end]);
    }
    if !joined {
        return None;
    }
    let mut names = vec![Vec::new()];
    for word in &words[1..end] {
        match *word {
            "and" | "&" => names.push(Vec::new()),
            "the" | "my" | "a" | "an" | "icon" | "icons" | "app" | "shortcut" | "for" | "down"
            | "back" | "of" | "logo" => {}
            word => names.last_mut()?.push(word),
        }
    }
    let names: Vec<String> = names
        .iter()
        .filter(|name| !name.is_empty())
        .map(|name| name.join(" "))
        .collect();
    let sides = ["left", "right", "top", "bottom", "it", "them", "this"];
    (!names.is_empty() && !names.iter().any(|name| sides.contains(&name.as_str())))
        .then_some(Wish::Keep(names, on))
}

/// Returns the setting for something on the dock that isn't an app someone put
/// there, like the trash, or None if `name` is no such thing.
fn part_of_the_dock(name: &str) -> Option<&'static str> {
    Some(match name {
        "trash" | "trash can" | "bin" | "recycle bin" | "wastebasket" => "trash in the dock",
        "cd" | "dvd" | "cd drive" | "dvd drive" | "disc" | "disk" | "disks" | "drive"
        | "drives" | "usb" | "usb drive" | "usb drives" | "usb stick" | "volumes" | "cdrom" => {
            "drives in the dock"
        }
        "show apps" | "show apps button" | "apps button" | "app grid" | "app menu" | "ubuntu"
        | "ubuntu button" | "start button" => "apps button in the dock",
        _ => return None,
    })
}

/// Reads the list as the desktop prints it: "['a.desktop', 'b.desktop']". What
/// stands between two quotes is every second piece of the text.
fn read_list(value: &str) -> Vec<String> {
    value
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Writes the names the way the desktop wants its list. An empty list needs its
/// type in front ("@as"), or gsettings can not read it.
fn write_list(ids: &[String]) -> String {
    let ids: Vec<String> = ids.iter().map(|id| format!("'{id}'")).collect();
    match ids.is_empty() {
        true => "@as []".into(),
        false => format!("[{}]", ids.join(", ")),
    }
}

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Carries out `wish` and returns the answer.
    pub(super) fn on_the_dock(&mut self, wish: Wish) -> Reply {
        match wish {
            Wish::Change(change) => self.pieces(Piece::Change(change)),
            Wish::IconsLeft => {
                let now = pieces::now(&|c| self.look_up(c));
                let at_the_bottom = now.dock.is_some_and(|(_, side)| side == Side::Bottom);
                self.pieces(Piece::Change(if at_the_bottom && now.centered {
                    Change::Centered(false)
                } else {
                    Change::DockAt(Side::Left)
                }))
            }
            Wish::Keep(names, on) => self.keep_on_the_dock(&names, on),
            Wish::Beside(what, spot) => self.beside_on_the_dock(&what, &spot),
        }
    }

    /// Puts the icon of `what` at `spot`. An app that isn't on the dock yet is
    /// added there.
    fn beside_on_the_dock(&mut self, what: &str, spot: &Spot) -> Reply {
        let before = self.look_up("gsettings get org.gnome.shell favorite-apps");
        if !before.success() {
            return Reply::sorry(t!("dock.this_desktop_has_no_dock_that"));
        }
        let before = before.stdout.trim().to_string();
        let mut ids = read_list(&before);
        let all = (self.parts.apps)();
        let find = |said: &str, ids: &[String]| -> Option<(String, String)> {
            if [OURS, "talkos", "paco"].contains(&said) {
                return Some((OUR_APP.into(), t!("dock.the_taco").into()));
            }
            // One that is there already comes first.
            let there = all
                .iter()
                .filter(|app| ids.contains(&format!("{}.desktop", app.id)));
            let there: Vec<App> = there.cloned().collect();
            let found = match apps::find(&there, said) {
                Found::One(app) => Some(app),
                _ => match apps::find(&all, said) {
                    Found::One(app) => Some(app),
                    _ => None,
                },
            };
            found.map(|app| (format!("{}.desktop", app.id), app.name))
        };
        let Some((id, name)) = find(what, &ids) else {
            return Reply::sorry(t!("dock.i_cant_find_an_app_called", name = what));
        };
        let (at, says) = match spot {
            Spot::First => (0, t!("dock.is_first", name = name)),
            Spot::Last => (usize::MAX, t!("dock.is_last", name = name)),
            Spot::Before(other) | Spot::After(other) => {
                let beside = find(other, &ids).filter(|(there, _)| ids.contains(there));
                let Some((there, other)) = beside.filter(|(there, _)| *there != id) else {
                    return Reply::sorry(t!("dock.theres_no_pinned_to_the_dock", name = other));
                };
                // The place is counted without the icon that moves, because it
                // is taken out before it is put in again.
                let rest = ids.iter().filter(|one| **one != id);
                let at = rest.into_iter().position(|one| *one == there);
                let at = at.unwrap_or_default();
                match spot {
                    Spot::Before(_) => (at, t!("dock.is_left_of", name = name, other = other)),
                    _ => (at + 1, t!("dock.is_right_of", name = name, other = other)),
                }
            }
        };
        ids.retain(|one| *one != id);
        ids.insert(at.min(ids.len()), id);
        let ids = write_list(&ids);
        if ids == before {
            return Reply::say(t!("dock.is_there_already"));
        }
        let set = |value: &str| {
            format!(
                "gsettings set org.gnome.shell favorite-apps {}",
                quote(value)
            )
        };
        let outcome = self.run_quietly(&set(&ids));
        if !outcome.success() {
            return Reply::sorry(t!("dock.that_didnt_change")).details(outcome.stderr);
        }
        self.remember_change(&says, "the dock".into(), Vec::new(), vec![set(&before)])
    }

    /// Puts the apps with these names on the dock (`on` is true) or takes them
    /// off. If one name fits several apps, or none, nothing changes and the
    /// answer says so.
    fn keep_on_the_dock(&mut self, names: &[String], on: bool) -> Reply {
        if let [name] = names {
            if let Some(setting) = part_of_the_dock(name) {
                return self.change_setting(&Ask {
                    setting: setting.into(),
                    to: if on { To::On } else { To::Off },
                });
            }
        }
        let get = "gsettings get org.gnome.shell favorite-apps";
        let before = self.look_up(get);
        if !before.success() {
            return Reply::sorry(t!("dock.this_desktop_has_no_dock_that"));
        }
        let before = before.stdout.trim().to_string();
        let mut ids = read_list(&before);
        let file = |app: &App| format!("{}.desktop", app.id);
        // Only what is there can be taken off.
        let installed: Vec<App> = (self.parts.apps)()
            .into_iter()
            .filter(|app| on || ids.contains(&file(app)))
            .collect();
        let (mut done, mut already) = (Vec::new(), Vec::new());
        for name in names {
            let app = match apps::find(&installed, name) {
                Found::One(app) => app,
                Found::Several(options) => {
                    let to = if on { "to" } else { "from" };
                    let verb = if on { "add" } else { "remove" };
                    return options.into_iter().take(4).fold(
                        Reply::ask_back(t!("dock.which_do_you_mean", name = name)),
                        |reply, app| {
                            let say = t!("dock.the_dock", verb = verb, name = app.name, to = to);
                            reply.choice(app.name, say)
                        },
                    );
                }
                Found::Nothing if on => {
                    return Reply::sorry(t!("dock.i_cant_find_an_app_called", name = name))
                }
                Found::Nothing => {
                    return Reply::sorry(t!("dock.theres_no_pinned_to_the_dock", name = name))
                }
            };
            let id = file(&app);
            match (on, ids.contains(&id)) {
                (true, true) => already.push(app.name),
                (true, false) => {
                    ids.push(id);
                    done.push(app.name);
                }
                _ => {
                    ids.retain(|there| *there != id);
                    done.push(app.name);
                }
            }
        }
        if done.is_empty() {
            return Reply::say(t!(
                "dock.is_on_the_dock_already",
                already = already.join(" and ")
            ));
        }
        let set = |value: &str| {
            format!(
                "gsettings set org.gnome.shell favorite-apps {}",
                quote(value)
            )
        };
        let outcome = self.run_quietly(&set(&write_list(&ids)));
        if !outcome.success() {
            return Reply::sorry(t!("dock.that_didnt_change")).details(outcome.stderr);
        }
        let which = done.join(" and ");
        let count = done.len();
        let says = match on {
            true => t!("dock.on_the_dock_now", which = which, count = count),
            false => t!(
                "dock.off_the_dock_whats_running_still",
                which = which,
                count = count
            ),
        };
        self.remember_change(&says, "the dock".into(), Vec::new(), vec![set(&before)])
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::assistant::pieces;

    /// Reads a whole sentence the way the assistant does, through pieces.rs.
    /// Returns the wish if it is one about the dock.
    fn said(text: &str) -> Option<Wish> {
        match pieces::understand(text)? {
            Piece::OnTheDock(wish) => Some(wish),
            _ => None,
        }
    }

    /// Proves that many ways to ask for centered icons, or against them, are
    /// read.
    #[test]
    fn icons_in_the_middle_in_many_words() {
        for text in [
            "make icons in taskbar centered",
            "center the taskbar icons",
            "center the icons in the task bar",
            "centre the dock",
            "put the icons in the middle of the dock",
            "i want the taskbar icons in the middle",
            "can you center my taskbar",
            "taskbar icons centered",
            "center the icons",
            "make the ubuntu bar centered",
            "move the apps to the center of the taskbar",
            "put my apps in the middle of the task bar please",
        ] {
            let wish = Some(Wish::Change(Change::Centered(true)));
            assert_eq!(said(text), wish, "{text}");
        }
        for text in [
            "don't center the taskbar icons",
            "stop centering the taskbar",
            "uncenter the dock icons",
            "put the dock icons at the start",
        ] {
            let wish = Some(Wish::Change(Change::Centered(false)));
            assert_eq!(said(text), wish, "{text}");
        }
        assert_eq!(
            said("move the taskbar icons to the left"),
            Some(Wish::IconsLeft)
        );
    }

    /// Proves that a long and a short dock are told apart.
    #[test]
    fn as_long_as_the_screen_or_as_its_icons() {
        for (text, long) in [
            ("make the taskbar stretch all the way across", true),
            ("make the dock full width", true),
            ("make the taskbar longer", true),
            ("don't stretch the dock", false),
            ("make the dock shorter", false),
            ("make the dock float like a mac", false),
        ] {
            let wish = Some(Wish::Change(Change::Long(long)));
            assert_eq!(said(text), wish, "{text}");
        }
    }

    /// Proves that the names of apps are found, and whether they go on or off.
    #[test]
    fn apps_go_on_and_off_the_dock() {
        let keep = |names: &[&str], on| {
            let names = names.iter().map(|n| n.to_string()).collect();
            Some(Wish::Keep(names, on))
        };
        for (text, wish) in [
            ("pin firefox to the taskbar", keep(&["firefox"], true)),
            ("add text editor to the dock", keep(&["text editor"], true)),
            (
                "please put firefox and files on the dock",
                keep(&["firefox", "files"], true),
            ),
            ("remove the help icon from the dock", keep(&["help"], false)),
            ("take help off the taskbar", keep(&["help"], false)),
            ("get rid of the cd in the dock", keep(&["cd"], false)),
            ("unpin files from my task bar", keep(&["files"], false)),
        ] {
            assert_eq!(said(text), wish, "{text}");
        }
    }

    /// Proves that places beside another icon and at the ends are read, and
    /// that windows and the desktop are left alone.
    #[test]
    fn an_icon_goes_beside_another() {
        let before =
            |what: &str, other: &str| Some(Wish::Beside(what.into(), Spot::Before(other.into())));
        let after =
            |what: &str, other: &str| Some(Wish::Beside(what.into(), Spot::After(other.into())));
        for (text, wish) in [
            ("put firefox left of the taco", before("firefox", "taco")),
            (
                "can you move the firefox icon to the right of files",
                after("firefox", "files"),
            ),
            (
                "move text editor next to files on the dock",
                after("text editor", "files"),
            ),
            (
                "put the taco before firefox in the taskbar please",
                before("taco", "firefox"),
            ),
            (
                "move files to the end of the dock",
                Some(Wish::Beside("files".into(), Spot::Last)),
            ),
            (
                "put spotify first on the taskbar",
                Some(Wish::Beside("spotify".into(), Spot::First)),
            ),
            // Windows stand beside each other too.
            ("put firefox left of files", None),
            ("move the dock to the left of the screen", None),
            (
                "move the icons to the start of the dock",
                Some(Wish::Change(Change::Centered(false))),
            ),
            ("put the icon on the desktop next to the trash", None),
        ] {
            assert_eq!(said(text), wish, "{text}");
        }
    }

    /// Proves that sentences about other things give no wish about the dock.
    #[test]
    fn other_sentences_are_left_alone() {
        for text in [
            "center the title in my document",
            "center the picture",
            "put the window in the middle",
            "center the icons on the desktop",
            "what is in the middle of the dock",
            "remove the dock",
            "add the dock at the bottom",
            "how do i center the dock icons",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    /// Proves that the list of the desktop survives reading and writing, also
    /// when it is empty.
    #[test]
    fn the_list_of_the_desktop_is_read_and_written() {
        let ids = read_list("['a_b.desktop', 'org.gnome.Nautilus.desktop']");
        assert_eq!(ids, ["a_b.desktop", "org.gnome.Nautilus.desktop"]);
        assert_eq!(
            write_list(&ids),
            "['a_b.desktop', 'org.gnome.Nautilus.desktop']"
        );
        assert_eq!(read_list("@as []").len(), 0);
        assert_eq!(write_list(&[]), "@as []");
    }
}

// END OF FILE
