//! The small pictures of the menu that can stand beside the time in the bar of
//! the Smart Terminal: "put the volume icon left of the time".

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::theme::{Beside, Corner, Theme};
use crate::core::undo::LOOK;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    corner: Corner,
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
        Some(Beside::Left) => format!("put the {name} icon left of the time"),
        Some(Beside::Right) => format!("put the {name} icon right of the time"),
        None => format!("put the {name} icon back in the menu"),
    }
}

/// What may stand around it. Any other word makes it about something else.
const AROUND: &[&str] = &[
    "the", "my", "a", "to", "in", "on", "of", "from", "at", "move", "put", "place", "show", "set",
    "want", "i", "it", "be", "should", "let", "have", "me", "bar", "smart", "terminal", "icon",
    "button", "symbol", "picture", "little", "small", "time", "clock", "next", "beside", "by",
    "near", "side", "hand", "left", "right", "menu", "back", "only", "into", "over", "stand",
    "sit", "go", "can", "could", "you", "i'd", "like", "would", "away", "again", "keep", "remove",
    "take", "hide", "just", "before", "after", "up", "there", "with", "and",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let mut named = NAMES.iter().filter(|(_, names)| has(names));
    let (Some((corner, names)), None) = (named.next(), named.next()) else {
        return None;
    };
    let the_time = has(&["time", "clock"]);
    let known = |w: &str| AROUND.contains(&w) || CHATTER.contains(&w) || names.contains(&w);
    if words.len() > 18 || !words.iter().all(|w| known(w)) {
        return None;
    }
    let away = has(&["remove", "take", "hide", "away"]);
    let icon = has(&["icon", "button", "symbol", "picture", "bell"]);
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
    does.then_some(Wish {
        corner: *corner,
        to,
    })
}

impl Assistant {
    pub(super) fn set_beside_time(&mut self, wish: Wish) -> Reply {
        let before = Theme::load();
        let mut look = before.clone();
        let to = match wish.to {
            To::Side(side) => Some(side),
            To::Any => Some(before.beside(wish.corner).unwrap_or(Beside::Right)),
            To::Menu => None,
        };
        look.put_beside(wish.corner, to);
        let name = match wish.corner {
            Corner::Network => t!("beside_time.network"),
            Corner::Notifications => t!("beside_time.notifications"),
            Corner::Volume => t!("beside_time.volume"),
            Corner::Power => t!("beside_time.power"),
        };
        if before.beside(wish.corner) == to {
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
        let back = toml::to_string(&before).unwrap_or_default();
        self.remember_change(
            &says,
            t!("beside_time.about", name = name),
            Vec::new(),
            vec![format!("{LOOK}{back}")],
        )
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
            assert_eq!(understand(text), Some(Wish { corner, to }), "{text}");
        }
        for text in [
            "put the volume on the left",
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
                assert_eq!((wish.corner, same), (*corner, to));
            }
        }
    }
}
