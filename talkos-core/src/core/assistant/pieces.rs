//! "Add the task bar at the bottom", "hide the top bar", "a clean screen":
//! the desktop, piece by piece, in anyone's own words.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::pieces::{self, Now, Side, Wish as Change};
use crate::core::desktop::preferences::{Ask, To};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// "What can I change on the desktop?"
    What,
    /// "The desktop I had before."
    Before,
    /// "Move the dock", without a place.
    WhichSide,
    /// A bar at the top is the top bar. The dock can't go there.
    DockOnTop,
    /// The one that the bare screen of version 0.2 took away.
    OldWallpaper,
    Change(Change),
}

/// A setting that is a piece of the desktop, when a model picked it.
pub(super) fn of_setting(ask: &Ask) -> Option<Change> {
    let shown = match &ask.to {
        To::On => Some(true),
        To::Off => Some(false),
        _ => None,
    };
    let to = match &ask.to {
        To::Exactly(to) => to.as_str(),
        _ => "",
    };
    match (ask.setting.as_str(), shown, to) {
        ("dock", _, "left") => Some(Change::DockAt(Side::Left)),
        ("dock", _, "right") => Some(Change::DockAt(Side::Right)),
        ("dock", _, "bottom") => Some(Change::DockAt(Side::Bottom)),
        ("dock in sight", Some(shown), _) => Some(Change::Dock(shown)),
        ("top bar", Some(shown), _) => Some(Change::TopBar(shown)),
        ("corner clock", Some(shown), _) => Some(Change::Clock(shown)),
        ("place of the clock", _, to) => ["top-left", "top-right", "bottom-left", "bottom-right"]
            .into_iter()
            .find(|corner| *corner == to)
            .map(Change::ClockAt),
        _ => None,
    }
}

