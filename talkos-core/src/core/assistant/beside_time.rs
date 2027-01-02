// ============================================================================
// File: talkos-core/src/core/assistant/beside_time.rs
// Module: Beside the Time (icons in the bar)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Moves the small pictures of the menu that can stand in the bar of the Smart
// Terminal, at its left or right end: "put the volume icon at the left end of
// the bar". The time stays in the middle.
//
//   - How it fits in: the engine calls understand() and set_beside_time().
//     The settings menu uses words_for() for its buttons, so a press and a
//     typed sentence go the same way. The places are kept in the theme.
//   - Careful with other bars: "the volume on the left" is about loudspeakers,
//     and icons are in the dock and on the desktop too. So a word has to say
//     that it is about this bar.
//   - Limit: only the four pictures in NAMES, and English words.
// ============================================================================

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::theme::{Beside, Corner, Theme};
use crate::core::undo::LOOK;
use crate::t;

/// Which picture, and where it should go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    /// All of them, when none is named.
    corner: Option<Corner>,
    to: To,
}

/// Where a picture can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    Side(Beside),
    /// Right before (false) or right after (true) another one of them.
    Beside(Corner, bool),
    /// Trade places with another one.
    Swap(Corner),
    /// Next to the time, on any side.
    Any,
    /// Out of the bar, so that it is only in the menu.
    Menu,
}

// What people call each of them. The first name is the one that buttons use.
const NAMES: &[(Corner, &[&str])] = &[
    (
        Corner::Network,
        &["network", "wifi", "wi-fi", "internet", "connection"],
    ),
    (
        Corner::Notifications,
        &["notification", "notifications", "bell", "alerts"],
    ),
    (
        Corner::Volume,
        &[
            "volume", "sound", "speaker", "speakers", "audio", "loudness",
        ],
    ),
    (Corner::Power, &["power", "shutdown", "battery"]),
];

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// What a button says for it. Read by [`understand`] like anything typed.
///
/// `to` is an end of the bar, or None for the menu.
pub(super) fn words_for(corner: Corner, to: Option<Beside>) -> String {
    let name = NAMES.iter().find(|(c, _)| *c == corner);
    let name = name.map_or("", |(_, names)| names[0]);
    match to {
        Some(Beside::Left) => format!("put the {name} icon at the left end of the bar"),
        Some(Beside::Right) => format!("put the {name} icon at the right end of the bar"),
        None => format!("put the {name} icon back in the menu"),
    }
}

/// What may stand around it. Any other word makes it about something else.
const AROUND: &[&str] = &[
    "the", "my", "your", "its", "his", "a", "to", "in", "on", "of", "from", "at", "move", "put",
    "place", "show", "set", "want", "i", "it", "be", "should", "let", "have", "me", "bar", "smart",
    "terminal", "icon", "button", "symbol", "picture", "little", "small", "time", "clock", "next",
    "beside", "by", "near", "side", "hand", "left", "right", "menu", "back", "only", "into",
    "over", "stand", "sit", "go", "can", "could", "you", "i'd", "like", "would", "end", "ends",
    "far", "edge", "corner", "align", "aligned", "against", "icons", "buttons", "symbols",
    "pictures", "all", "those", "these", "them", "four", "other", "are", "is", "side's", "away",
    "again", "keep", "remove", "take", "hide", "just", "before", "after", "up", "there", "with",
    "and",
];

/// Reads such a wish from a message, or returns None when it is about something
/// else.
///
/// Every word has to be known, so that a sentence about anything else is not
/// taken for one about these pictures.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if let Some(wish) = next_to(&words) {
        return Some(wish);
    }
    let mut named = NAMES.iter().filter(|(_, names)| has(names));
    let several = has(&["icons", "buttons", "symbols", "pictures"]);
    let (corner, names) = match (named.next(), named.next()) {
        (Some((corner, names)), None) => (Some(*corner), *names),
        (None, None) if several => (None, &[][..]),
        _ => return None,
    };
    // Whose bar it is: there are icons in the dock and on the desktop too.
    let the_end = has(&["end", "edge", "far", "corner", "bar"]) && !has(&["task", "top"]);
    // Ubuntu's own can't be moved, so a button with its name is one of mine.
    let one_of_mine = corner.is_some()
        && has(&["icon", "button", "symbol", "bell"])
        && has(&["side", "hand", "end"])
        && !has(&["task", "top"]);
    let the_time = has(&["time", "clock"])
        || one_of_mine
        || the_end && (corner.is_some() || has(&["terminal", "your"]));
    let known = |w: &str| AROUND.contains(&w) || CHATTER.contains(&w) || names.contains(&w);
    if words.len() > 18 || !words.iter().all(|w| known(w)) {
        return None;
    }
    let away = has(&["remove", "take", "hide", "away"]);
    let icon = several || has(&["icon", "button", "symbol", "picture", "bell"]);
    // "Put the volume on the left" is about loudspeakers.
    let to = match (has(&["left", "before"]), has(&["right", "after"])) {
        _ if has(&["menu"]) && (icon || the_time) => To::Menu,
        _ if away && the_time && icon => To::Menu,
        (true, false) if the_time && !away => To::Side(Beside::Left),
        (false, true) if the_time && !away => To::Side(Beside::Right),
        (false, false) if the_time && has(&["next", "beside", "by", "near", "with"]) => To::Any,
        _ => return None,
    };
    let does = has(&[
        "move", "put", "place", "show", "set", "want", "let", "have", "like", "keep", "remove",
        "take", "hide", "should", "go",
    ]);
    does.then_some(Wish { corner, to })
}

