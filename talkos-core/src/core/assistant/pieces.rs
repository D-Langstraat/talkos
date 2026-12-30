// ============================================================================
// File: talkos-core/src/core/assistant/pieces.rs
// Module: Pieces (of the desktop)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Add the task bar at the bottom", "hide the top bar", "a clean screen":
// the desktop, piece by piece, in anyone's own words.
//
//   - The pieces are the dock, the top bar, the clock, the icons and the
//     wallpaper.
//   - How it fits in: this file reads the words and gives the answer.
//     core/desktop/pieces.rs knows the settings and makes the change.
//   - Every change can be undone. The commands for that come back with it.
//   - Limit: a sentence with a word that is not in the lists is about
//     something else and is left alone.
// ============================================================================

use super::clock;
use super::dock;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::pieces::{self, Now, Side, Wish as Change};
use crate::core::desktop::preferences::{Ask, To};
use crate::core::theme::{Clock, Theme};
use crate::t;

/// What someone wants to know or change about the pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// "What can I change on the desktop?"
    What,
    /// "The desktop I had before."
    Before,
    /// "Move the dock", without a place.
    WhichSide,
    /// The one that the bare screen of version 0.2 took away.
    OldWallpaper,
    /// A plain black background.
    NoWallpaper,
    /// "Show the time": the clock, when there is none to be seen.
    TimeOrClock,
    /// The clock to a corner, of which only a part was said: "the bottom" or
    /// "the left". First top or bottom, then left or right.
    ClockTo(Option<&'static str>, Option<&'static str>),
    /// The icons on the dock, and how long it is.
    OnTheDock(dock::Wish),
    /// One piece, or all of them, shown, hidden or moved.
    Change(Change),
}

/// Returns the change to a piece of the desktop that a setting stands for, or
/// None if it is any other setting. `ask` is what a model picked, or what
/// somebody asked for by the name of the setting.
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
        ("dock", _, "top") => Some(Change::DockAt(Side::Top)),
        ("dock in sight", Some(shown), _) => Some(Change::Dock(shown)),
        ("centered dock icons", Some(on), _) => Some(Change::Centered(on)),
        ("long dock", Some(on), _) => Some(Change::Long(on)),
        ("top bar", Some(shown), _) => Some(Change::TopBar(shown)),
        ("corner clock", Some(shown), _) => Some(Change::Clock(shown)),
        ("place of the clock", _, to) => ["top-left", "top-right", "bottom-left", "bottom-right"]
            .into_iter()
            .find(|corner| *corner == to)
            .map(Change::ClockAt),
        _ => None,
    }
}

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Names of a piece that are more than one word, and the one word for each.
/// They are replaced from top to bottom, so a longer name has to stand before
/// a shorter one that is part of it. "Hide" and "show" have such names too.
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
    ("time and date", "clock"),
    ("date and time", "clock"),
    ("time display", "clock"),
    ("clock in the corner", "clock"),
    ("corner clock", "clock"),
    ("get rid of", "hide"),
    ("take away", "hide"),
    ("take off", "hide"),
    ("turn off", "hide"),
    ("switch off", "hide"),
    ("don't want", "hide"),
    ("don't need", "hide"),
    ("don't show", "hide"),
    ("dont show", "hide"),
    ("don't display", "hide"),
    ("stop showing", "hide"),
    ("no more", "hide"),
    ("dont want", "hide"),
    ("do not want", "hide"),
    ("bring back", "show"),
    ("turn on", "show"),
    ("switch on", "show"),
    ("give me", "show"),
];