/// Names of a piece that are more than one word, as one.
const NAMES: &[(&str, &str)] = &[
    ("bar with the apps on it", "dock"),
    ("bar with the apps", "dock"),
    ("bar with my apps", "dock"),
    ("bar with the icons", "dock"),
    ("ubuntu task bar", "dock"),
    ("ubuntu taskbar", "dock"),
    ("ubuntu dock", "dock"),
    ("ubuntu bar", "dock"),
    ("windows taskbar", "dock"),
    ("app launcher", "dock"),
    ("task bar", "dock"),
    ("apps bar", "dock"),
    ("app bar", "dock"),
    ("icon bar", "dock"),
    ("side bar", "dock"),
    ("start bar", "dock"),
    ("launch bar", "dock"),
    ("bar at the top", "topbar"),
    ("bar on the top", "topbar"),
    ("bar on top", "topbar"),
    ("bar up top", "topbar"),
    ("top panel", "topbar"),
    ("menu bar", "topbar"),
    ("status bar", "topbar"),
    ("upper bar", "topbar"),
    ("top bar", "topbar"),
    ("icons on the desktop", "icons"),
    ("icons on my desktop", "icons"),
    ("icons from the desktop", "icons"),
    ("icons from my desktop", "icons"),
    ("desktop icons", "icons"),
    ("clock in the corner", "clock"),
    ("corner clock", "clock"),
    ("get rid of", "hide"),
    ("take away", "hide"),
    ("take off", "hide"),
    ("turn off", "hide"),
    ("switch off", "hide"),
    ("don't want", "hide"),
    ("dont want", "hide"),
    ("do not want", "hide"),
    ("bring back", "show"),
    ("turn on", "show"),
    ("switch on", "show"),
    ("give me", "show"),
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let mut low = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    for clean in [
        "bare desktop",
        "bare screen",
        "clear the screen",
        "clear my screen",
        "clean desktop",
        "clean screen",
        "empty desktop",
        "empty screen",
        "minimal desktop",
        "go minimal",
        "hide everything",
        "give me a bare desktop",
        "give me a bare screen",
        "give me a clean screen",
        "give me a clean desktop",
        "make the desktop bare",
        "turn on the bare desktop",
        "hide all the bars",
        "hide all bars",
    ] {
        if low.trim_start_matches("please ") == clean {
            return Some(Wish::Change(Change::HideAll));
        }
    }
    for normal in [
        "normal desktop",
        "usual desktop",
        "ubuntu desktop",
        "regular desktop",
        "standard desktop",
        "default desktop",
        "give me the normal desktop",
        "give me the normal desktop back",
        "give me the usual desktop",
        "give me my desktop back",
        "bring back the desktop",
        "bring back the normal desktop",
        "bring my desktop back",
        "go back to the normal desktop",
        "turn off the bare desktop",
        "show everything again",
        "show all the bars",
    ] {
        if low.trim_start_matches("please ") == normal {
            return Some(Wish::Change(Change::ShowAll));
        }
    }
    if low.contains("old wallpaper") || low.contains("wallpaper i had before") {
        return Some(Wish::OldWallpaper);
    }
    if let Some(wish) = about_all_of_it(&low) {
        return Some(wish);
    }

    for (many, one) in NAMES {
        low = format!(" {low} ")
            .replace(&format!(" {many} "), &format!(" {one} "))
            .trim()
            .to_string();
    }
    let words: Vec<&str> = low.split(' ').collect();
    if words.len() > 16 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = [
        "what", "what's", "why", "who", "how", "when", "which", "does", "is",
    ];
    if asks.contains(&words[0]) {
        return None;
    }
    // Just "the bar" is the one with the apps, unless it is at the top.
    let some_bar = has(&["bar", "bars"]) && !has(&["top", "topbar", "panel", "icons", "clock"]);
    let piece = match (
        has(&["dock", "taskbar", "launcher", "sidebar"]) || some_bar,
        has(&["topbar", "panel"]),
        has(&["icons"]),
        has(&["clock"]),
    ) {
        (true, false, _, false) => "dock",
        (false, true, false, false) => "top bar",
        (false, false, true, false) => "icons",
        (false, false, false, true) => "clock",
        _ => return None,
    };
    const PLACES: &[&str] = &["left", "right", "bottom", "top"];
    // "Put it along the bar" is about my own window.
    if has(&["along"]) && !has(PLACES) {
        return None;
    }
    const HIDES: &[&str] = &[
        "hide", "remove", "lose", "no", "disable", "without", "kill", "delete", "close",
    ];
    const SHOWS: &[&str] = &[
        "show",
        "add",
        "want",
        "restore",
        "unhide",
        "display",
        "need",
        "back",
        "enable",
        "see",
        "get",
        "bring",
        "where's",
        "where",
        "missing",
        "gone",
        "disappeared",
        "have",
        "open",
        "again",
        "return",
    ];
    const MOVES: &[&str] = &[
        "put", "move", "place", "set", "stick", "make", "switch", "change",
    ];
    const SMALL: &[&str] = &[
        "the", "a", "an", "my", "to", "at", "on", "in", "of", "please", "can", "you", "could", "i",
        "i'd", "like", "would", "it", "side", "corner", "edge", "screen", "desktop", "ubuntu",
        "ubuntu's", "me", "is", "are", "all", "with", "and", "just", "now", "hey", "paco", "go",
        "be", "did", "from", "for", "that", "normal", "whole", "small", "little", "there", "so",
        "us", "let", "let's", "should", "instead", "bar", "down", "along",
    ];
    let named = [
        "dock", "taskbar", "launcher", "sidebar", "topbar", "panel", "icons", "clock",
    ];
    // "Add Firefox to the dock" is about Firefox.
    let known = words.iter().all(|w| {
        [PLACES, HIDES, SHOWS, MOVES, SMALL, &named[..]]
            .iter()
            .any(|list| list.contains(w))
    });
    if !known {
        return None;
    }
    let wants = has(SHOWS) || has(MOVES);
    let hides = has(HIDES);
    let places: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| PLACES.contains(w))
        .collect();
    let only_named = words.len() <= 2 && !hides && !wants && places.is_empty();
    // One word alone may be the start of anything.
    if only_named {
        return None;
    }
    Some(match piece {
        "dock" => {
            if hides {
                return Some(Wish::Change(Change::Dock(false)));
            }
            match places.as_slice() {
                ["left"] => Wish::Change(Change::DockAt(Side::Left)),
                ["right"] => Wish::Change(Change::DockAt(Side::Right)),
                ["bottom"] => Wish::Change(Change::DockAt(Side::Bottom)),
                ["top"] => Wish::DockOnTop,
                // "Down there."
                [] if has(&["down"]) => Wish::Change(Change::DockAt(Side::Bottom)),
                [] if has(SHOWS) || has(&["put"]) => Wish::Change(Change::Dock(true)),
                [] if has(&["move", "place"]) => Wish::WhichSide,
                _ => return None,
            }
        }
        "top bar" => match (hides, wants) {
            (true, _) => Wish::Change(Change::TopBar(false)),
            (false, true) if places.iter().all(|p| *p == "top") => {
                Wish::Change(Change::TopBar(true))
            }
            _ => return None,
        },
        "icons" => match (hides, has(SHOWS) || has(&["put"])) {
            (true, _) => Wish::Change(Change::Icons(false)),
            (false, true) if places.is_empty() => Wish::Change(Change::Icons(true)),
            _ => return None,
        },
        _ => {
            if hides {
                return Some(Wish::Change(Change::Clock(false)));
            }
            let across = places.iter().find(|p| ["left", "right"].contains(p));
            let down = places.iter().find(|p| ["top", "bottom"].contains(p));
            match (down, across) {
                (Some(&"top"), Some(&"left")) => Wish::Change(Change::ClockAt("top-left")),
                (Some(&"bottom"), Some(&"left")) => Wish::Change(Change::ClockAt("bottom-left")),
                (Some(&"bottom"), Some(_)) => Wish::Change(Change::ClockAt("bottom-right")),
                (Some(_), Some(_)) => Wish::Change(Change::ClockAt("top-right")),
                (None, None) if has(SHOWS) || has(&["put"]) => Wish::Change(Change::Clock(true)),
                _ => return None,
            }
        }
    })
}