/// "Put the sound icon left of the power icon", "swap the bell and the wifi
/// icon". The first one goes, and the second one stays.
///
/// None when the message does not name exactly two of them.
fn next_to(words: &[&str]) -> Option<Wish> {
    let corner = |w: &str| NAMES.iter().find(|(_, names)| names.contains(&w));
    let mut at = words
        .iter()
        .enumerate()
        .filter_map(|(i, w)| corner(w).map(|(corner, _)| (i, *corner)));
    let (one, corner_one) = at.next()?;
    let (other, corner_other) = at.next()?;
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let more = [
        "swap",
        "switch",
        "exchange",
        "places",
        "between",
        "front",
        "behind",
        "ahead",
        "directly",
        "right",
        "should",
        "positions",
        "order",
        "bell",
    ];
    let known = |w: &&str| {
        corner(w).is_some() || AROUND.contains(w) || CHATTER.contains(w) || more.contains(w)
    };
    let a_picture = has(&[
        "icon", "icons", "button", "buttons", "symbol", "symbols", "bell",
    ]);
    if at.next().is_some() || !a_picture || words.len() > 18 || !words.iter().all(known) {
        return None;
    }
    let corner = Some(corner_one);
    if has(&["swap", "switch", "exchange"]) {
        return (corner_one != corner_other).then_some(Wish {
            corner,
            to: To::Swap(corner_other),
        });
    }
    // Only what stands between the two says how: "to the left of", "before".
    let between = &words[one + 1..other];
    let says = |any: &[&str]| between.iter().any(|w| any.contains(w));
    let after = match (
        says(&["left", "before", "front", "ahead"]),
        says(&["right", "after", "behind", "next", "beside", "by", "near"]),
    ) {
        (true, _) => false,
        (_, true) => true,
        _ => return None,
    };
    Some(Wish {
        corner,
        to: To::Beside(corner_other, after),
    })
}