/// Reads what is wanted with the pieces of the desktop, or returns None if the
/// text is about something else.
///
/// The order of the steps matters. Whole sentences come first, then the names
/// become one word each, then come the dock, the wallpaper and the clock with
/// rules of their own, and what is left at the end is any piece with a verb or
/// a place.
pub(super) fn understand(text: &str) -> Option<Wish> {
    // "Change to desktop 2" is a place, and not the usual desktop.
    if super::place::only_goes_there(text).is_some() {
        return None;
    }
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
    for ours in [
        "talkos desktop",
        "the talkos desktop",
        "talkos look",
        "the talkos look",
        "default desktop",
        "usual desktop",
        "give me the usual desktop",
        "give me the talkos desktop",
        "go back to the talkos desktop",
        "reset my desktop",
        "reset the desktop",
        "your own desktop",
    ] {
        if low.trim_start_matches("please ") == ours {
            return Some(Wish::Change(Change::Ours));
        }
    }
    for normal in [
        "normal desktop",
        "ubuntu desktop",
        "regular desktop",
        "standard desktop",
        "ubuntu's own desktop",
        "give me the normal desktop",
        "give me the normal desktop back",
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

    let desktop = low.split(' ').any(|w| w == "desktop");
    for (many, one) in NAMES {
        low = format!(" {low} ")
            .replace(&format!(" {many} "), &format!(" {one} "))
            .trim()
            .to_string();
    }
    let mut words: Vec<&str> = low.split(' ').collect();
    if words.len() > 16 {
        return None;
    }
    if let Some(wish) = dock::beside(&words) {
        return Some(Wish::OnTheDock(wish));
    }
    if words.len() > 2 && ["what", "how"].contains(&words[0]) && words[1] == "about" {
        words.drain(..2);
    }
    // "Take Help off the taskbar" is about Help.
    if words.contains(&"take") {
        let the_clock = words.iter().any(|w| ["clock", "time"].contains(w));
        let wish = dock::understand(&words, desktop).filter(|_| !the_clock);
        if let Some(wish @ dock::Wish::Keep(..)) = wish {
            return Some(Wish::OnTheDock(wish));
        }
    }
    if on_and_off(&mut words) && only_the_time(&words) {
        return Some(Wish::Change(Change::Clock(false)));
    }
    if [
        "show the time",
        "show time",
        "bring back the time",
        "show me the time again",
    ]
    .contains(&words.join(" ").as_str())
        || words.last() == Some(&"back") && only_the_time(&words)
    {
        return Some(Wish::TimeOrClock);
    }
    the_time_is_the_clock(&mut words);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = [
        "what", "what's", "why", "who", "how", "when", "which", "does", "is",
    ];
    if asks.contains(&words[0]) {
        return None;
    }
    if let Some(wish) = about_the_wallpaper(&words) {
        return Some(wish);
    }
    if let Some(wish) = about_the_clock(&words) {
        return Some(wish);
    }
    if goes_across(&words) {
        return Some(Wish::Change(Change::DockOpposite));
    }
    if let Some(wish) = dock::understand(&words, desktop) {
        return Some(Wish::OnTheDock(wish));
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
                ["top"] => Wish::Change(Change::DockAt(Side::Top)),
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

// ============================================================================
// Internal Helpers: Reading the Words
// ============================================================================

/// Puts the verbs into one form: "turn the clock off" becomes "hide the
/// clock", wherever the "off" stands, and "turning it on" becomes "show".
/// Changes the words in place and returns whether something is to go.
fn on_and_off(words: &mut Vec<&str>) -> bool {
    for word in words.iter_mut() {
        *word = match *word {
            "turning" => "turn",
            "switching" => "switch",
            "taking" => "take",
            "hiding" => "hide",
            "removing" => "remove",
            "showing" => "show",
            "moving" => "move",
            "putting" => "put",
            "getting" => "get",
            "disabling" => "disable",
            "enabling" => "enable",
            other => other,
        };
    }
    const TURNS: &[&str] = &[
        "turn", "switch", "toggle", "flip", "shut", "turned", "switched",
    ];
    const TAKES: &[&str] = &[
        "take", "get", "make", "put", "have", "want", "keep", "leave", "go",
    ];
    // Said after the order, and no part of it.
    const TAIL: &[&str] = &[
        "please",
        "again",
        "now",
        "for",
        "me",
        "paco",
        "thanks",
        "completely",
    ];
    // The last word that belongs to the order. "Away" only counts there.
    let end = words.iter().rposition(|w| !TAIL.contains(w)).unwrap_or(0);
    let turns = words.iter().any(|w| TURNS.contains(w));
    let takes = words.iter().any(|w| TAKES.contains(w));
    let off = words.iter().position(|w| *w == "off");
    let away = words
        .iter()
        .position(|w| ["away", "gone", "out"].contains(w));
    let goes = match (off, away) {
        (Some(at), _) if turns || takes => Some(at),
        (_, Some(at)) if takes && at == end => Some(at),
        _ => None,
    };
    if let Some(at) = goes {
        words[at] = "hide";
        words.retain(|w| !TURNS.contains(w) && *w != "take");
        return true;
    }
    if turns && words.get(end) == Some(&"on") {
        words[end] = "show";
        words.retain(|w| !TURNS.contains(w));
    }
    words
        .iter()
        .any(|w| ["hide", "remove", "delete", "disable", "lose", "no"].contains(w))
}

/// Whether the dock should stay across from the window, like "keep the task
/// bar across from you" or "the dock goes opposite the smart terminal".
///
/// The other way round is about the window: "sit across from the dock". So
/// the dock has to be named before the word for across, or right after it.
fn goes_across(words: &[&str]) -> bool {
    const ACROSS: &[&str] = &["opposite", "across", "facing", "follow", "follows"];
    const AROUND: &[&str] = &[
        "the",
        "my",
        "to",
        "from",
        "of",
        "you",
        "your",
        "smart",
        "terminal",
        "talkos",
        "paco",
        "window",
        "side",
        "always",
        "keep",
        "put",
        "move",
        "place",
        "have",
        "want",
        "i",
        "i'd",
        "like",
        "make",
        "let",
        "should",
        "be",
        "go",
        "goes",
        "sit",
        "please",
        "can",
        "could",
        "it",
        "on",
        "at",
        "task",
        "bar",
        "dock",
        "taskbar",
        "launcher",
        "by",
        "itself",
        "and",
        "wherever",
        "are",
        "is",
        "set",
        "again",
        "stay",
        "whichever",
    ];
    let across = words.iter().position(|w| ACROSS.contains(w));
    let dock = words
        .iter()
        .position(|w| ["dock", "taskbar", "bar", "launcher"].contains(w));
    let other = words.iter().any(|w| ["other", "side"].contains(w));
    across
        .zip(dock)
        .is_some_and(|(across, dock)| dock < across || !other && dock == across + 1)
        && words
            .iter()
            .all(|w| ACROSS.contains(w) || AROUND.contains(w))
}

/// Whether the words are only about the time, like "hide the time". Nothing
/// else is in it, so it can't be a time to set.
fn only_the_time(words: &[&str]) -> bool {
    const AROUND: &[&str] = &[
        "hide",
        "remove",
        "delete",
        "disable",
        "lose",
        "no",
        "the",
        "my",
        "from",
        "of",
        "take",
        "get",
        "put",
        "make",
        "want",
        "i",
        "don't",
        "can",
        "you",
        "could",
        "please",
        "bring",
        "back",
        "again",
        "display",
        "completely",
        "screen",
        "desktop",
        "dock",
        "taskbar",
        "topbar",
        "corner",
        "and",
        "now",
        "a",
        "me",
        "for",
        "paco",
        "would",
        "like",
        "to",
    ];
    let time = words
        .iter()
        .filter(|w| ["time", "date"].contains(w))
        .count();
    // "No time" is what someone in a hurry says.
    (1..=2).contains(&time)
        && words.len() > 2
        && words
            .iter()
            .all(|w| AROUND.contains(w) || ["time", "date"].contains(w))
}

/// Returns the piece that a request moved, "clock" or "dock", or None if it
/// only showed or hid something.
pub(super) fn moved(text: &str) -> Option<&'static str> {
    match understand(text)? {
        Wish::ClockTo(..) | Wish::Change(Change::ClockAt(_) | Change::ClockHome) => Some("clock"),
        Wish::Change(Change::DockAt(_) | Change::DockOpposite) => Some("dock"),
        _ => None,
    }
}

/// Reads whether the wallpaper should go or come back. None if there is any
/// other word in it. Without a wallpaper the background is plain black.
fn about_the_wallpaper(words: &[&str]) -> Option<Wish> {
    const NAMES: &[&str] = &["wallpaper", "background", "backdrop"];
    const AROUND: &[&str] = &[
        "the", "my", "a", "any", "desktop", "from", "of", "please", "can", "you", "could", "i",
        "want", "again", "now", "and", "me", "for", "picture", "image", "take", "get", "make",
        "bring", "back", "put", "to", "old",
    ];
    const HIDES: &[&str] = &["hide", "remove", "delete", "disable", "lose", "no"];
    const SHOWS: &[&str] = &["show", "restore", "enable", "back", "again"];
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let fits = words.iter().all(|w| {
        [NAMES, AROUND, HIDES, SHOWS]
            .iter()
            .any(|list| list.contains(w))
    });
    if !fits || !has(NAMES) {
        return None;
    }
    match (has(HIDES), has(SHOWS)) {
        (true, _) => Some(Wish::NoWallpaper),
        (_, true) => Some(Wish::OldWallpaper),
        _ => None,
    }
}

/// Reads a question about what can be changed on the desktop, or a wish for
/// "the old desktop". None if it is about a thing on it, or something else.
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

/// The corners that the clock can be in.
const CORNERS: &[&str] = &["top-left", "top-right", "bottom-left", "bottom-right"];

/// Replaces "time" by "clock" where the clock is meant: beside a place on the
/// screen, as in "move time to bottom right". Without a place it's a question
/// or a time to set, and the words stay.
fn the_time_is_the_clock(words: &mut Vec<&str>) {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if !has(&["time", "date"]) || has(&["clock", "timer", "zone"]) {
        return;
    }
    let place = has(&[
        "left", "right", "top", "bottom", "corner", "middle", "center", "centre", "topbar", "dock",
        "taskbar", "screen", "desktop", "side", "edge",
    ]);
    let moves = has(&[
        "move", "put", "shift", "place", "bring", "drag", "stick", "hide", "remove", "take", "set",
        "make", "want", "show", "relocate", "switch", "change", "get", "delete",
    ]);
    let back = has(&["put", "move", "bring"]) && has(&["back"]);
    if place && moves || back {
        for word in words.iter_mut() {
            if matches!(*word, "time" | "date") {
                *word = "clock";
            }
        }
        // "Time and date" are two words for one clock. Side by side, only one
        // is left.
        words.dedup();
    }
}

/// Reads where the clock should go, or that it should be hidden, like "move
/// the time to the bottom right" or "put the clock back in the middle". None
/// if it is not about the clock or has any other word in it.
fn about_the_clock(words: &[&str]) -> Option<Wish> {
    const PLACES: &[&str] = &[
        "left", "right", "top", "bottom", "upper", "lower", "middle", "center", "centre",
    ];
    const VERBS: &[&str] = &[
        "move", "put", "shift", "place", "bring", "drag", "stick", "set", "make", "want",
        "relocate", "switch", "change", "get", "go", "have", "show", "return",
    ];
    const SMALL: &[&str] = &[
        "the", "a", "my", "to", "at", "on", "in", "of", "into", "please", "can", "could", "you",
        "i", "i'd", "like", "would", "it", "its", "be", "is", "corner", "side", "edge", "hand",
        "screen", "desktop", "ubuntu", "again", "back", "location", "position", "place", "spot",
        "down", "up", "over", "there", "from", "and", "just", "now", "hey", "paco", "usual",
        "normal", "original", "old", "where", "was", "belongs", "dock", "taskbar", "topbar",
        "display", "end", "part", "all", "way", "onto", "instead", "so", "that", "system",
        "computer", "clock",
    ];
    const HIDES: &[&str] = &["hide", "remove", "delete", "take", "lose", "disable"];
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if !has(&["clock"]) || has(&["icons", "icon", "apps"]) {
        return None;
    }
    let small = |w: &&&str| PLACES.contains(*w) || VERBS.contains(*w) || SMALL.contains(*w);
    if has(HIDES) {
        let fits = words
            .iter()
            .all(|w| HIDES.contains(w) || small(&w) || *w == "off");
        return fits.then_some(Wish::Change(Change::Clock(false)));
    }
    let fits = words.iter().all(|w| small(&w));
    if !fits || !(has(VERBS) || has(PLACES)) {
        return None;
    }
    let down = match (
        has(&["top", "upper", "topbar"]),
        has(&["bottom", "lower", "dock", "taskbar"]),
    ) {
        (true, false) => Some("top"),
        (false, true) => Some("bottom"),
        // "From the top to the bottom": the last one counts.
        (true, true) => words.iter().rev().find_map(|w| match *w {
            "top" | "upper" | "topbar" => Some("top"),
            "bottom" | "lower" | "dock" | "taskbar" => Some("bottom"),
            _ => None,
        }),
        _ if has(&["down"]) => Some("bottom"),
        _ => None,
    };
    let across = words.iter().rev().find_map(|w| match *w {
        "left" => Some("left"),
        "right" => Some("right"),
        _ => None,
    });
    let middle = has(&["middle", "center", "centre"]);
    match (down, across) {
        (Some("bottom"), None) if middle => None,
        (_, None) if middle => Some(Wish::Change(Change::ClockHome)),
        (_, None)
            if has(&[
                "back", "again", "usual", "normal", "original", "belongs", "was",
            ]) =>
        {
            // "Show the clock again" may be about any of them.
            (down == Some("top") || has(&["put", "move", "place", "where", "usual", "original"]))
                .then_some(Wish::Change(Change::ClockHome))
        }
        (None, None) => None,
        (Some("top"), None) if has(&["topbar"]) => Some(Wish::Change(Change::ClockHome)),
        (Some(down), Some(across)) => CORNERS
            .iter()
            .find(|corner| **corner == format!("{down}-{across}"))
            .map(|corner| Wish::Change(Change::ClockAt(corner))),
        (down, across) => Some(Wish::ClockTo(down, across)),
    }
}

// ============================================================================
// Integration Points: Changing the Desktop
// ============================================================================

impl Assistant {
    /// Turns the one switch of version 0.2 into pieces, once after an update
    /// from there, so that the screen stays as it was.
    pub fn carry_over_desktop(&self) {
        pieces::carry_over(&|command| self.look_up(command));
    }

    /// Does what was wanted with a piece and returns the answer. On a desktop
    /// that TalkOS doesn't know, it says so.
    pub(super) fn pieces(&mut self, wish: Wish) -> Reply {
        if !self.parts.desktop.has_preferences() {
            return Reply::sorry(t!(
                "pieces.i_dont_know_how_puts_its",
                name = self.parts.desktop.name()
            ));
        }
        match wish {
            Wish::Change(change) => self.change_piece(&change),
            Wish::OnTheDock(wish) => self.on_the_dock(wish),
            Wish::ClockTo(down, across) => {
                let now = pieces::now(&|c| self.look_up(c));
                // What they didn't say stays as it is now. A clock that isn't
                // in a corner yet starts from the top right.
                let (row, side) = match now.corner.split_once(' ') {
                    Some((row, side)) if now.clock => (row.to_string(), side.to_string()),
                    _ => ("top".into(), "right".into()),
                };
                let corner = format!("{}-{}", down.unwrap_or(&row), across.unwrap_or(&side));
                let corner = CORNERS.iter().find(|c| **c == corner);
                self.change_piece(&Change::ClockAt(corner.unwrap_or(&"top-right")))
            }
            Wish::What => self.what_can_change(),
            Wish::WhichSide => Reply::say(t!("pieces.where_should_the_dock_go"))
                .choice(t!("pieces.left"), "put the dock on the left")
                .choice(t!("pieces.bottom"), "put the dock at the bottom")
                .choice(t!("pieces.right"), "put the dock on the right"),
            // The engine answers with the time while a clock shows.
            Wish::TimeOrClock => self.change_piece(&Change::Clock(true)),
            Wish::NoWallpaper => self.plain_background("black", "#000000"),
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
                    t!("pieces.your_wallpaper_is_back"),
                    "background".to_string(),
                    Vec::new(),
                    undo,
                )
                .in_a_word(t!("few_words.back"), "")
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

    /// Says how a piece is, now that the last change to it was taken back.
    ///
    /// `about` is its name in the undo list and `asked` the request that was
    /// taken back. None if it isn't one of the four single pieces.
    pub(super) fn piece_again(&self, about: &str, asked: &str) -> Option<String> {
        // The first four are the single pieces. The others stand for all of it.
        if !ALL_ABOUT[..4].contains(&about) {
            return None;
        }
        let now = pieces::now(&|c| self.look_up(c));
        // Gone and here again is news in itself. Only moved is a place.
        let was_hidden = matches!(
            understand(asked),
            Some(Wish::Change(
                Change::Clock(false) | Change::Dock(false) | Change::TopBar(false)
            ))
        );
        Some(match about {
            "the dock" => match now.dock {
                Some((false, _)) => t!("pieces.the_dock_is_hidden_again").to_string(),
                Some((true, _)) if was_hidden => t!("pieces.the_dock_is_back").to_string(),
                Some((true, side)) => t!("pieces.the_dock_is_again", side = at(side)),
                None => return None,
            },
            "the top bar" if now.top_bar => t!("pieces.the_top_bar_is_back").to_string(),
            "the top bar" => t!("pieces.the_top_bar_is_hidden_again").to_string(),
            "the clock in the corner" => match (now.clock, now.clock_moved) {
                (_, _) if was_hidden => t!("pieces.the_clock_is_back").to_string(),
                (true, _) => t!("pieces.the_clock_is_in_the_corner", corner = now.corner),
                (false, true) => t!("pieces.the_clock_is_gone_again").to_string(),
                (false, false) => t!("pieces.the_clock_is_back_in_the").to_string(),
            },
            _ if now.icons == Some(true) => t!("pieces.the_icons_are_on_the_desktop").to_string(),
            _ => t!("pieces.the_icons_on_the_desktop_are").to_string(),
        })
    }

    /// Whether a clock is to be seen anywhere, in a corner or in the top bar.
    pub(super) fn clock_is_there(&self) -> bool {
        let now = pieces::now(&|c| self.look_up(c));
        now.clock || now.top_bar && !now.clock_moved
    }

    /// Changes one piece, or all at once, and returns the answer with a way
    /// back. If it was so already or can't be done here, the answer says that.
    fn change_piece(&mut self, wish: &Change) -> Reply {
        let before = pieces::now(&|c| self.look_up(c));
        // "The clock" is the one in the corner first, then the one on the bar.
        let wish = &match wish {
            Change::Clock(false) if !before.clock || before.clock_moved => Change::NoClock,
            // Where it was before it went: a corner, when one was chosen.
            Change::Clock(true) if before.clock_moved && !before.clock => {
                let chosen = !before.corner.is_empty() && before.corner != "top right";
                match chosen || !before.top_bar {
                    true => Change::Clock(true),
                    false => Change::ClockHome,
                }
            }
            other => other.clone(),
        };
        let missing = match wish {
            Change::Dock(_)
            | Change::DockAt(_)
            | Change::DockOpposite
            | Change::Centered(_)
            | Change::Long(_)
                if before.dock.is_none() =>
            {
                Some(t!("pieces.this_desktop_has_no_dock_that"))
            }
            Change::Icons(_) if before.icons.is_none() => {
                Some(t!("pieces.this_desktop_cant_show_icons_yet"))
            }
            _ => None,
        };
        if let Some(missing) = missing {
            return Reply::sorry(missing);
        }
        let done = pieces::change(wish, &|c| self.run_quietly(c));
        let hides = matches!(wish, Change::Clock(false) | Change::NoClock);
        let in_the_bar = Theme::load().clock != Clock::Gone;
        if done.undo.is_empty() && done.failed.is_empty() {
            // Nothing to do for that one, so it was the other.
            if hides && in_the_bar {
                return self.set_clock(clock::Wish::Hide);
            }
            if matches!(wish, Change::Clock(true) | Change::ClockHome) && !in_the_bar {
                return self.set_clock(clock::Wish::Show);
            }
        }
        if done.undo.is_empty() {
            return match done.failed.first() {
                Some(why) => Reply::sorry(t!("pieces.that_didnt_change")).details(why.clone()),
                None => Reply::so_already(already(wish, &before)),
            };
        }
        let mut says = says(wish, &before);
        let whole = says.len();
        // Until the next login the extension of the version before runs.
        // These changes are made by the desktop part of TalkOS, and not by
        // Ubuntu.
        let through_us = matches!(
            wish,
            Change::TopBar(_)
                | Change::Clock(_)
                | Change::ClockAt(_)
                | Change::ClockHome
                | Change::NoClock
                | Change::DockOpposite
                | Change::HideAll
                | Change::ShowAll
                | Change::Ours
        );
        if *wish == Change::ClockHome && !before.top_bar {
            says.push_str(t!("pieces.the_top_bar_is_hidden_so"));
        }
        if through_us && !self.extension_is_new() {
            says.push_str(t!("pieces.youll_see_all_of_it_once"));
        }
        let mut reply = self
            .remember_change(&says, about(wish).to_string(), Vec::new(), done.undo)
            .in_a_word(in_a_word(wish), &says[whole..]);
        if hides && in_the_bar {
            reply = reply.choice(t!("clock.in_the_bar_too"), clock::HIDE);
        }
        let plain = *wish == Change::ShowAll
            && !pieces::old_wallpaper(&pieces::before(), &|c| self.look_up(c)).is_empty();
        match plain {
            true => reply.choice(
                t!("pieces.bring_back_the_wallpaper_too"),
                "bring back my old wallpaper",
            ),
            false => reply,
        }
    }

    /// Whether the desktop part that runs now already knows how to move the
    /// clock. After an update, the old one runs until the next login.
    fn extension_is_new(&self) -> bool {
        self.look_up(
            "gdbus introspect --session --dest org.talkos.Desktop \
             --object-path /org/talkos/Desktop | grep -q MovesClock",
        )
        .success()
    }

    /// Returns a list of every piece and how it is now, with a button for each
    /// that changes it.
    fn what_can_change(&mut self) -> Reply {
        let now = pieces::now(&|c| self.look_up(c));
        let mut reply = Reply::say(t!("pieces.its_one_desktop_and_each_piece"));
        if let Some((shown, side)) = now.dock {
            reply = if shown {
                let next = match side {
                    Side::Left => Side::Bottom,
                    Side::Bottom => Side::Right,
                    Side::Right | Side::Top => Side::Left,
                };
                reply
                    .choice(
                        t!("pieces.the_dock_is_in_sight_at", name = side.name()),
                        "hide the dock",
                    )
                    .choice(
                        t!("pieces.move_the_dock_to_the", name = next.name()),
                        format!("put the dock at the {}", next.name()),
                    )
            } else {
                reply.choice(t!("pieces.the_dock_is_hidden_show_it"), "show the dock")
            };
        }
        reply = match now.top_bar {
            true => reply.choice(t!("pieces.the_top_bar_is_in_sight"), "hide the top bar"),
            false => reply.choice(t!("pieces.the_top_bar_is_hidden_show"), "show the top bar"),
        };
        reply = match now.clock {
            true => reply.choice(
                t!("pieces.a_clock_is_in_the_corner", corner = now.corner),
                "hide the clock",
            ),
            false => reply.choice(t!("pieces.no_clock_in_a_corner_show"), "show the clock"),
        };
        reply = match now.icons {
            Some(true) => reply.choice(
                t!("pieces.icons_are_on_the_desktop_hide"),
                "hide the desktop icons",
            ),
            Some(false) => reply.choice(
                t!("pieces.icons_are_hidden_show_them"),
                "show the desktop icons",
            ),
            None => reply,
        };
        reply = match now.dark {
            true => reply.choice(t!("pieces.its_dark_make_it_light"), "make everything light"),
            false => reply.choice(t!("pieces.its_light_make_it_dark"), "make everything dark"),
        };
        reply
            .choice(
                t!("pieces.change_the_background"),
                "open background settings",
            )
            .choice(t!("pieces.which_key_opens_me"), "what key opens you")
            .choice(t!("pieces.hide_everything_at_once"), "hide everything")
            .for_anyone()
    }
}

// ============================================================================
// Internal Helpers: What the Answers Say
// ============================================================================

/// What the changes here are called in the list of what can be undone. The
/// code uses the places in this list, so new ones only go to the end.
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

/// Returns the name of a change for the list of what can be undone.
fn about(wish: &Change) -> &'static str {
    match wish {
        Change::Dock(_)
        | Change::DockAt(_)
        | Change::DockOpposite
        | Change::Centered(_)
        | Change::Long(_) => ALL_ABOUT[0],
        Change::TopBar(_) => ALL_ABOUT[1],
        Change::Clock(_) | Change::ClockAt(_) | Change::ClockHome | Change::NoClock => ALL_ABOUT[2],
        Change::Icons(_) => ALL_ABOUT[3],
        Change::HideAll | Change::ShowAll | Change::Ours => ALL_ABOUT[4],
    }
}

/// Returns a side as it stands in a sentence.
fn at(side: Side) -> &'static str {
    match side {
        Side::Left => "on the left",
        Side::Right => "on the right",
        Side::Bottom => "at the bottom",
        Side::Top => "at the top",
    }
}

/// Returns the short answer for a change, one word or two. The desktop itself
/// shows the rest.
fn in_a_word(wish: &Change) -> &'static str {
    match wish {
        Change::Dock(false)
        | Change::TopBar(false)
        | Change::Clock(false)
        | Change::NoClock
        | Change::Icons(false)
        | Change::HideAll => t!("few_words.hidden"),
        Change::Dock(true)
        | Change::TopBar(true)
        | Change::Clock(true)
        | Change::Icons(true)
        | Change::ShowAll => t!("few_words.back"),
        Change::DockAt(_) | Change::ClockAt(_) | Change::ClockHome => t!("few_words.moved"),
        _ => t!("few_words.done"),
    }
}