/// Questions about the whole of it, and "the old desktop".
fn about_all_of_it(low: &str) -> Option<Wish> {
    let words: Vec<&str> = low.split(' ').collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 14 || !has(&["desktop", "desktops"]) {
        return None;
    }
    // Things that are on a desktop, or about one.
    if has(&[
        "icon",
        "icons",
        "file",
        "files",
        "folder",
        "background",
        "wallpaper",
        "picture",
        "put",
        "color",
        "size",
        "computer",
        "app",
        "dock",
        "bar",
        "clock",
        "taskbar",
        "bar's",
    ]) {
        return None;
    }
    let asks = has(&["what", "which", "how", "options", "pieces", "parts"]);
    if (asks || words.len() <= 4)
        && (has(&[
            "change",
            "customize",
            "customise",
            "options",
            "pieces",
            "parts",
            "adjust",
            "choose",
            "personalize",
        ]) || has(&["desktops"]))
    {
        return Some(Wish::What);
    }
    has(&[
        "old", "other", "previous", "before", "back", "earlier", "last",
    ])
    .then_some(Wish::Before)
}

impl Assistant {
    /// Once after an update from 0.2, so that the screen stays as it was.
    pub fn carry_over_desktop(&self) {
        pieces::carry_over(&|command| self.look_up(command));
    }

