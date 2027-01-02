// ============================================================================
// File: talkos-core/src/core/assistant/place.rs
// Module: Place (the TalkOS window and desktops)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Hears where people want the TalkOS window to be, and puts it there:
// against a side, bigger or smaller, over the whole screen, on top, or on
// every desktop. Going to another desktop is heard here too.
//
//   - How it fits: the engine calls shares() and understand() on what was
//     typed. The Place that comes out is carried out by Assistant::place.
//   - Why an extension: on Wayland only the desktop may place a window, so
//     the TalkOS extension does it, and remembers it. Dragging and resizing
//     work without it.
//   - Only our own window: every rule gives up as soon as a word is left that
//     it does not know. "Move firefox to the left" is for other code.
//   - Limit: only English sentences are understood here.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::call;
use crate::core::desktop::pieces::{self, Side};
use crate::t;

// ============================================================================
// Public API
// ============================================================================

/// What the window should do. The words are what the extension knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// All windows at once, the way Ubuntu shows them.
    Overview,
    /// Ubuntu's own calendar, under the time.
    Calendar,
    /// Only asks what there is.
    Options,
    /// One word that the extension knows: a side, "free", "above", "whole",
    /// "slim" and so on.
    To(&'static str),
    /// "next", "previous", "new" or a number: another workspace.
    Workspace(&'static str),
    /// The workspace with this number, counted from 1.
    WorkspaceNumber(u32),
    /// So many percent of the screen, along a side if one was named.
    Size(Option<&'static str>, u32),
    /// Bigger, or smaller, by so many percent of the screen.
    By(bool, u32),
    /// Against the same edge as the dock, right beside it.
    AlongTheDock,
    /// On the other side of the screen.
    OppositeTheDock,
}

/// Finds out what the TalkOS window should do, or which desktop to go to.
///
/// `text` is what the user typed. None means that it is about something else.
/// Whole sentences are checked first, then each kind of wish, and at last a side
/// or a size after a known verb. The first check that knows the text decides.
pub(super) fn understand(text: &str) -> Option<Place> {
    let text = super::to_him::reword(text).unwrap_or(text);
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let words: Vec<&str> = low
        .split_whitespace()
        .filter(|w| !["please", "the", "to", "of", "at", "just", "it", "now"].contains(w))
        .collect();
    let said = words.join(" ");
    match said.as_str() {
        "show my windows"
        | "show my open windows"
        | "show open windows"
        | "show windows"
        | "show all windows"
        | "show all my windows"
        | "show me my windows"
        | "all windows"
        | "all my windows"
        | "show overview"
        | "overview"
        | "open overview"
        | "activities"
        | "show activities"
        | "open activities"
        | "show me all my windows" => return Some(Place::Overview),
        // Without the little words, see above.
        "show calendar under time"
        | "show calendar top"
        | "open calendar top"
        | "drop down calendar" => return Some(Place::Calendar),
        "window options" | "window" | "window settings" | "move window" | "move this window"
        | "move yourself" | "where can you be" => return Some(Place::Options),
        "stay on top"
        | "always on top"
        | "keep window on top"
        | "always stay on top"
        | "keep yourself on top"
        | "stay on top always"
        | "be on top"
        | "always on top on"
        | "stay in front"
        | "keep this window on top" => return Some(Place::To("above")),
        "don't stay on top"
        | "dont stay on top"
        | "not always on top"
        | "always on top off"
        | "stop staying on top"
        | "turn off always on top"
        | "turn always on top off"
        | "let other windows on top"
        | "don't stay in front"
        | "never on top" => return Some(Place::To("not-above")),
        _ => {}
    }
    if goes_down(low) {
        return Some(Place::To("down"));
    }
    if let Some(place) = on_every_desktop(low).or_else(|| all_of_the_screen(low)) {
        return Some(place);
    }
    if let Some(place) = shares(low) {
        return Some(place);
    }
    if let Some(place) = beside_the_dock(&words) {
        return Some(place);
    }
    if let Some(place) = another_workspace(&words) {
        return Some(place);
    }
    if let Some((number, true)) = goes_to_a_desktop(low) {
        return Some(Place::WorkspaceNumber(number));
    }
    if let Some(place) = as_big_as(&words) {
        return Some(place);
    }
    // Its own window, by any of its names. Another app has a name of its own.
    // `own` is true when every word can mean our window, also for no words at
    // all. `named` asks for at least one that really names it.
    let own = |rest: &[&str]| {
        rest.iter().all(|w| {
            [
                "yourself", "window", "this", "your", "talkos", "smart", "terminal", "here", "box",
                "paco", "screen", "my",
            ]
            .contains(w)
        })
    };
    let named = |rest: &[&str]| {
        rest.iter()
            .any(|w| ["yourself", "window", "talkos", "terminal", "box", "paco"].contains(w))
    };
    let side = |w: &str| match w {
        "top" | "up" | "above" => Some("top"),
        "bottom" | "down" => Some("bottom"),
        "left" => Some("left"),
        "right" => Some("right"),
        "middle" | "center" | "centre" => Some("middle"),
        _ => None,
    };
    // "Smart terminal on the top half", and "half terminal, half desktop",
    // which is the upper half as long as nobody says otherwise.
    let bare: Vec<&str> = words
        .iter()
        .map(|w| w.trim_matches(','))
        .filter(|w| !["on", "in", "side", "edge", "half", "and", "desktop", "with"].contains(w))
        .collect();
    let calls_itself = bare
        .iter()
        .any(|w| ["terminal", "talkos", "yourself", "paco"].contains(w));
    // The first word has to name the window. That keeps "open the terminal"
    // out, which is about another program.
    if calls_itself && own(&bare[..1]) {
        let halves = words.iter().filter(|w| **w == "half").count();
        let sides: Vec<&str> = bare.iter().copied().filter_map(side).collect();
        let others: Vec<&str> = bare.iter().copied().filter(|w| side(w).is_none()).collect();
        match sides.as_slice() {
            [one] if own(&others) => return Some(Place::To(one)),
            [] if halves == 2 && own(&others) => return Some(Place::To("top")),
            _ => {}
        }
    }
    // "Go to the left half", "take the right half of the screen": no app is
    // named, so it is the one they talk to.
    const BE_THERE: &[&str] = &[
        "go", "take", "be", "use", "sit", "live", "stay", "move", "on", "in", "over", "half",
        "side", "you", "can", "could", "only",
    ];
    if words.contains(&"half") {
        let others: Vec<&str> = words
            .iter()
            .copied()
            .filter(|w| side(w).is_none() && !BE_THERE.contains(w))
            .collect();
        let sides: Vec<&str> = words.iter().copied().filter_map(side).collect();
        if let ([one], true) = (sides.as_slice(), own(&others)) {
            return Some(Place::To(one));
        }
    }
    let (first, rest) = words.split_first()?;
    match *first {
        "snap" | "dock" | "move" | "go" | "put" | "stick" | "place" | "sit" => {
            // "Move it back", "put yourself loose": the window lets go of its
            // side. "Go back" is left out, because that can mean many other
            // things.
            if ["back", "free", "loose"].iter().any(|w| rest.contains(w))
                && own(&rest
                    .iter()
                    .copied()
                    .filter(|w| !["back", "free", "loose"].contains(w))
                    .collect::<Vec<_>>())
                && *first != "go"
            {
                return Some(Place::To("free"));
            }
            let at = rest.iter().position(|w| side(w).is_some())?;
            let others: Vec<&str> = rest
                .iter()
                .enumerate()
                .filter(|(i, w)| *i != at && !["side", "edge", "half", "on"].contains(w))
                .map(|(_, w)| *w)
                .collect();
            // "Go left" and "move down" on their own say too little.
            let enough = ["snap", "dock", "stick"].contains(first) || named(&others);
            (enough && own(&others)).then(|| Place::To(side(rest[at]).unwrap_or("free")))
        }
        "unsnap" | "undock" => own(rest).then_some(Place::To("free")),
        "make" => {
            let (last, rest) = rest.split_last()?;
            let how = match *last {
                "bigger" | "larger" | "taller" | "wider" => "bigger",
                "smaller" | "shorter" | "narrower" => "smaller",
                _ => return None,
            };
            let screen = rest.contains(&"screen");
            (own(rest) && !screen && (rest.is_empty() || named(rest))).then_some(Place::To(how))
        }
        "bigger" | "larger" if own(rest) && named(rest) => Some(Place::To("bigger")),
        "smaller" if own(rest) && named(rest) => Some(Place::To("smaller")),
        _ => None,
    }
}

// ============================================================================
// Internal Helpers: Getting Out of the Way
// ============================================================================

/// "Get out of the way", "hide for a bit, paco": he goes, and nothing else is
/// named that could.
///
/// `low` is the text in small letters. The result is true only when every other
/// word is small talk around it.
fn goes_down(low: &str) -> bool {
    const GO: &[&str] = &[
        "out of the way",
        "out of my way",
        "out of my face",
        "out of sight",
        "step aside",
        "move aside",
        "make way",
        "go away",
        "go down",
        "tuck away",
        "disappear",
        "vanish",
        "get lost",
        "shoo",
        "scram",
        "hide",
        "duck",
        "minimize",
        "minimise",
    ];
    const WITH_IT: &[&str] = &[
        "get", "go", "be", "move", "can", "could", "would", "will", "you", "your", "yourself",
        "talkos", "smart", "terminal", "for", "a", "an", "bit", "moment", "minute", "while",
        "second", "sec", "little", "hour", "i", "need", "to", "want", "work", "the", "of", "let",
        "me", "and", "just", "there",
    ];
    // The phrase has to stand as whole words: "hide" is not in "hideous".
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let there = |go: &&&str| {
        low.find(**go).is_some_and(|at| {
            !letter(low[..at].chars().next_back()) && !letter(low[at + go.len()..].chars().next())
        })
    };
    let Some(go) = GO.iter().find(there) else {
        return false;
    };
    low.replacen(go, " ", 1)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .all(|w| WITH_IT.contains(&w) || super::again::CHATTER.contains(&w))
}

// ============================================================================
// Public API: Sharing the Screen
// ============================================================================

/// How much of the screen is for this window, however that is said.
///
/// Returns a Place::By with the direction and the amount, or None when `text`
/// is not about that. The engine asks this earlier than understand(), so it
/// takes only sentences in which it knows every word.
pub(super) fn shares(text: &str) -> Option<Place> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    // "Paco, ..." calls him and doesn't speak of him.
    let low = low.trim_start_matches("paco,").trim();
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    more_or_less(low).or_else(|| resized(low))
}

// ============================================================================
// Internal Helpers: Sharing the Screen
// ============================================================================

/// "Could you shrink the chat box so I can see my work?": it is named, and a
/// word says which way. What it is for, behind "so" or "to", only helps when
/// the way isn't said.
///
/// `low` is the text in small letters. None when our window is not named, when
/// a word is not known, or when both ways are said.
fn resized(low: &str) -> Option<Place> {
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    const LESS: &[&str] = &[
        "smaller", "shrink", "reduce", "downsize", "compress", "narrower", "slimmer", "shorter",
        "less", "decrease", "minimal", "tinier", "condense", "lower",
    ];
    const MORE: &[&str] = &[
        "bigger", "larger", "enlarge", "expand", "grow", "widen", "wider", "increase", "taller",
        "more", "stretch",
    ];
    const NAMES: &[&str] = &[
        "terminal",
        "paco",
        "paco's",
        "chat",
        "assistant",
        "assistant's",
        "talkos",
        "yourself",
    ];
    const ITS: &[&str] = &[
        "window", "box", "pane", "panel", "size", "area", "thing", "app",
    ];
    const AROUND: &[&str] = &[
        "could",
        "can",
        "would",
        "will",
        "you",
        "please",
        "make",
        "the",
        "a",
        "an",
        "of",
        "smart",
        "this",
        "that",
        "my",
        "your",
        "his",
        "its",
        "it",
        "be",
        "it's",
        "resize",
        "bit",
        "little",
        "lot",
        "much",
        "significantly",
        "slightly",
        "somewhat",
        "take",
        "up",
        "down",
        "on",
        "screen",
        "space",
        "room",
        "kind",
        "i'd",
        "i",
        "want",
        "like",
        "to",
        "now",
        "just",
        "might",
        "if",
        "possible",
        "great",
        "greatly",
        "appreciate",
        "is",
        "me",
        "get",
        "even",
        "some",
        "back",
        "by",
        "half",
        "currently",
        "need",
        "too",
        "so",
        "keep",
        "try",
        "want",
        "hey",
        "okay",
        "considerably",
        "drastically",
        "ever",
        "adjust",
        "change",
        "occupy",
        "use",
        "using",
        "taking",
        "and",
        "going",
        "wish",
        "for",
        "again",
        "all",
    ];
    // The wish ends where its reason begins.
    let reason = words.iter().enumerate().skip(2).position(|(at, w)| {
        let next = words.get(at + 1).copied().unwrap_or_default();
        ["because", "since", "while", "when"].contains(w)
            || *w == "so" && ["i", "that", "my", "we", "there"].contains(&next)
            || *w == "to"
                && [
                    "see", "show", "free", "display", "give", "view", "let", "reveal", "leave",
                    "have", "fit", "allow", "clear",
                ]
                .contains(&next)
            || *w == "for" && !NAMES.contains(&next)
    });
    // position() counts from behind the two skipped words, so they are added
    // again here.
    let (wish, reason) = words.split_at(reason.map_or(words.len(), |at| at + 2));
    let has = |any: &[&str]| wish.iter().any(|w| any.contains(w));
    let known = |w: &&str| {
        [LESS, MORE, NAMES, ITS, AROUND]
            .iter()
            .any(|all| all.contains(w))
    };
    if wish.len() > 22 || !has(NAMES) || !wish.iter().all(known) {
        return None;
    }
    let bigger = match (has(LESS), has(MORE)) {
        (true, false) => false,
        (false, true) => true,
        // "Resize it to free up more space": the reason says which way.
        (false, false) if has(&["resize", "adjust", "change"]) => {
            let more = ["more", "free", "see", "show"];
            if !reason.iter().any(|w| more.contains(w)) {
                return None;
            }
            false
        }
        _ => return None,
    };
    // How far, in percent of the screen. A match on () is used like a chain of
    // if and else: the first line that is true wins.
    let points = match () {
        _ if has(&["little", "bit", "slightly", "somewhat"]) => 10,
        _ if has(&[
            "lot",
            "much",
            "significantly",
            "half",
            "considerably",
            "drastically",
        ]) =>
        {
            35
        }
        _ => 20,
    };
    Some(Place::By(bigger, points))
}

/// "A little more desktop", "you take up too much of the screen", "less of
/// you, more of my windows": how the screen is shared between us and the rest.
///
/// `low` is the text in small letters. None when the sentence has a word that
/// is not known here, or does not say who is to get more.
fn more_or_less(low: &str) -> Option<Place> {
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    const REST: &[&str] = &[
        "desktop",
        "screen",
        "background",
        "wallpaper",
        "windows",
        "apps",
        "programs",
    ];
    const ITSELF: &[&str] = &[
        "you", "yourself", "terminal", "paco", "talkos", "window", "you're", "your", "chat",
    ];
    const AROUND: &[&str] = &[
        "give", "me", "i", "want", "need", "a", "an", "the", "my", "of", "to", "see", "show",
        "let", "can", "could", "would", "like", "please", "some", "bit", "little", "lot", "much",
        "more", "less", "too", "take", "taking", "takes", "up", "space", "room", "for", "on",
        "smart", "is", "are", "have", "get", "big", "small", "and", "other", "just", "way",
        "slightly", "touch", "tad", "even", "still", "make", "behind", "i'd", "be", "this",
        "covers", "cover", "covering", "it", "there", "so", "that", "around", "leave", "bigger",
        "smaller", "here", "now", "area", "real", "estate", "far",
    ];
    let known = |w: &&str| REST.contains(w) || ITSELF.contains(w) || AROUND.contains(w);
    if words.len() > 16 || !words.iter().all(known) {
        return None;
    }
    let at = |any: &[&str]| words.iter().position(|w| any.contains(w));
    // Some(true) is this window, Some(false) is everything else.
    let whose = |w: &str| match w {
        w if REST.contains(&w) => Some(false),
        w if ITSELF.contains(&w) => Some(true),
        _ => None,
    };
    // Who is to get more of the screen: this window, or everything else.
    let ours = if let Some(too) = at(&["too"]) {
        let small = ["small", "little"].contains(words.get(too + 1)?);
        let much = ["much", "big", "far"].contains(words.get(too + 1)?);
        if !(small || much) {
            return None;
        }
        // The word nearest before "too" is looked at first, then what follows.
        // "You take up too much", else what there is too much of.
        let who = words[..too]
            .iter()
            .rev()
            .chain(&words[too..])
            .find_map(|w| whose(w))?;
        // Too small and ours means that we get more. Too big and theirs means
        // the same. In both cases the two values are equal.
        who == small
    } else {
        let (at, more) = match (at(&["more"]), at(&["less"])) {
            (Some(at), _) => (at, true),
            (None, Some(at)) => (at, false),
            _ => return None,
        };
        let after = &words[at + 1..];
        // "More room for my windows" is for whom it says.
        let from = after.iter().position(|w| *w == "for").unwrap_or(0);
        // "Give the terminal more space" says it before.
        let before = || {
            let gets = ["terminal", "window", "chat"];
            words[..at].iter().any(|w| gets.contains(w)).then_some(true)
        };
        after[from..]
            .iter()
            .find_map(|w| whose(w))
            .or_else(before)?
            == more
    };
    let points = match () {
        _ if ["little", "bit", "slightly", "touch", "tad"]
            .iter()
            .any(|w| words.contains(w) && !low.contains("too little")) =>
        {
            10
        }
        _ if words.contains(&"lot") || low.contains("much more") || low.contains("way") => 35,
        _ => 20,
    };
    Some(Place::By(ours, points))
}

// ============================================================================
// Internal Helpers: One of Several Desktops
// ============================================================================

/// "The next desktop", "desk 2": one of several, and not the folder.
///
/// `words` is the sentence in small letters without the little words. "Desktop"
/// alone gives false, because that is the folder.
fn which_desktop(words: &[&str]) -> bool {
    let before = [
        "next", "previous", "last", "other", "another", "new", "empty", "first", "second", "third",
        "fourth",
    ];
    let a_number = |w: &&str| {
        ["one", "two", "three", "four"].contains(w)
            || w.parse::<u32>().is_ok_and(|n| (1..=36).contains(&n))
    };
    words.iter().enumerate().any(|(at, w)| {
        ["desktop", "desk"].contains(w)
            && (at > 0 && before.contains(&words[at - 1])
                || words.get(at + 1).is_some_and(a_number))
    })
}

// ============================================================================
// Public API: Numbered Desktops
// ============================================================================

/// A desktop with a number, in a sentence about where someone wants to be:
/// "please guide me to desktop two". `true` when it is them who go there, in
/// so many words. Anything else on the way there is another wish.
///
/// `low` is the text in small letters. The number is 1 to 6. None when no
/// desktop has a number there, or when a word points to something else.
pub(super) fn goes_to_a_desktop(low: &str) -> Option<(u32, bool)> {
    going(low).map(|(number, sure, _)| (number, sure))
}

/// All the words of it, when each one says to go to a desktop and none is
/// about something else.
///
/// Returns `text` in small letters, or None. Other code uses it to leave such a
/// sentence alone.
pub(super) fn only_goes_there(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    going(&low).filter(|(_, _, only)| *only).map(|_| low)
}

// ============================================================================
// Internal Helpers: Numbered Desktops
// ============================================================================

/// Which desktop, whether that's sure, and whether every word says so.
///
/// `low` is the text in small letters. The three values are the number, "it is
/// surely the user who goes there", and "no other word is left over". None when
/// it is not about a numbered desktop.
fn going(low: &str) -> Option<(u32, bool, bool)> {
    const NUMBERS: &[&str] = &["one", "two", "three", "four", "five", "six"];
    // They are about something that is there, or about what isn't wanted.
    const ELSE: &[&str] = &[
        "what",
        "what's",
        "which",
        "how",
        "why",
        "who",
        "when",
        "where",
        "did",
        "was",
        "were",
        "is",
        "are",
        "don't",
        "dont",
        "never",
        "close",
        "remove",
        "delete",
        "rename",
        "name",
        "add",
        "hide",
        "clear",
        "clean",
        "copy",
        "list",
        "tell",
        "remind",
        "it",
        "this",
        "that",
        "them",
        "these",
        "those",
        "window",
        "windows",
        "app",
        "apps",
        "file",
        "files",
        "folder",
        "everything",
        "or",
        "from",
        "color",
        "background",
        "wallpaper",
    ];
    const GOING: &[&str] = &[
        "go", "going", "switch", "jump", "move", "hop", "get", "be", "head", "change", "over",
        "flip", "return", "transfer", "send", "take", "bring", "put", "work",
    ];
    // "Desktop 2 is where I'm headed" says where to go.
    let low = match low.split_once(" is where i") {
        Some((place, _)) => &["go to ", place].concat(),
        None => low,
    };
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let number = |word: &str| -> Option<u32> {
        let spelled = NUMBERS
            .iter()
            .position(|n| *n == word)
            .map(|at| at as u32 + 1);
        spelled.or_else(|| word.parse().ok().filter(|n| (1..=6).contains(n)))
    };
    // What isn't wanted stands behind "instead of".
    let end = words
        .iter()
        .position(|w| *w == "instead")
        .unwrap_or(words.len());
    let words = &words[..end];
    let is_one = |w: &str| ["desktop", "desk", "workspace"].contains(&w);
    let named = words.iter().enumerate().find_map(|(at, w)| {
        // "Desktop number 2": the word between is stepped over.
        let next = words.get(at + 1).filter(|w| !["number", "no"].contains(w));
        let next = next.or_else(|| words.get(at + 2))?;
        is_one(w).then(|| number(next)).flatten().map(|n| (at, n))
    });
    // "The second desktop", "my 3rd desk".
    let named = named.or_else(|| {
        const PLACES: &[&[&str]] = &[
            &["first", "1st"],
            &["second", "2nd"],
            &["third", "3rd"],
            &["fourth", "4th"],
        ];
        let two = words
            .windows(2)
            .position(|two| is_one(two[1]) && PLACES.iter().any(|all| all.contains(&two[0])))?;
        let n = PLACES.iter().position(|all| all.contains(&words[two]))?;
        Some((two, n as u32 + 1))
    });
    if words.len() > 20 || words.iter().any(|w| ELSE.contains(w)) {
        return None;
    }
    let Some((at, wanted)) = named else {
        // "Switch to 1", "send me to 3": nothing else goes by a number alone.
        let plain: Vec<&str> = words
            .iter()
            .filter(|w| !["please", "me", "us", "now", "back", "over", "can", "you"].contains(w))
            .copied()
            .collect();
        return match plain.as_slice() {
            [verb, "to", last] if GOING.contains(verb) && *verb != "change" => {
                number(last).map(|n| (n, true, true))
            }
            _ => None,
        };
    };
    let before = &words[..at];
    // "Take me to ...": the user is carried along. "Show me" and "tell me" do
    // not carry anybody, so some words before "me" do not count.
    let carried = before.windows(2).any(|pair| {
        ["me", "us"].contains(&pair[1])
            && ![
                "for", "with", "to", "show", "give", "help", "let", "of", "ask", "call",
            ]
            .contains(&pair[0])
    });
    let small = [
        "i", "i'd", "i'm", "we", "need", "want", "would", "like", "to", "wanna", "please", "the",
        "on", "at", "my", "hey", "there", "just", "now", "ready", "for", "can", "could", "you",
        "should", "let's", "lets", "gotta", "have", "got", "rather", "ok", "okay", "paco", "hi",
        "back", "again",
    ];
    let theirs = before
        .iter()
        .any(|w| ["i", "i'd", "we", "let's", "lets"].contains(w));
    let only_them = theirs
        && before
            .iter()
            .all(|w| small.contains(w) || GOING.contains(w));
    // "Change to desktop 2", "show desktop 2", "desktop 2 please": nothing is
    // named that could go there instead, so it is them.
    const SEEING: &[&str] = &[
        "show", "open", "see", "view", "display", "visit", "use", "swap", "skip", "slide",
        "navigate", "scroll", "proceed", "enter", "load", "pull", "guide", "travel", "shift",
        "turn", "step", "leap", "pop", "land", "continue", "start", "come", "look", "activate",
        "select", "pick", "choose",
    ];
    const NEEDS_A_THING: &[&str] = &["move", "send", "put", "bring", "take", "transfer"];
    let along = |w: &&&str| {
        small.contains(*w)
            || [
                "me", "us", "over", "up", "onto", "into", "in", "number", "please", "thanks",
                "straight", "right", "directly", "using", "fixin", "fixing", "going", "gonna",
                "will", "so", "then", "well", "yo", "see",
            ]
            .contains(*w)
    };
    // What is left in front after all the small words. Nothing, or one verb of
    // going or seeing, is a clear wish.
    let left: Vec<&&str> = before.iter().filter(|w| !along(w)).collect();
    let after = words[at + 1..]
        .iter()
        .filter(|w| number(w).is_none())
        .all(|w| along(&w) || is_one(w));
    let nothing_else = after
        && match left.as_slice() {
            [] => true,
            [verb] => {
                !NEEDS_A_THING.contains(verb) && (GOING.contains(verb) || SEEING.contains(verb))
            }
            _ => false,
        };
    // "And" may bring something else with it, so that is asked.
    let sure = (carried || only_them || nothing_else) && !words.contains(&"and");
    Some((wanted, sure, sure && nothing_else))
}

/// "Next workspace", "go to workspace 2", "a new virtual desktop".
///
/// `words` is the sentence in small letters without the little words. None when
/// it is about something else, or about how many workspaces there are.
fn another_workspace(words: &[&str]) -> Option<Place> {
    let about = words
        .iter()
        .any(|w| ["workspace", "workspaces"].contains(w))
        || words.contains(&"virtual") && words.iter().any(|w| w.starts_with("desktop"))
        || which_desktop(words);
    // "Give me 6 workspaces" is about how many there are.
    let how_many = words.iter().any(|w| ["workspaces", "desktops"].contains(w));
    if !about || words.len() > 7 {
        return None;
    }
    // Whatever the verb is, a desktop with a number is a workspace: "return to
    // desktop 1". These do something with one, or with what is on it.
    const DOES: &[&str] = &[
        "close", "remove", "delete", "rename", "name", "call", "add", "put", "hide", "clear",
        "clean", "what", "what's", "which", "how", "why", "is", "are", "copy", "send", "list",
        "who", "when", "where", "did", "don't", "not",
    ];
    let numbered = which_desktop(words)
        || words
            .windows(2)
            .any(|w| w[0] == "workspace" && w[1].parse::<u32>().is_ok());
    let mut place = None;
    for (at, word) in words.iter().enumerate() {
        // With a number behind it, the first word may be any verb that is not
        // in DOES. It is stepped over, unless it is itself the answer, like
        // "next".
        if at == 0 && numbered && word.parse::<u32>().is_err() && !DOES.contains(word) {
            let own = [
                "next", "previous", "last", "other", "new", "another", "empty", "first", "second",
                "third", "fourth", "one", "two", "three", "four",
            ];
            if !own.contains(word) {
                continue;
            }
        }
        place = Some(match *word {
            "next" | "right" | "forward" => Place::Workspace("next"),
            "previous" | "last" | "left" | "back" => Place::Workspace("previous"),
            "new" | "another" | "empty" | "fresh" => Place::Workspace("new"),
            "first" | "one" => Place::WorkspaceNumber(1),
            "second" | "two" => Place::WorkspaceNumber(2),
            "third" | "three" => Place::WorkspaceNumber(3),
            "fourth" | "four" => Place::WorkspaceNumber(4),
            "other" => Place::Workspace("other"),
            "workspace" | "workspaces" | "virtual" | "desktop" | "desktops" | "desk" | "go"
            | "switch" | "jump" | "flip" | "bring" | "us" | "over" | "return" | "get" | "head"
            | "again" | "can" | "you" | "let's" | "lets" | "change" | "move" | "me" | "open"
            | "show" | "take" | "a" | "an" | "my" | "number" | "on" | "make" | "give" | "start"
            | "i" | "want" => continue,
            // Any other word has to be a number from 1 to 36. If not, the `?`
            // ends the function with None: a word that is not known means
            // another wish.
            number => Place::WorkspaceNumber(number.parse().ok().filter(|n| (1..=36).contains(n))?),
        });
    }
    place.filter(|place| !(how_many && matches!(place, Place::WorkspaceNumber(_))))
}

// ============================================================================
// Internal Helpers: Sizes
// ============================================================================

/// "Smart terminal 40% of the screen", "take up the top third", "be a slim
/// line", "your usual size".
///
/// `words` is the sentence in small letters without the little words. None when
/// the window is not meant or no size is said. "Make the text 40% bigger" fails
/// on "text".
fn as_big_as(words: &[&str]) -> Option<Place> {
    let words: Vec<&str> = words.iter().map(|w| w.trim_matches(',')).collect();
    let itself = words.iter().any(|w| {
        [
            "terminal", "talkos", "yourself", "paco", "you", "your", "window", "box",
        ]
        .contains(w)
    }) || words.starts_with(&["take", "up"])
        || words.starts_with(&["be"]);
    let known = |w: &&str| {
        [
            "terminal", "smart", "talkos", "yourself", "paco", "you", "your", "window", "this",
            "box", "make", "be", "take", "up", "set", "keep", "want", "i", "a", "an", "as", "use",
            "with", "and", "on", "in", "my", "screen", "desktop", "height", "size", "tall", "high",
            "wide", "big", "about", "only", "back", "can", "should", "go", "get", "shrink", "down",
            "resize",
        ]
        .contains(w)
    };
    if !itself {
        return None;
    }
    // peekable() lets next_if() look at the following word and take it only
    // when it fits: "two" needs "thirds", and "40" needs "percent".
    let (mut side, mut size) = (None, None);
    let mut rest = words.iter().peekable();
    let mut halves = 0;
    while let Some(word) = rest.next() {
        let number = word.trim_end_matches('%').parse::<u32>().ok();
        match (*word, number) {
            ("top" | "bottom" | "left" | "right", _) => {
                side = ["top", "bottom", "left", "right"]
                    .into_iter()
                    .find(|s| s == word);
            }
            ("slim" | "thin" | "slimmest" | "thinnest", _) => size = Some(Place::To("slim")),
            ("line" | "bar" | "strip" | "just", _) => {}
            ("usual" | "normal" | "default", _) => size = Some(Place::To("usual")),
            ("half", _) => {
                halves += 1;
                size = Some(Place::Size(None, 50));
            }
            ("third", _) => size = Some(Place::Size(None, 33)),
            ("quarter", _) => size = Some(Place::Size(None, 25)),
            ("two" | "2", _) if rest.next_if(|w| **w == "thirds").is_some() => {
                size = Some(Place::Size(None, 67));
            }
            ("three" | "3", _) if rest.next_if(|w| **w == "quarters").is_some() => {
                size = Some(Place::Size(None, 75));
            }
            (_, Some(number)) if number <= 100 => {
                if !word.ends_with('%') && rest.next_if(|w| **w == "percent").is_none() {
                    return None;
                }
                size = Some(Place::Size(None, number));
            }
            _ if known(word) => {}
            _ => return None,
        }
    }
    // "Half terminal, half desktop" says half twice. Then the upper half is
    // meant when no side is named.
    Some(match size? {
        Place::Size(_, _) if halves == 1 && side.is_none() => Place::Size(None, 50),
        Place::Size(_, percent) if halves == 2 => Place::Size(side.or(Some("top")), percent),
        Place::Size(_, percent) => Place::Size(side, percent),
        to => to,
    })
}

// ============================================================================
// Public API: Our Own Name
// ============================================================================

/// Its own window by name. "The terminal" may be another one, and which it is
/// depends on what is open.
///
/// `said` is how a window was called. The result is true only when one word is
/// really our name and no word is strange to it.
pub(super) fn is_itself(said: &str) -> bool {
    const NAMES: &[&str] = &["talkos", "smart", "paco", "yourself", "you", "taco"];
    const WITH_THEM: &[&str] = &[
        "the",
        "this",
        "your",
        "own",
        "my",
        "window",
        "app",
        "terminal",
        "box",
        "chat",
        "bar",
        "assistant",
        "itself",
        "guy",
    ];
    let low = said.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let names = |w: &&str| NAMES.contains(w);
    // Said to him, "your window" is his.
    let his = words
        .windows(2)
        .any(|two| two[0] == "your" && ["window", "box", "app"].contains(&two[1]));
    (his || words.iter().any(&names)) && words.iter().all(|w| names(w) || WITH_THEM.contains(w))
}

// ============================================================================
// Internal Helpers: Full Screen, Dock and Every Desktop
// ============================================================================

/// "Fill the whole screen, Paco", "smart terminal full screen", and the way
/// back. Only with a name: "full screen" can be about any window.
///
/// `low` is the text in small letters. Returns "whole" (maximized), "full"
/// (full screen) or "as-it-was", or None when another window can be meant.
fn all_of_the_screen(low: &str) -> Option<Place> {
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    // With a blank at both ends, a phrase can be searched as whole words: "end"
    // is not found in "send".
    let joined = [" ", &words.join(" "), " "].concat();
    let says = |any: &[&'static str]| -> Option<&'static str> {
        any.iter()
            .find(|part| joined.contains(&[" ", part, " "].concat()))
            .copied()
    };
    let full = says(&["full screen", "fullscreen", "full-screen"]);
    let whole = says(&[
        "maximize",
        "maximise",
        "maximized",
        "maximised",
        "the whole screen",
        "the entire screen",
        "all of the screen",
        "whole screen",
        "entire screen",
        "as big as you can",
        "as big as it goes",
        "as big as it gets",
        "as big as possible",
    ]);
    let back = says(&[
        "exit",
        "leave",
        "stop",
        "end",
        "quit",
        "out of",
        "not",
        "no more",
        "undo",
        "unmaximize",
        "unmaximise",
        "restore",
        "don't",
        "off",
    ]);
    let again = says(&["unmaximize", "unmaximise", "restore"]);
    if full.is_none() && whole.is_none() && again.is_none() {
        return None;
    }
    // What is left names the window, and has to be this one.
    let mut rest = joined.clone();
    for part in [full, whole, back, again].into_iter().flatten() {
        rest = rest.replacen(&[" ", part, " "].concat(), "  ", 1);
    }
    const AROUND: &[&str] = &[
        "make", "be", "go", "get", "take", "up", "fill", "cover", "use", "want", "i", "to", "in",
        "on", "of", "it", "please", "now", "and", "just", "can", "could", "would", "put", "set",
        "turn", "into", "mode", "a", "size", "anymore", "more", "back", "being", "screen", "all",
        "right", "hey", "like", "so", "open",
    ];
    let rest: Vec<&str> = rest
        .split_whitespace()
        .filter(|w| !AROUND.contains(w))
        .collect();
    // "Can you maximize firefox" is asked of him, and not about him.
    let itself = is_itself(&rest.join(" "));
    let only_asked = joined.starts_with(" can you ") || joined.starts_with(" could you ");
    let named = rest.iter().any(|w| *w != "you") || !only_asked;
    (itself && named).then_some(Place::To(match (back.or(again), full) {
        (Some(_), _) => "as-it-was",
        (None, Some(_)) => "full",
        (None, None) => "whole",
    }))
}

/// "Put it along the bar", "smart terminal opposite the bar".
///
/// `words` is the sentence in small letters. None when it does not speak of the
/// dock, or has a word that is not known here.
fn beside_the_dock(words: &[&str]) -> Option<Place> {
    if !words.iter().any(|w| ["bar", "dock", "taskbar"].contains(w))
        || words.iter().any(|w| ["top", "bottom", "left"].contains(w))
    {
        return None;
    }
    let mut place = None;
    for word in words {
        match *word {
            // This one wins over the words below, so "next to the other side"
            // is still the other side.
            "opposite" | "across" | "away" | "other" => place = Some(Place::OppositeTheDock),
            "along" | "alongside" | "beside" | "next" | "against" | "near" => {
                place = place.or(Some(Place::AlongTheDock));
            }
            "put" | "snap" | "move" | "place" | "stick" | "dock" | "sit" | "go" | "bar"
            | "taskbar" | "task" | "ubuntu" | "smart" | "terminal" | "talkos" | "yourself"
            | "window" | "this" | "your" | "paco" | "from" | "side" | "right" | "on" | "screen"
            | "half" | "with" | "and" | "i" | "want" => {}
            _ => return None,
        }
    }
    place
}

/// "Be on every desktop", "follow me to each workspace" and "stay on one
/// desktop only": whether this window comes along.
///
/// `low` is the text in small letters. Returns "everywhere", "not-everywhere",
/// or None when the sentence is about something else.
fn on_every_desktop(low: &str) -> Option<Place> {
    let low = low.replace("smart terminal", "yourself");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let desktops = has(&["desktops", "desktop", "workspaces", "workspace"]);
    let every = has(&[
        "every",
        "all",
        "each",
        "any",
        "whatever",
        "whichever",
        "everywhere",
    ]);
    let one = has(&["one", "single"]);
    let off = has(&["don't", "dont", "not", "stop", "only", "never", "no"]);
    // Only words that say this, so none of them is about something else.
    const SAYS: &[&str] = &[
        "be",
        "stay",
        "show",
        "up",
        "appear",
        "sit",
        "keep",
        "put",
        "follow",
        "come",
        "along",
        "with",
        "me",
        "yourself",
        "you",
        "to",
        "on",
        "in",
        "the",
        "a",
        "always",
        "please",
        "paco",
        "i",
        "i'm",
        "im",
        "want",
        "go",
        "when",
        "switch",
        "change",
        "move",
        "talkos",
        "window",
        "your",
        "this",
        "terminal",
        "of",
        "them",
        "my",
        "should",
        "can",
        "could",
        "have",
        "stick",
        "and",
        "just",
        "being",
        "staying",
        "showing",
        "following",
        "coming",
        "that",
        "it",
    ];
    const ALSO: &[&str] = &[
        "desktops",
        "desktop",
        "workspaces",
        "workspace",
        "every",
        "all",
        "each",
        "any",
        "whatever",
        "whichever",
        "everywhere",
        "one",
        "single",
        "don't",
        "dont",
        "not",
        "stop",
        "only",
        "never",
        "no",
    ];
    // "Show me all desktops" wants to see them.
    let mine = has(&[
        "be", "stay", "staying", "being", "yourself", "you", "your", "follow",
    ]) || has(&[
        "following",
        "coming",
        "come",
        "talkos",
        "terminal",
        "appear",
    ]);
    let known = words.iter().all(|w| SAYS.contains(w) || ALSO.contains(w));
    if !desktops || !mine || !known || !(every || one && off) {
        return None;
    }
    Some(Place::To(match every && !off {
        true => "everywhere",
        false => "not-everywhere",
    }))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Goes to another workspace and says which one it is now.
    ///
    /// `place` has to be one of the two Workspace kinds. When there is no such
    /// workspace, or the extension does not answer, the reply says so. The
    /// desktop we came from is written to `came_from`.
    fn switch_workspace(&mut self, place: Place) -> Reply {
        let which = match place {
            Place::WorkspaceNumber(number) => number.to_string(),
            Place::Workspace(which) => which.to_string(),
            _ => return Reply::sorry(t!("place.i_dont_know_that_workspace")),
        };
        // gdbus answers "(uint32 2,)". The number is the last run of digits, so it
        // is searched from the right. From the left, the 32 would be found.
        let number = |out: &str| {
            let mut numbers = out.rsplit(|c: char| !c.is_ascii_digit());
            numbers.find(|n| !n.is_empty()).map(str::to_string)
        };
        // "here" only asks for the number, nothing moves.
        let here = number(&self.run_quietly(&call("Workspace", " here")).stdout);
        let outcome = self.run_quietly(&call("Workspace", &format!(" {which}")));
        let now = number(&outcome.stdout);
        let now = now.as_deref();
        if now.is_some_and(|now| now != "0") && here.as_deref() != now {
            let from = here.and_then(|n| n.parse().ok()).filter(|n| *n > 0);
            self.came_from = from.map(|from| (from, self.asked_so_far));
        }
        // An underscore with an `if` takes any value, so a failed call is
        // caught before the number is looked at. The extension gives 0 when
        // there is no such workspace.
        match now {
            _ if !outcome.success() => Reply::sorry(t!("place.thats_up_to_the_desktop_and")),
            None | Some("0") => Reply::sorry(match which.as_str() {
                "previous" => t!("place.this_is_the_first_workspace").to_string(),
                "next" => t!("place.this_is_the_last_workspace_theres").to_string(),
                number => t!("place.no_such_desktop_yet", number = number),
            }),
            Some(now) => Reply::say(t!("place.desktop", now = now)),
        }
    }

    /// Carries out what understand() or shares() found, and tells about it.
    ///
    /// Returns the reply for the chat. A change of the window is written down
    /// together with the commands that put it back, so "undo that" works. When
    /// the extension does not do it, the reply says that it did not work.
    pub(super) fn place(&mut self, place: Place) -> Reply {
        if place == Place::To("down") {
            return self.with_my_window(super::windows::Move::Minimize);
        }
        // `percents` lives out here because `how` borrows its text. Inside the
        // match it would be gone too early.
        let percents;
        let mut first = None;
        let how: &str = match place {
            Place::Options => {
                return Reply::say(t!("place.drag_me_by_the_top_line"))
                    .choice(t!("place.top"), "snap to the top")
                    .choice(t!("place.bottom"), "snap to the bottom")
                    .choice(t!("place.left"), "snap to the left")
                    .choice(t!("place.right"), "snap to the right")
                    .choice(t!("place.loose_where_i_put_you"), "unsnap")
                    .choice(t!("place.bigger"), "make this window bigger")
                    .choice(t!("place.smaller"), "make this window smaller")
                    .choice(t!("place.a_slim_line"), "make this window a slim line")
                    .choice(
                        t!("place.the_usual_size"),
                        "make this window the usual size",
                    )
                    .choice(t!("place.always_on_top"), "stay on top")
                    .choice(t!("place.not_always_on_top"), "don't stay on top")
            }
            Place::Calendar => {
                return match self.run_quietly(&call("Place", " calendar")).success() {
                    true => Reply::say(t!("place.the_calendar")).stepping_aside(),
                    // Without a bar there is still the program.
                    false => Reply::say(t!("place.no_bar_for_it"))
                        .choice(t!("place.open_the_program"), "open calendar"),
                };
            }
            Place::Overview => {
                return match self.run_quietly(&call("Place", " overview")).success() {
                    true => Reply::say(t!("place.all_your_windows")).stepping_aside(),
                    false => self.show_windows(),
                }
            }
            Place::Workspace(_) | Place::WorkspaceNumber(_) => return self.switch_workspace(place),
            Place::Size(side, percent) => {
                percents = percent.to_string();
                first = side;
                &percents
            }
            Place::By(bigger, points) => {
                // The setting holds a share from 0 to 1 for each direction. The
                // new size is worked out here, from what it is now. A loose
                // window has no side, so the extension gets the word "bigger"
                // or "smaller" instead.
                let along = self.look_up("gsettings get org.talkos.desktop window-place");
                let key = match along.stdout.trim().trim_matches('\'') {
                    "top" | "bottom" => Some("height-share"),
                    "left" | "right" => Some("width-share"),
                    _ => None,
                };
                let now = key.and_then(|key| {
                    let share = self.look_up(&format!("gsettings get org.talkos.desktop {key}"));
                    share.stdout.trim().parse::<f64>().ok()
                });
                let now = now.map(|share| (share * 100.0).round() as u32);
                match now {
                    // A line is as slim as it gets.
                    Some(0) if !bigger => {
                        return Reply::say(t!("place.as_slim_as_it_gets"))
                            .choice(t!("place.not_always_on_top"), "don't stay on top")
                    }
                    Some(now) => {
                        percents = match bigger {
                            true => (now + points).min(100),
                            false => now.saturating_sub(points),
                        }
                        .to_string();
                        &percents
                    }
                    None if bigger => "bigger",
                    None => "smaller",
                }
            }
            Place::To(how) => how,
            Place::AlongTheDock | Place::OppositeTheDock => {
                let along = place == Place::AlongTheDock;
                match (pieces::now(&|c| self.look_up(c)).dock, along) {
                    (Some((true, Side::Bottom)), true) => "bottom",
                    (Some((true, Side::Left)), true) | (Some((true, Side::Right)), false) => "left",
                    (Some((true, Side::Right)), true) | (Some((true, Side::Left)), false) => {
                        "right"
                    }
                    (Some((true, _)), _) => "top",
                    _ => {
                        return Reply::say(t!("place.the_dock_is_out_of_sight"))
                            .choice(t!("place.top"), "snap to the top")
                            .choice(t!("place.bottom"), "snap to the bottom")
                            .choice(t!("place.left"), "snap to the left")
                            .choice(t!("place.right"), "snap to the right")
                    }
                }
            }
        };
        // A place or a size is something for a window. Whoever asks for one
        // while he has a desktop of his own gets both at once.
        let all_of_it =
            ["whole", "full", "as-it-was", "not-above", "not-everywhere"].contains(&how);
        let own = !all_of_it && self.has_its_own_desktop() == Some(true);
        if own && (how == "bigger" || matches!(place, Place::By(true, _))) {
            return Reply::say(t!("own_desktop.no_bigger"))
                .choice(t!("own_desktop.a_window_again"), super::own_desktop::WINDOW);
        }
        // All of this is read before anything changes. It is what undo needs.
        let was = self.look_up("gsettings get org.talkos.desktop window-place");
        let above = self.look_up("gsettings get org.talkos.desktop window-above");
        let everywhere = self.look_up("gsettings get org.talkos.desktop window-everywhere");
        let rect = self.look_up("gsettings get org.talkos.desktop window-rect");
        let shares = ["height-share", "width-share"].map(|key| {
            let now = self.look_up(&format!("gsettings get org.talkos.desktop {key}"));
            (key, now.stdout.trim().to_string())
        });
        // First the side and then the size, because a size counts along a side.
        if let Some(side) = first {
            self.run_quietly(&call("Place", &format!(" {side}")));
        }
        let outcome = self.run_quietly(&call("Place", &format!(" {how}")));
        let sized = matches!(place, Place::Size(..) | Place::To("slim" | "usual"));
        let over_all = ["whole", "full", "as-it-was"].contains(&how);
        // These words came later. For them, "false" is taken to mean that the
        // desktop still runs an older extension.
        let newer = sized || over_all || how.ends_with("everywhere");
        if outcome.success() && newer && outcome.stdout.contains("false") {
            return Reply::sorry(t!("place.the_desktop_still_runs_an_older"));
        }
        if !outcome.success() {
            return Reply::sorry(t!("place.thats_up_to_the_desktop_and_2"));
        }
        let was = was.stdout.trim().trim_matches('\'').to_string();
        // The command that takes this change back.
        let back = match how {
            // The place that the window had waits with the rest of that way.
            _ if own => Self::way_command(true),
            "whole" | "full" => call("Place", " as-it-was"),
            "above" | "not-above" => match above.stdout.trim() {
                "true" => call("Place", " above"),
                _ => call("Place", " not-above"),
            },
            "everywhere" | "not-everywhere" => match everywhere.stdout.trim() {
                "true" => call("Place", " everywhere"),
                _ => call("Place", " not-everywhere"),
            },
            _ if ["top", "bottom", "left", "right"].contains(&was.as_str()) => {
                let mut back = String::new();
                for (key, share) in shares.iter().filter(|(_, share)| !share.is_empty()) {
                    back.push_str(&format!("gsettings set org.talkos.desktop {key} {share}; "));
                }
                back + &call("Place", &format!(" {was}"))
            }
            _ => format!(
                "gsettings set org.talkos.desktop window-place free; \
                 gsettings set org.talkos.desktop window-rect '{}'; {}",
                rect.stdout.trim().replace('\'', ""),
                call("Place", " free")
            ),
        };
        let says = match how {
            "whole" => t!("place.as_big_as_it_goes"),
            "full" => t!("place.the_whole_screen"),
            "as-it-was" => return Reply::say(t!("place.as_i_was")),
            "above" => t!("place.i_stay_on_top_of_other"),
            "not-above" => t!("place.other_windows_can_cover_me_now"),
            "everywhere" => t!("place.on_every_desktop"),
            "not-everywhere" => t!("place.on_one_desktop"),
            "free" => t!("place.loose_again_drag_me_where_you"),
            "bigger" => t!("place.bigger_ill_remember_it"),
            "smaller" => t!("place.smaller_ill_remember_it"),
            "slim" => match was.as_str() {
                "top" => t!("place.just_a_line_now_i_open"),
                "bottom" => t!("place.just_a_line_pull_the_top"),
                // At a side there is no such edge to pull.
                _ => t!("place.just_a_line_say_it"),
            },
            "usual" => t!("place.my_usual_size_again"),
            _ if matches!(place, Place::By(true, _)) => t!("place.bigger_ill_remember_it"),
            _ if matches!(place, Place::By(false, _)) => t!("place.smaller_ill_remember_it"),
            _ if sized => t!("place.that_big_and_next_time_too"),
            _ => t!("place.here_and_next_time_too_unsnap"),
        };
        let both = own.then(|| t!("own_desktop.and_a_window", says = says));
        let says = both.as_deref().unwrap_or(says);
        // Two of them are nothing that can be seen, and one hides nearly all.
        let word = match how {
            "above" | "not-above" | "everywhere" | "not-everywhere" => "",
            "slim" => t!("few_words.a_line"),
            "whole" => t!("few_words.whole"),
            "full" => t!("place.the_whole_screen"),
            "bigger" => t!("few_words.bigger"),
            "smaller" => t!("few_words.smaller"),
            _ if matches!(place, Place::By(true, _)) => t!("few_words.bigger"),
            _ if matches!(place, Place::By(false, _)) => t!("few_words.smaller"),
            _ if sized || how == "usual" => t!("few_words.done"),
            _ => t!("few_words.moved"),
        };
        let reply = self.remember_change(says, "where I am".into(), Vec::new(), vec![back]);
        match word {
            "" => reply,
            word => reply.in_a_word(word, ""),
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that Paco goes away when told to, and that nothing else is hidden
    /// by it.
    #[test]
    fn he_gets_out_of_the_way() {
        for said in [
            "get out of the way",
            "paco, get out of my way for a minute",
            "hide yourself for a bit",
            "go away please",
            "can you step aside, i need to work",
            "minimize the smart terminal",
            "hide",
            "disappear for a while",
        ] {
            assert_eq!(understand(said), Some(Place::To("down")), "{said}");
        }
        for said in [
            "minimize this window",
            "hide the dock",
            "move the calculator out of the way",
            "hide my files",
            "make the errors go away",
            "why did my icons disappear",
            "go down to desktop 2",
            "minimize firefox",
        ] {
            assert_ne!(understand(said), Some(Place::To("down")), "{said}");
        }
    }

    /// What the date in the menu says when it is pressed.
    ///
    /// Proves that these sentences ask for the calendar of the desktop.
    #[test]
    fn the_calendar_comes_down() {
        for said in [
            "show the calendar under the time",
            "show the calendar at the top",
            "open the calendar at the top",
            "drop down the calendar",
        ] {
            assert_eq!(understand(said), Some(Place::Calendar), "{said}");
        }
    }

    /// Runs the sentences of a test file. A wrong desktop is never allowed, and
    /// at most three may be missed.
    #[test]
    fn a_desktop_with_a_number_is_a_place_to_go() {
        let all = include_str!("../../../tests/people/to_desktops_unseen.tsv");
        let lines: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
        let (mut missed, mut wrong) = (Vec::new(), Vec::new());
        for line in &lines {
            let (said, wanted) = line.split_once('\t').unwrap();
            let got = goes_to_a_desktop(said).filter(|(_, sure)| *sure);
            let wanted = wanted.parse::<u32>().ok();
            match got.map(|(n, _)| n) {
                got if got == wanted => {}
                None => missed.push(said),
                Some(_) => wrong.push(said),
            }
        }
        println!(
            "{} of {}, missed {missed:?}",
            lines.len() - missed.len(),
            lines.len()
        );
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(missed.len() <= 3, "{missed:?}");
    }

    /// Proves which way the window grows and how far, and that other sizes are
    /// left alone.
    #[test]
    fn the_screen_is_shared() {
        let by = |bigger, points| Some(Place::By(bigger, points));
        for (said, place) in [
            ("give me a little more desktop", by(false, 10)),
            ("I need more room for my windows", by(false, 20)),
            ("you take up too much of the screen", by(false, 20)),
            ("a lot more screen please", by(false, 35)),
            ("less terminal, more desktop", by(false, 20)),
            ("let me see a bit more of the wallpaper", by(false, 10)),
            ("more of you", by(true, 20)),
            ("give the smart terminal more space", by(true, 20)),
            ("can you give me more space", None),
            ("the window is too small", by(true, 20)),
            ("more room for the chat", by(true, 20)),
            (
                "could you shrink the chat box to show my work?",
                by(false, 20),
            ),
            (
                "resize the smart terminal window to free up some space",
                by(false, 20),
            ),
            ("Paco, make your window a lot bigger", None),
            ("make paco a little smaller please", by(false, 10)),
            // Of something else.
            ("paco, compress the holiday pictures", None),
            ("make paco's text bigger", None),
            ("reduce the volume of the chat", None),
            ("i need more space", None),
            ("open more windows", None),
            ("show me more files on my desktop", None),
            ("open the desktop", None),
            ("more desktops", None),
        ] {
            assert_eq!(understand(said), place, "{said}");
        }
    }

    /// Proves that "second" and "3rd" work like a number, and that an app on a
    /// desktop is not the user going there.
    #[test]
    fn a_desktop_can_be_counted_too() {
        for (text, wanted) in [
            ("over to the second desktop is where i'm headed, hon", 2),
            ("go to the 3rd desktop", 3),
            ("take me to my first desktop please", 1),
            ("desktop 2 is where i want to be", 2),
        ] {
            assert_eq!(goes_to_a_desktop(text), Some((wanted, true)), "{text}");
        }
        assert_eq!(
            goes_to_a_desktop("put firefox on the second desktop").filter(|w| w.1),
            None
        );
    }

    /// Proves that filling the screen needs our name, and never catches another
    /// window.
    #[test]
    fn the_whole_screen_is_for_who_is_named() {
        for (text, wanted) in [
            ("maximize talkos terminal", "whole"),
            ("maximize yourself", "whole"),
            ("make the smart terminal as big as possible", "whole"),
            ("Paco, take up the whole screen", "whole"),
            ("make your window fill the whole screen", "whole"),
            ("smart terminal full screen", "full"),
            ("go full screen paco", "full"),
            ("exit full screen, talkos", "as-it-was"),
            ("restore the smart terminal", "as-it-was"),
        ] {
            assert_eq!(understand(text), Some(Place::To(wanted)), "{text}");
        }
        for text in [
            "maximize firefox",
            "can you maximize firefox",
            "make the video full screen",
            "restore my files",
            "restore the talkos backup",
            "can you maximize it",
        ] {
            assert_eq!(all_of_the_screen(text), None, "{text}");
        }
    }

    /// Proves the rest of understand(): sides, sizes, the dock, every desktop
    /// and workspaces, and what is not for it.
    #[test]
    fn its_own_window_and_no_other() {
        for (said, place) in [
            ("snap to the top", Some("top")),
            ("snap to the bottom.", Some("bottom")),
            ("snap left", Some("left")),
            ("snap yourself to the right side", Some("right")),
            ("dock the smart terminal at the bottom", Some("bottom")),
            ("move this window to the top", Some("top")),
            ("put the talkos window on the left", Some("left")),
            ("unsnap", Some("free")),
            ("make this window bigger", Some("bigger")),
            ("make it bigger", Some("bigger")),
            ("make this window smaller", Some("smaller")),
            ("stay on top", Some("above")),
            ("don't stay on top", Some("not-above")),
            ("make the screen bigger", None),
            ("make the text bigger", None),
            ("move firefox to the left", None),
            ("snap firefox to the left", None),
            ("move the report to documents", None),
            ("go to the top", None),
            ("make a folder", None),
            ("make the text 40% bigger", None),
            ("set the volume to 40%", None),
            ("make a slim folder", None),
            ("terminal on the right", Some("right")),
            ("make this window a slim line", Some("slim")),
            ("be a slim line at the top", Some("slim")),
            ("make this window the usual size", Some("usual")),
            ("terminal on top", Some("top")),
            ("open the terminal", None),
            ("terminal", None),
        ] {
            let want = place.map(Place::To);
            assert_eq!(understand(said), want, "{said}");
        }
        assert_eq!(understand("window options"), Some(Place::Options));
        for (said, place) in [
            ("put it along the bar", Some(Place::AlongTheDock)),
            (
                "smart terminal right along the bar",
                Some(Place::AlongTheDock),
            ),
            (
                "smart terminal opposite the bar",
                Some(Place::OppositeTheDock),
            ),
            (
                "put the terminal opposite the dock",
                Some(Place::OppositeTheDock),
            ),
            ("snap next to the dock", Some(Place::AlongTheDock)),
            ("put firefox next to the dock", None),
            ("next workspace", Some(Place::Workspace("next"))),
            ("be on every desktop", Some(Place::To("everywhere"))),
            (
                "I want you to follow me to all desktops",
                Some(Place::To("everywhere")),
            ),
            (
                "smart terminal should stay on every workspace please",
                Some(Place::To("everywhere")),
            ),
            (
                "stay on one desktop only",
                Some(Place::To("not-everywhere")),
            ),
            (
                "stop following me to every desktop",
                Some(Place::To("not-everywhere")),
            ),
            ("show me all desktops", None),
            ("put my photos on every desktop", None),
            ("switch to workspace 2", Some(Place::WorkspaceNumber(2))),
            ("give me 6 workspaces", None),
            ("open a new virtual desktop", Some(Place::Workspace("new"))),
            ("go to the next desktop", Some(Place::Workspace("next"))),
            ("take me to desk 2", Some(Place::WorkspaceNumber(2))),
            (
                "switch to the other desktop",
                Some(Place::Workspace("other")),
            ),
            ("back to desktop 1", Some(Place::WorkspaceNumber(1))),
            ("return to desktop 1", Some(Place::WorkspaceNumber(1))),
            ("beam me over to desktop 3", Some(Place::WorkspaceNumber(3))),
            (
                "can you return to workspace 2",
                Some(Place::WorkspaceNumber(2)),
            ),
            ("would you guide me gently over to desktop two and", None),
            (
                "carry me to desktop two if you would",
                Some(Place::WorkspaceNumber(2)),
            ),
            (
                "I need to be on workspace 3 for a bit",
                Some(Place::WorkspaceNumber(3)),
            ),
            ("i want desktop 2", Some(Place::WorkspaceNumber(2))),
            (
                "get us to workspace two instead of one",
                Some(Place::WorkspaceNumber(2)),
            ),
            ("hop over to 3", Some(Place::WorkspaceNumber(3))),
            ("send me to 2", Some(Place::WorkspaceNumber(2))),
            ("put my browser on desktop 2", None),
            ("i want firefox on desktop 2", None),
            ("remind me to tidy desktop 2", None),
            ("i was on desktop 2", None),
            ("turn it up to 3", None),
            ("take me to desktop one or two", None),
            ("rename desktop 2", None),
            ("what is on desktop 2", None),
            ("open the desktop", None),
            ("go to the desktop", None),
            ("go to my desktop folder", None),
            ("what is a workspace", None),
            (
                "half smart terminal half desktop",
                Some(Place::Size(Some("top"), 50)),
            ),
            (
                "smart terminal on the top half",
                Some(Place::Size(Some("top"), 50)),
            ),
            (
                "make the smart terminal 40% of the screen",
                Some(Place::Size(None, 40)),
            ),
            (
                "take up the bottom third",
                Some(Place::Size(Some("bottom"), 33)),
            ),
            ("add the bar", None),
        ] {
            assert_eq!(understand(said), place, "{said}");
        }
    }
}

// END OF FILE
