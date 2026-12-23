//! Where the TalkOS window is: against a side, bigger or smaller, on top.
//!
//! On Wayland only the desktop may place a window, so the TalkOS extension
//! does it, and remembers it. Dragging and resizing work without it.

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::call;
use crate::core::desktop::pieces::{self, Side};

/// What the window should do. The words are what the extension knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// All windows at once, the way Ubuntu shows them.
    Overview,
    /// Only asks what there is.
    Options,
    To(&'static str),
    /// Against the same edge as the dock, right beside it.
    AlongTheDock,
    /// On the other side of the screen.
    OppositeTheDock,
}

pub(super) fn understand(text: &str) -> Option<Place> {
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
    if let Some(place) = beside_the_dock(&words) {
        return Some(place);
    }
    // Its own window, by any of its names. Another app has a name of its own.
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
    let (first, rest) = words.split_first()?;
    match *first {
        "snap" | "dock" | "move" | "go" | "put" | "stick" | "place" | "sit" => {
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

/// "Put it along the bar", "smart terminal opposite the bar".
fn beside_the_dock(words: &[&str]) -> Option<Place> {
    if !words.iter().any(|w| ["bar", "dock", "taskbar"].contains(w))
        || words.iter().any(|w| ["top", "bottom", "left"].contains(w))
    {
        return None;
    }
    let mut place = None;
    for word in words {
        match *word {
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

impl Assistant {
    pub(super) fn place(&mut self, place: Place) -> Reply {
        let how = match place {
            Place::Options => {
                return Reply::say(
                    "Drag me by the top line, and pull an edge to resize me. Or pick a place.",
                )
                .choice("Top", "snap to the top")
                .choice("Bottom", "snap to the bottom")
                .choice("Left", "snap to the left")
                .choice("Right", "snap to the right")
                .choice("Loose, where I put you", "unsnap")
                .choice("Bigger", "make this window bigger")
                .choice("Smaller", "make this window smaller")
                .choice("Always on top", "stay on top")
                .choice("Not always on top", "don't stay on top")
            }
            Place::Overview => {
                return match self.run_quietly(&call("Place", " overview")).success() {
                    true => Reply::say("All your windows.").stepping_aside(),
                    false => self.show_windows(),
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
                        return Reply::say("The dock is out of sight, so pick a side yourself.")
                            .choice("Top", "snap to the top")
                            .choice("Bottom", "snap to the bottom")
                            .choice("Left", "snap to the left")
                            .choice("Right", "snap to the right")
                    }
                }
            }
        };
        let was = self.look_up("gsettings get org.talkos.desktop window-place");
        let above = self.look_up("gsettings get org.talkos.desktop window-above");
        let rect = self.look_up("gsettings get org.talkos.desktop window-rect");
        let outcome = self.run_quietly(&call("Place", &format!(" {how}")));
        if !outcome.success() {
            return Reply::sorry(
                "That's up to the desktop, and my extension for it isn't running. It starts when \
                 you log out and in once. Until then you can drag me by the top line and pull my \
                 edges.",
            );
        }
        let was = was.stdout.trim().trim_matches('\'').to_string();
        let back = match how {
            "above" | "not-above" => match above.stdout.trim() {
                "true" => call("Place", " above"),
                _ => call("Place", " not-above"),
            },
            _ if ["top", "bottom", "left", "right"].contains(&was.as_str()) => {
                call("Place", &format!(" {was}"))
            }
            _ => format!(
                "gsettings set org.talkos.desktop window-place free; \
                 gsettings set org.talkos.desktop window-rect '{}'; {}",
                rect.stdout.trim().replace('\'', ""),
                call("Place", " free")
            ),
        };
        let says = match how {
            "above" => "I stay on top of other windows.",
            "not-above" => "Other windows can cover me now.",
            "free" => "Loose again. Drag me where you like.",
            "bigger" => "Bigger. I'll remember it.",
            "smaller" => "Smaller. I'll remember it.",
            _ => "Here, and next time too. \"Unsnap\" lets go.",
        };
        self.remember_change(says, "where I am".into(), Vec::new(), vec![back])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            ("make the smart terminal smaller", Some("smaller")),
            ("stay on top", Some("above")),
            ("don't stay on top", Some("not-above")),
            ("make the screen bigger", None),
            ("make the text bigger", None),
            ("move firefox to the left", None),
            ("snap firefox to the left", None),
            ("move the report to documents", None),
            ("go to the top", None),
            ("make a folder", None),
            ("smart terminal on the top half", Some("top")),
            ("put the smart terminal on the bottom half", Some("bottom")),
            ("terminal on the right", Some("right")),
            ("half smart terminal half desktop", Some("top")),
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
            ("add the bar", None),
        ] {
            assert_eq!(understand(said), place, "{said}");
        }
    }
}