    pub(super) fn pieces(&mut self, wish: Wish) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(format!(
                "I don't know how {} puts its desktop together yet.",
                self.parts.desktop.name()
            ));
        }
        match wish {
            Wish::Change(change) => self.change_piece(&change),
            Wish::What => self.what_can_change(),
            Wish::WhichSide => Reply::say("Where should the dock go?")
                .choice("Left", "put the dock on the left")
                .choice("Bottom", "put the dock at the bottom")
                .choice("Right", "put the dock on the right"),
            Wish::DockOnTop => {
                Reply::sorry("Ubuntu's dock can't go to the top. It can go to these.")
                    .choice("Left", "put the dock on the left")
                    .choice("Bottom", "put the dock at the bottom")
                    .choice("Right", "put the dock on the right")
            }
            Wish::OldWallpaper => {
                let steps = pieces::old_wallpaper(&pieces::before(), &|c| self.look_up(c));
                if steps.is_empty() {
                    // What I changed is in the list of what I can undo.
                    return self.put_back_about("background");
                }
                let (back, undo): (Vec<String>, Vec<String>) = steps.into_iter().unzip();
                for command in back {
                    self.run_quietly(&command);
                }
                self.remember_change(
                    "Your wallpaper is back.",
                    "background".to_string(),
                    Vec::new(),
                    undo,
                )
            }
            Wish::Before => {
                // What I changed last about it, taken back.
                let last =
                    self.parts.undo.all().into_iter().rev().find(|change| {
                        !change.undone && ALL_ABOUT.contains(&change.about.as_str())
                    });
                match last {
                    Some(change) => self.put_back_about(&change.about),
                    None => self.what_can_change(),
                }
            }
        }
    }

    fn change_piece(&mut self, wish: &Change) -> Reply {
        let before = pieces::now(&|c| self.look_up(c));
        let missing = match wish {
            Change::Dock(_) | Change::DockAt(_) if before.dock.is_none() => {
                Some("This desktop has no dock that I know.")
            }
            Change::Icons(_) if before.icons.is_none() => Some(
                "This desktop can't show icons yet. Ubuntu's own add-on for that isn't installed.",
            ),
            _ => None,
        };
        if let Some(missing) = missing {
            return Reply::sorry(missing);
        }
        let done = pieces::change(wish, &|c| self.run_quietly(c));
        if done.undo.is_empty() {
            return match done.failed.first() {
                Some(why) => Reply::sorry("That didn't change.").details(why.clone()),
                None => Reply::say(already(wish, &before)),
            };
        }
        let mut says = says(wish, &before);
        // Until the next login the extension of the version before runs.
        let through_us = matches!(
            wish,
            Change::TopBar(_)
                | Change::Clock(_)
                | Change::ClockAt(_)
                | Change::HideAll
                | Change::ShowAll
        );
        if through_us && !self.extension_is_new() {
            says.push_str(" You'll see all of it once you've logged out and in.");
        }
        let reply = self.remember_change(&says, about(wish).to_string(), Vec::new(), done.undo);
        let plain = *wish == Change::ShowAll
            && !pieces::old_wallpaper(&pieces::before(), &|c| self.look_up(c)).is_empty();
        match plain {
            true => reply.choice(
                "Bring back the wallpaper too",
                "bring back my old wallpaper",
            ),
            false => reply,
        }
    }

    fn extension_is_new(&self) -> bool {
        self.look_up(
            "gdbus introspect --session --dest org.talkos.Desktop \
             --object-path /org/talkos/Desktop | grep -q Pieces",
        )
        .success()
    }

    /// Every piece, how it is now, and a press that changes it.
    fn what_can_change(&mut self) -> Reply {
        let now = pieces::now(&|c| self.look_up(c));
        let mut reply = Reply::say(
            "It's one desktop, and each piece is yours. This is how it is now. Press one to \
             change it, or say it your own way.",
        );
        if let Some((shown, side)) = now.dock {
            reply = if shown {
                let next = match side {
                    Side::Left => Side::Bottom,
                    Side::Bottom => Side::Right,
                    Side::Right => Side::Left,
                };
                reply
                    .choice(
                        format!("The dock is in sight, at the {}. Hide it", side.name()),
                        "hide the dock",
                    )
                    .choice(
                        format!("Move the dock to the {}", next.name()),
                        format!("put the dock at the {}", next.name()),
                    )
            } else {
                reply.choice("The dock is hidden. Show it", "show the dock")
            };
        }
        reply = match now.top_bar {
            true => reply.choice("The top bar is in sight. Hide it", "hide the top bar"),
            false => reply.choice("The top bar is hidden. Show it", "show the top bar"),
        };
        reply = match now.clock {
            true => reply.choice(
                format!("A clock is in the {} corner. Hide it", now.corner),
                "hide the clock",
            ),
            false => reply.choice("No clock in a corner. Show one", "show the clock"),
        };
        reply = match now.icons {
            Some(true) => reply.choice(
                "Icons are on the desktop. Hide them",
                "hide the desktop icons",
            ),
            Some(false) => reply.choice("Icons are hidden. Show them", "show the desktop icons"),
            None => reply,
        };
        reply = match now.dark {
            true => reply.choice("It's dark. Make it light", "make everything light"),
            false => reply.choice("It's light. Make it dark", "make everything dark"),
        };
        reply
            .choice("Change the background", "open background settings")
            .choice("Which key opens me", "what key opens you")
            .choice("Hide everything at once", "hide everything")
            .for_anyone()
    }
}

/// What the changes here are called in the list of what can be undone.
const ALL_ABOUT: &[&str] = &[
    "the dock",
    "the top bar",
    "the clock in the corner",
    "the icons on the desktop",
    "the desktop",
    // Up to version 0.2.
    "the bare desktop",
    "the usual desktop",
];

fn about(wish: &Change) -> &'static str {
    match wish {
        Change::Dock(_) | Change::DockAt(_) => ALL_ABOUT[0],
        Change::TopBar(_) => ALL_ABOUT[1],
        Change::Clock(_) | Change::ClockAt(_) => ALL_ABOUT[2],
        Change::Icons(_) => ALL_ABOUT[3],
        Change::HideAll | Change::ShowAll => ALL_ABOUT[4],
    }
}

fn at(side: Side) -> &'static str {
    match side {
        Side::Left => "on the left",
        Side::Right => "on the right",
        Side::Bottom => "at the bottom",
    }
}