/// Returns the answer for a change that was made. `before` is how things were
/// until then.
fn says(wish: &Change, before: &Now) -> String {
    let side = before.dock.map_or(Side::Left, |(_, side)| side);
    match wish {
        Change::Dock(true) => t!("pieces.the_dock_is_back_2", side = at(side)),
        Change::Dock(false) => t!("pieces.the_dock_is_hidden").into(),
        Change::DockAt(side) => t!("pieces.the_dock_is_now", side = at(*side)),
        Change::DockOpposite => t!("pieces.the_task_bar_goes_along").into(),
        Change::Centered(true) => t!("pieces.the_icons_are_in_the_middle").into(),
        Change::Centered(false) if side == Side::Bottom => {
            t!("pieces.the_icons_start_at_the_left").into()
        }
        Change::Centered(false) => t!("pieces.the_icons_start_at_the_top").into(),
        Change::Long(true) => t!("pieces.the_dock_goes_all_the_way").into(),
        Change::Long(false) => t!("pieces.the_dock_is_only_as_long").into(),
        Change::TopBar(true) => t!("pieces.the_top_bar_is_back").into(),
        Change::TopBar(false) => t!("pieces.the_top_bar_is_hidden").into(),
        Change::Clock(true) => t!("pieces.the_clock_is_back").into(),
        Change::Clock(false) => t!("pieces.the_clock_is_gone").into(),
        Change::ClockHome => t!("pieces.the_clock_is_back_in_the").into(),
        Change::NoClock => t!("pieces.the_clock_is_gone").into(),
        Change::ClockAt(corner) => {
            t!(
                "pieces.the_clock_is_in_the_corner_2",
                replace = corner.replace('-', " ")
            )
        }
        Change::Icons(true) => t!("pieces.icons_are_on_the_desktop_again").into(),
        Change::Icons(false) => t!("pieces.the_icons_on_the_desktop_are_2").into(),
        Change::HideAll => t!("pieces.the_bars_the_dock_and_the").into(),
        Change::ShowAll => t!("pieces.the_top_bar_the_dock_and").into(),
        Change::Ours => t!("pieces.me_across_the_top_a_short").into(),
    }
}

