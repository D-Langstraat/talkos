//! Where the TalkOS window is: against a side, bigger or smaller, on top.
//!
//! On Wayland only the desktop may place a window, so the TalkOS extension
//! does it, and remembers it. Dragging and resizing work without it.

use super::engine::Assistant;
use super::reply::Reply;
use super::windows::call;

/// What the window should do. The words are what the extension knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// All windows at once, the way Ubuntu shows them.
    Overview,
    /// Only asks what there is.
    Options,
    To(&'static str),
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
        };
        let outcome = self.run_quietly(&call("Place", &format!(" {how}")));
        if !outcome.success() {
            return Reply::sorry(
                "That's up to the desktop, and my extension for it isn't running. It starts when \
                 you log out and in once. Until then you can drag me by the top line and pull my \
                 edges.",
            );
        }
        Reply::say(match how {
            "above" => "I stay on top of other windows.",
            "not-above" => "Other windows can cover me now.",
            "free" => "Loose again. Drag me where you like.",
            "bigger" => "Bigger. I'll remember it.",
            "smaller" => "Smaller. I'll remember it.",
            _ => "Here, and next time too. \"Unsnap\" lets go.",
        })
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
        ] {
            let want = place.map(Place::To);
            assert_eq!(understand(said), want, "{said}");
        }
        assert_eq!(understand("window options"), Some(Place::Options));
    }
}