fn says(wish: &Change, before: &Now) -> String {
    let side = before.dock.map_or(Side::Left, |(_, side)| side);
    match wish {
        Change::Dock(true) => format!("The dock is back, {}.", at(side)),
        Change::Dock(false) => "The dock is hidden. \"Show the dock\" brings it back.".into(),
        Change::DockAt(side) => format!("The dock is {} now.", at(*side)),
        Change::TopBar(true) => "The top bar is back.".into(),
        Change::TopBar(false) => {
            "The top bar is hidden. \"Show the top bar\" brings it back.".into()
        }
        Change::Clock(true) => "There's a clock in the corner now.".into(),
        Change::Clock(false) => "The clock in the corner is gone.".into(),
        Change::ClockAt(corner) => {
            format!(
                "The clock is in the {} corner now.",
                corner.replace('-', " ")
            )
        }
        Change::Icons(true) => "Icons are on the desktop again.".into(),
        Change::Icons(false) => "The icons are hidden. The files are still there.".into(),
        Change::HideAll => "The bars, the dock and the icons are out of sight. You can bring back \
                            any of them alone, like \"show the dock\"."
            .into(),
        Change::ShowAll => "The top bar, the dock and the icons are back.".into(),
    }
}

fn already(wish: &Change, now: &Now) -> String {
    match wish {
        Change::Dock(true) => {
            let side = now.dock.map_or(Side::Left, |(_, side)| side);
            format!("The dock is there already, {}.", at(side))
        }
        Change::DockAt(side) => format!("The dock is {} already.", at(*side)),
        _ => "It's like that already.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_goes_by_many_names() {
        let change = |c| Some(Wish::Change(c));
        for (text, wish) in [
            (
                "add the ubuntu task bar to the bottom",
                change(Change::DockAt(Side::Bottom)),
            ),
            (
                "put the taskbar on the left",
                change(Change::DockAt(Side::Left)),
            ),
            (
                "move the dock to the right side",
                change(Change::DockAt(Side::Right)),
            ),
            (
                "dock on the left please",
                change(Change::DockAt(Side::Left)),
            ),
            ("i want the bar with the apps", change(Change::Dock(true))),
            ("give me the app bar", change(Change::Dock(true))),
            ("bring back the launcher", change(Change::Dock(true))),
            ("show the dock", change(Change::Dock(true))),
            ("where is my dock", change(Change::Dock(true))),
            ("where did the taskbar go", change(Change::Dock(true))),
            ("add a task bar", change(Change::Dock(true))),
            ("hide the dock", change(Change::Dock(false))),
            ("get rid of the ubuntu bar", change(Change::Dock(false))),
            ("i don't want the dock", change(Change::Dock(false))),
            ("move the dock", Some(Wish::WhichSide)),
            ("put the dock at the top", Some(Wish::DockOnTop)),
            ("hide the top bar", change(Change::TopBar(false))),
            (
                "show the bar at the top again",
                change(Change::TopBar(true)),
            ),
            ("i want the top bar back", change(Change::TopBar(true))),
            (
                "remove the icons from the desktop",
                change(Change::Icons(false)),
            ),
            ("show my desktop icons", change(Change::Icons(true))),
            ("show the clock", change(Change::Clock(true))),
            ("hide the clock", change(Change::Clock(false))),
            (
                "put the clock in the bottom left corner",
                change(Change::ClockAt("bottom-left")),
            ),
            ("bare screen", change(Change::HideAll)),
            ("Hide everything.", change(Change::HideAll)),
            ("normal desktop", change(Change::ShowAll)),
            ("what can I change on the desktop?", Some(Wish::What)),
            ("customize my desktop", Some(Wish::What)),
            ("what desktops are there?", Some(Wish::What)),
            ("old desktop", Some(Wish::Before)),
            ("how do I get the other desktop back", Some(Wish::Before)),
            ("give me the desktop I had before", Some(Wish::Before)),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
    }

    #[test]
    fn what_only_mentions_a_piece_is_left_alone() {
        for text in [
            "add firefox to the dock",
            "make the dock icons bigger",
            "what is the dock",
            "show seconds on the clock",
            "set the clock to 24 hours",
            "what is on my desktop",
            "put the file back on the desktop",
            "put a home icon on the desktop",
            "change the desktop background back",
            "dock",
            "panel",
            "auto-hide the dock",
            "open the clock app",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