/// Returns the answer for a change that wasn't needed, because it is so
/// already. `now` is how things are.
fn already(wish: &Change, now: &Now) -> String {
    match wish {
        Change::Dock(true) => {
            let side = now.dock.map_or(Side::Left, |(_, side)| side);
            t!("pieces.the_dock_is_there_already", side = at(side))
        }
        Change::DockAt(side) => t!("pieces.the_dock_is_already", side = at(*side)),
        Change::DockOpposite => t!("pieces.the_task_bar_goes_along_already").into(),
        Change::Centered(true) if !now.long => t!("pieces.the_dock_is_only_as_long_2").into(),
        Change::Centered(true) => t!("pieces.the_icons_are_in_the_middle_2").into(),
        Change::Dock(false) => t!("pieces.the_dock_is_hidden_already").into(),
        Change::Centered(false) => t!("pieces.the_icons_start_there_already").into(),
        Change::Long(true) => t!("pieces.the_dock_is_long_already").into(),
        Change::Long(false) => t!("pieces.the_dock_is_short_already").into(),
        Change::TopBar(true) => t!("pieces.the_top_bar_is_there_already").into(),
        Change::TopBar(false) => t!("pieces.the_top_bar_is_hidden_already").into(),
        Change::Clock(true) => t!("pieces.the_clock_is_there_already").into(),
        Change::Clock(false) | Change::NoClock => t!("pieces.no_clock_there_already").into(),
        Change::ClockHome => t!("pieces.the_clock_is_in_the_middle_already").into(),
        Change::ClockAt(corner) => t!(
            "pieces.the_clock_is_there_in_the_corner_already",
            corner = corner.replace('-', " ")
        ),
        Change::Icons(true) => t!("pieces.the_icons_are_there_already").into(),
        Change::Icons(false) => t!("pieces.the_icons_are_hidden_already").into(),
        Change::HideAll => t!("pieces.all_is_hidden_already").into(),
        Change::ShowAll => t!("pieces.all_is_there_already").into(),
        Change::Ours => t!("pieces.its_my_layout_already").into(),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The same piece is found under all of its names, and the changes and
    /// places are right.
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
            ("put the dock at the top", change(Change::DockAt(Side::Top))),
            (
                "put the task bar opposite the smart terminal",
                change(Change::DockOpposite),
            ),
            (
                "keep the dock across from you",
                change(Change::DockOpposite),
            ),
            ("dock opposite", change(Change::DockOpposite)),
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
            (
                "move time to bottom right",
                change(Change::ClockAt("bottom-right")),
            ),
            (
                "move the time to the bottom",
                Some(Wish::ClockTo(Some("bottom"), None)),
            ),
            (
                "put the clock back in the middle",
                change(Change::ClockHome),
            ),
            (
                "remove the time from the top bar",
                change(Change::Clock(false)),
            ),
            ("hide the clock", change(Change::Clock(false))),
            (
                "put the clock in the bottom left corner",
                change(Change::ClockAt("bottom-left")),
            ),
            ("bare screen", change(Change::HideAll)),
            ("Hide everything.", change(Change::HideAll)),
            ("normal desktop", change(Change::ShowAll)),
            ("Reset my desktop", change(Change::Ours)),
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

    /// Every ordinary way to have a piece gone or back is read, for every piece.
    #[test]
    fn every_piece_goes_and_comes_in_every_wording() {
        let change = |c| Some(Wish::Change(c));
        let pieces: [(&[&str], Change, Change); 4] = [
            (
                &["clock", "time and date", "corner clock"],
                Change::Clock(false),
                Change::Clock(true),
            ),
            (
                &["dock", "taskbar", "task bar", "app bar"],
                Change::Dock(false),
                Change::Dock(true),
            ),
            (
                &["top bar", "top panel", "bar at the top"],
                Change::TopBar(false),
                Change::TopBar(true),
            ),
            (
                &["desktop icons", "icons on the desktop"],
                Change::Icons(false),
                Change::Icons(true),
            ),
        ];
        let away = [
            "turn the X off",
            "turn off the X",
            "turn X off",
            "switch the X off",
            "switch off the X",
            "hide the X",
            "hide X",
            "remove the X",
            "remove X",
            "get rid of the X",
            "take the X away",
            "take away the X",
            "lose the X",
            "disable the X",
            "delete the X",
            "no X please",
            "no more X",
            "i don't want the X",
            "i don't want a X",
            "don't show the X",
            "stop showing the X",
            "make the X go away",
            "can you turn the X off",
            "can you hide the X please",
            "please turn the X off",
            "what about turning the X off",
            "i want the X gone",
            "i want to hide the X",
            "turn the X off again",
            "turn the X off for me",
        ];
        let here = [
            "turn the X on",
            "turn on the X",
            "turn X on",
            "switch the X on",
            "switch on the X",
            "show the X",
            "show X",
            "show me the X",
            "bring the X back",
            "bring back the X",
            "give me the X back",
            "give me back the X",
            "put the X back",
            "i want the X back",
            "i want the X",
            "get the X back",
            "add the X",
            "enable the X",
            "unhide the X",
            "restore the X",
            "turn the X back on",
            "can you turn the X on",
            "can i have the X back",
            "show the X again",
            "turn the X on again please",
        ];
        let mut wrong = Vec::new();
        for (names, gone, back) in &pieces {
            for name in *names {
                for (forms, wish) in [(&away[..], gone), (&here[..], back)] {
                    for form in forms {
                        let text = form.replace('X', name);
                        let found = understand(&text);
                        let home = *back == Change::Clock(true)
                            && wish == back
                            && found == change(Change::ClockHome);
                        if found != change(wish.clone()) && !home {
                            wrong.push(format!("{text} -> {found:?}"));
                        }
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} wrong:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    /// "The time" is the clock when it is shown or hidden, and a time to set or
    /// to have is left alone.
    #[test]
    fn the_time_can_be_the_clock() {
        for text in [
            "hide the time",
            "turn the time off",
            "turn off the time",
            "remove the time",
            "take the time off the screen",
            "remove the time from the desktop",
            "take the clock off the taskbar",
            "remove the clock from the top bar",
            "hide the clock in the corner",
        ] {
            assert_eq!(
                understand(text),
                Some(Wish::Change(Change::Clock(false))),
                "{text}"
            );
        }
        for text in [
            "show the time",
            "bring the time back",
            "bring back the time",
        ] {
            assert!(
                matches!(
                    understand(text),
                    Some(Wish::TimeOrClock | Wish::Change(Change::ClockHome | Change::Clock(true)))
                ),
                "{text} {:?}",
                understand(text)
            );
        }
        for text in [
            "no time",
            "i have no time",
            "what time is it",
            "set the time to 8",
            "take your time",
            "turn the lights off",
            "make time for lunch",
            "change the time zone",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// The wallpaper can be hidden and brought back in many wordings.
    #[test]
    fn the_wallpaper_goes_and_comes() {
        for text in [
            "turn the wallpaper off",
            "hide the background",
            "remove my wallpaper",
            "no wallpaper",
            "get rid of the desktop background",
            "i don't want a wallpaper",
        ] {
            assert_eq!(understand(text), Some(Wish::NoWallpaper), "{text}");
        }
        for text in [
            "turn the wallpaper on",
            "bring back the wallpaper",
            "bring my background back",
            "show the wallpaper again",
        ] {
            assert_eq!(understand(text), Some(Wish::OldWallpaper), "{text}");
        }
        for text in [
            "change the background",
            "remove the background from this picture of a cat",
            "background noise",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// A sentence that only mentions a piece is about something else.
    #[test]
    fn what_only_mentions_a_piece_is_left_alone() {
        for text in [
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
            "move the time of my meeting to the right day",
            "what time is it",
            "set a timer at the top of the hour",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}

// END OF FILE