/// Returns the name of a picture in the language that is set.
fn name_of(corner: Corner) -> &'static str {
    match corner {
        Corner::Network => t!("beside_time.network"),
        Corner::Notifications => t!("beside_time.notifications"),
        Corner::Volume => t!("beside_time.volume"),
        Corner::Power => t!("beside_time.power"),
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Among each other. One that is only in the menu comes along to where the
    /// other one is, and with both in the menu there is no order to change.
    ///
    /// `corner` goes, `other` stays, and `to` says whether it is before, after
    /// or a trade.
    fn set_their_order(&mut self, corner: Corner, other: Corner, to: To) -> Reply {
        let before = Theme::load();
        let mut look = before.clone();
        let (name, beside) = (name_of(corner), name_of(other));
        let went = match to {
            To::Swap(_) => {
                let both = [corner, other].iter().all(|c| before.beside(*c).is_some());
                for side in [&mut look.left_of_time, &mut look.right_of_time] {
                    for one in side.iter_mut() {
                        *one = match *one {
                            c if c == corner => other,
                            c if c == other => corner,
                            c => c,
                        };
                    }
                }
                both
            }
            To::Beside(_, after) => look.put_next_to(corner, other, after),
            _ => false,
        };
        if !went {
            return Reply::sorry(t!("beside_time.only_in_the_menu_now", name = beside)).choice(
                t!("beside_time.both_at_the_right"),
                words_for(other, Some(Beside::Right)),
            );
        }
        if look == before {
            return Reply::say(t!("beside_time.is_there_already", name = name));
        }
        if let Err(e) = look.save() {
            return Reply::sorry(t!("dress.i_couldnt_keep_that", e = e));
        }
        let says = t!("beside_time.is_beside", name = name, other = beside);
        self.keep_the_bar(&before, &look, &says, t!("beside_time.about", name = name))
    }

    /// Carries out the wish and returns the answer. Without a named picture it
    /// moves all of them.
    pub(super) fn set_beside_time(&mut self, wish: Wish) -> Reply {
        if let (Some(corner), To::Beside(other, _) | To::Swap(other)) = (wish.corner, wish.to) {
            return self.set_their_order(corner, other, wish.to);
        }
        let before = Theme::load();
        let mut look = before.clone();
        let all = || NAMES.iter().map(|(corner, _)| *corner);
        // The ones that are there, or all of them when none is.
        let mut which: Vec<Corner> = match wish.corner {
            Some(corner) => vec![corner],
            None => all().filter(|c| before.beside(*c).is_some()).collect(),
        };
        if which.is_empty() {
            which = all().collect();
        }
        let now = before.beside(which[0]);
        let to = match wish.to {
            To::Side(side) => Some(side),
            To::Any => Some(now.unwrap_or(Beside::Right)),
            To::Menu | To::Beside(..) | To::Swap(_) => None,
        };
        for corner in &which {
            look.put_beside(*corner, to);
        }
        if wish.corner.is_none() {
            return self.set_them_all(&before, &look, to);
        }
        let name = name_of(which[0]);
        if now == to {
            return Reply::say(t!("beside_time.is_there_already", name = name));
        }
        if let Err(e) = look.save() {
            return Reply::sorry(t!("dress.i_couldnt_keep_that", e = e));
        }
        let says = match to {
            Some(Beside::Left) => t!("beside_time.is_left", name = name),
            Some(Beside::Right) => t!("beside_time.is_right", name = name),
            None => t!("beside_time.is_in_the_menu", name = name),
        };
        self.keep_the_bar(&before, &look, &says, t!("beside_time.about", name = name))
    }

    /// Saves the look after all pictures moved, and says so. `before` and
    /// `look` are the theme from before and after.
    fn set_them_all(&mut self, before: &Theme, look: &Theme, to: Option<Beside>) -> Reply {
        if (&before.left_of_time, &before.right_of_time)
            == (&look.left_of_time, &look.right_of_time)
        {
            return Reply::say(t!("beside_time.they_are_there_already"));
        }
        if let Err(e) = look.save() {
            return Reply::sorry(t!("dress.i_couldnt_keep_that", e = e));
        }
        let says = match to {
            Some(Beside::Left) => t!("beside_time.all_left"),
            Some(Beside::Right) => t!("beside_time.all_right"),
            None => t!("beside_time.all_in_the_menu"),
        };
        self.keep_the_bar(before, look, says, t!("beside_time.about_all").into())
    }

    /// Writes the change down, so that undo brings the bar back, and returns
    /// `says` as the answer. `about` is the name for the undo list.
    fn keep_the_bar(&mut self, before: &Theme, look: &Theme, says: &str, about: String) -> Reply {
        let back = before.way_back(look);
        self.remember_change(says, about, Vec::new(), vec![format!("{LOOK}{back}")])
            .in_a_word(t!("few_words.moved"), "")
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks places at an end and beside another picture, sentences about
    /// other things, and that every button is understood.
    #[test]
    fn a_picture_goes_beside_the_time_when_that_is_said() {
        let side = To::Side;
        for (text, corner, to) in [
            (
                "put the volume icon left of the time",
                Corner::Volume,
                side(Beside::Left),
            ),
            (
                "i want the wifi symbol to the right of the clock",
                Corner::Network,
                side(Beside::Right),
            ),
            (
                "move the power button next to the time",
                Corner::Power,
                To::Any,
            ),
            (
                "can you show the bell before the time",
                Corner::Notifications,
                side(Beside::Left),
            ),
            (
                "take the sound icon away from the time",
                Corner::Volume,
                To::Menu,
            ),
            (
                "put the network icon back in the menu",
                Corner::Network,
                To::Menu,
            ),
        ] {
            let corner = Some(corner);
            assert_eq!(understand(text), Some(Wish { corner, to }), "{text}");
        }
        for (text, to) in [
            (
                "I want those icons right aligned in the bar of the smart terminal",
                side(Beside::Right),
            ),
            (
                "the small buttons should be on the left side, far from the time",
                side(Beside::Left),
            ),
        ] {
            assert_eq!(understand(text), Some(Wish { corner: None, to }), "{text}");
        }
        for (text, corner, to) in [
            (
                "put the sound icon left of the power icon",
                Corner::Volume,
                To::Beside(Corner::Power, false),
            ),
            (
                "move the bell to the right of the wifi icon please",
                Corner::Notifications,
                To::Beside(Corner::Network, true),
            ),
            (
                "swap the network icon and the power icon",
                Corner::Network,
                To::Swap(Corner::Power),
            ),
            (
                "move the power button to the right side",
                Corner::Power,
                side(Beside::Right),
            ),
        ] {
            let corner = Some(corner);
            assert_eq!(understand(text), Some(Wish { corner, to }), "{text}");
        }
        for text in [
            "is the network or the power button broken",
            "turn off the sound and the network",
            "put the volume on the left",
            "put the icons on the right",
            "align the icons of the task bar to the left",
            "turn the volume up at the right time",
            "what is the power button for",
            "move the dock to the left",
            "is it the right time to update the network",
            "hide the time",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
        // Each button says what is understood again.
        for (corner, _) in NAMES {
            for to in [Some(Beside::Left), Some(Beside::Right), None] {
                let wish = understand(&words_for(*corner, to)).unwrap();
                let same = match wish.to {
                    To::Side(side) => Some(side),
                    _ => None,
                };
                assert_eq!((wish.corner, same), (Some(*corner), to));
            }
        }
    }
}

// END OF FILE
