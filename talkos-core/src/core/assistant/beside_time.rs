//! The small pictures of the menu that can stand in the bar of the Smart
//! Terminal, at its left or right end: "put the volume icon at the left end of
//! the bar". The time stays in the middle.

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::theme::{Beside, Corner, Theme};
use crate::core::undo::LOOK;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    /// All of them, when none is named.
    corner: Option<Corner>,
    to: To,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum To {
    Side(Beside),
    /// Next to the time, on any side.
    Any,
    Menu,
}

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

/// What a button says for it. Read by [`understand`] like anything typed.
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

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let mut named = NAMES.iter().filter(|(_, names)| has(names));
    let several = has(&["icons", "buttons", "symbols", "pictures"]);
    let (corner, names) = match (named.next(), named.next()) {
        (Some((corner, names)), None) => (Some(*corner), *names),
        (None, None) if several => (None, &[][..]),
        _ => return None,
    };
    // Whose bar it is: there are icons in the dock and on the desktop too.
    let the_end = has(&["end", "edge", "far", "corner", "bar"]) && !has(&["task", "top"]);
    let the_time =
        has(&["time", "clock"]) || the_end && (corner.is_some() || has(&["terminal", "your"]));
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

impl Assistant {
    pub(super) fn set_beside_time(&mut self, wish: Wish) -> Reply {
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
            To::Menu => None,
        };
        for corner in &which {
            look.put_beside(*corner, to);
        }
        if wish.corner.is_none() {
            return self.set_them_all(&before, &look, to);
        }
        let name = match which[0] {
            Corner::Network => t!("beside_time.network"),
            Corner::Notifications => t!("beside_time.notifications"),
            Corner::Volume => t!("beside_time.volume"),
            Corner::Power => t!("beside_time.power"),
        };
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

    fn keep_the_bar(&mut self, before: &Theme, look: &Theme, says: &str, about: String) -> Reply {
        let back = before.way_back(look);
        self.remember_change(says, about, Vec::new(), vec![format!("{LOOK}{back}")])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for text in [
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
                    To::Any | To::Menu => None,
                };
                assert_eq!((wish.corner, same), (Some(*corner), to));
            }
        }
    }
}
