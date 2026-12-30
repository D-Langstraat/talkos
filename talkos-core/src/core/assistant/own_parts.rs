// ============================================================================
// File: talkos-core/src/core/assistant/own_parts.rs
// Module: Own Parts (of the window)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What people call the parts of this window: the line they type in, the
// conversation, and the window as a whole.
//
//   - One list, for everything that can be asked about them.
//   - `put` reads "move the chat bar to the bottom", and `put_own_part` does
//     it.
//   - Some names fit two parts. Then the likelier one is taken, and the other
//     one is offered on a button.
// ============================================================================

use super::engine::Assistant;
use super::place::Place;
use super::reply::Reply;
use crate::t;

/// The parts of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    /// Where someone types.
    Line,
    /// What was said.
    Talk,
    Window,
}

/// The part that a name stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Named {
    pub part: Part,
    /// What it could mean as well, when it could.
    pub or: Option<Part>,
}

/// Returns the part for a name that can only mean that one.
const fn sure(part: Part) -> Named {
    Named { part, or: None }
}

const LINE: Named = sure(Part::Line);
const TALK: Named = sure(Part::Talk);
const WINDOW: Named = sure(Part::Window);
const LINE_OR_WINDOW: Named = Named {
    part: Part::Line,
    or: Some(Part::Window),
};
const WINDOW_OR_LINE: Named = Named {
    part: Part::Window,
    or: Some(Part::Line),
};
const TALK_OR_WINDOW: Named = Named {
    part: Part::Talk,
    or: Some(Part::Window),
};

/// A name for the line can be made of two words: one for what it is for, and
/// one for what it looks like. "Text box" and "search bar" are both the line.
const FOR_TYPING: &[&str] = &[
    "typing", "type", "input", "text", "entry", "prompt", "command", "message", "question",
    "search", "ask", "writing",
];
const LOOKS_LIKE: &[&str] = &[
    "bar", "box", "line", "field", "area", "row", "prompt", "strip",
];

/// All other names, looked for from top to bottom. The longer ones stand first
/// where one is part of another.
const NAMES: &[(&str, Named)] = &[
    ("where i type", LINE),
    ("where i write", LINE),
    ("where you type", LINE),
    ("place i type", LINE),
    ("line i type in", LINE),
    ("box i type in", LINE),
    ("bar i type in", LINE),
    ("input", LINE),
    ("prompt", LINE),
    ("cursor", LINE),
    ("chat bar", LINE_OR_WINDOW),
    ("chatbar", LINE_OR_WINDOW),
    ("chat box", LINE_OR_WINDOW),
    ("chatbox", LINE_OR_WINDOW),
    ("chat line", LINE),
    ("chat field", LINE),
    ("chat window", WINDOW),
    ("chat panel", WINDOW),
    ("smart terminal", WINDOW),
    ("your window", WINDOW),
    ("this window", WINDOW),
    ("whole window", WINDOW),
    ("whole thing", WINDOW),
    ("assistant", WINDOW),
    ("terminal", WINDOW),
    ("talkos", WINDOW),
    ("yourself", WINDOW),
    ("paco", WINDOW),
    ("your bar", WINDOW_OR_LINE),
    ("panel", WINDOW),
    ("conversation", TALK_OR_WINDOW),
    ("chat history", TALK),
    ("messages", TALK),
    ("answers", TALK),
    ("replies", TALK),
    ("chat", TALK_OR_WINDOW),
];

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Finds the part that is named in these words. Returns it with the place of
/// its first word and the place after its last one, or None.
///
/// A name that says more wins: "the TalkOS chat bar" is about the bar.
pub(super) fn named_in(words: &[&str]) -> Option<(Named, usize, usize)> {
    for at in 0..words.len() {
        if let Some([what, looks]) = words.get(at..at + 2) {
            if FOR_TYPING.contains(what) && LOOKS_LIKE.contains(looks) {
                return Some((LINE, at, at + 2));
            }
        }
    }
    NAMES.iter().find_map(|(name, named)| {
        let name: Vec<&str> = name.split(' ').collect();
        let at = words.windows(name.len()).position(|some| some == name)?;
        Some((*named, at, at + name.len()))
    })
}

/// A part and where it should go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Put {
    pub what: Named,
    /// "top", "bottom", "left", "right" or "middle".
    pub side: &'static str,
}

/// Words that ask for it to go somewhere.
const MOVES: &[&str] = &[
    "move", "put", "place", "set", "stick", "shift", "pin", "dock", "snap", "drop", "bring",
    "have", "want", "like", "keep", "make", "get", "slide", "push", "send", "flip", "switch",
    "show", "relocate", "should", "be", "go", "sit", "need",
];
/// Words that change nothing about what is meant. With any other word, the
/// sentence is about something else.
const SMALL: &[&str] = &[
    "the", "to", "at", "on", "of", "a", "my", "your", "it", "its", "in", "side", "edge", "screen",
    "please", "can", "you", "could", "i", "i'd", "id", "would", "that", "this", "down", "up",
    "now", "just", "over", "all", "way", "very", "from", "window", "instead", "for", "me", "let",
    "is", "part", "thing", "talkos", "talkos's", "talkos'", "paco's", "whole", "and", "where",
    "there", "here", "back", "with", "above", "below", "corner", "half", "how", "do",
];

/// Reads an order like "move the TalkOS chat bar to the bottom". Returns None
/// for a question, and when not exactly one side is named.
pub(super) fn put(text: &str) -> Option<Put> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.!?".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 16 {
        return None;
    }
    let (what, at, end) = named_in(&words)?;
    let rest: Vec<&str> = words[..at].iter().chain(&words[end..]).copied().collect();
    let sides: Vec<&'static str> = rest
        .iter()
        .filter_map(|w| match *w {
            "top" => Some("top"),
            "bottom" | "underneath" => Some("bottom"),
            "left" => Some("left"),
            "right" => Some("right"),
            "middle" | "center" | "centre" => Some("middle"),
            _ => None,
        })
        .collect();
    // This pattern only fits when there is exactly one side.
    let [side] = sides[..] else {
        return None;
    };
    let known = |w: &&str| {
        MOVES.contains(w)
            || SMALL.contains(w)
            || LOOKS_LIKE.contains(w)
            || matches!(
                *w,
                "top" | "bottom" | "underneath" | "left" | "right" | "middle" | "center" | "centre"
            )
    };
    // A question about it is no order, and "can you" is one.
    let first = words.first()?;
    let asks = ["why", "what", "is", "does", "when", "how", "which", "who"].contains(first);
    let moves = rest.iter().any(|w| MOVES.contains(w)) || words.len() <= 6 && at == 0;
    (moves && !asks && rest.iter().all(known)).then_some(Put { what, side })
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Puts a part of the window where the text says, and returns the answer.
    /// None means that the text is about something else.
    ///
    /// The likelier part is moved and named, and the other one is a button.
    /// What is so already can't be what they meant, when there is another.
    pub(super) fn put_own_part(&mut self, text: &str) -> Option<Reply> {
        let put = put(text)?;
        let low = text.to_lowercase();
        // A real terminal that is open has a window as well.
        if low.contains("terminal")
            && !low.contains("smart terminal")
            && !self.named(&self.windows(), "terminal").is_empty()
        {
            return None;
        }
        let at_bottom = self.settings.window.newest_at_bottom;
        let so_already = |part: Part| match (part, put.side) {
            (Part::Line | Part::Talk, "top") => !at_bottom,
            (Part::Line | Part::Talk, "bottom") => at_bottom,
            _ => false,
        };
        let part = match put.what.or {
            Some(other) if so_already(put.what.part) => other,
            _ => put.what.part,
        };
        let inside = part != Part::Window && matches!(put.side, "top" | "bottom");
        if !inside {
            let mut reply = self.place(Place::To(put.side));
            if part != Part::Window && reply.ok {
                // It is as wide as the window, so it can't go there alone.
                reply.text = t!("own_parts.the_whole_window_went", says = reply.text);
            }
            if put.what.or.is_some() && matches!(put.side, "top" | "bottom") && reply.ok {
                let (label, say) = match put.side {
                    "top" => (
                        t!("own_parts.only_the_line_top"),
                        "put the newest messages at the top",
                    ),
                    _ => (
                        t!("own_parts.only_the_line_bottom"),
                        "put the newest messages at the bottom",
                    ),
                };
                if !so_already(Part::Line) {
                    reply = reply.choice(label, say);
                }
            }
            return Some(reply);
        }
        if so_already(part) {
            return Some(Reply::say(match put.side {
                "top" => t!("own_parts.is_at_the_top_already"),
                _ => t!("own_parts.is_at_the_bottom_already"),
            }));
        }
        let on_top = put.side == "top";
        let reply = self.put_newest(on_top);
        if !reply.ok {
            return Some(reply);
        }
        let mut says = Reply::say(match on_top {
            true => t!("own_parts.the_line_is_at_the_top"),
            false => t!("own_parts.the_line_is_at_the_bottom"),
        });
        if put.what.or.is_some() {
            says = match on_top {
                true => says.choice(t!("own_parts.the_window_top"), "snap to the top"),
                false => says.choice(t!("own_parts.the_window_bottom"), "snap to the bottom"),
            };
        }
        says.choices.extend(reply.choices);
        Some(says.for_anyone())
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the sentences of a file through `put`. Returns how many there are,
    /// and a line for each one that is wrong.
    fn right_of(cases: &str) -> (usize, Vec<String>) {
        let cases: Vec<&str> = cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        let mut wrong = Vec::new();
        for case in &cases {
            let mut parts = case.split('\t');
            let mut next = || parts.next().unwrap_or("").trim();
            let (said, part, side) = (next(), next(), next());
            let got = match put(said) {
                Some(put) => (format!("{:?}", put.what.part).to_uppercase(), put.side),
                None => ("NONE".to_string(), ""),
            };
            if got != (part.to_string(), side) {
                wrong.push(format!("{said}: {got:?}"));
            }
        }
        (cases.len(), wrong)
    }

    /// Names from everyday talk lead to the right part and side. All of the
    /// known ones, and three in four of those that nobody looked at.
    #[test]
    fn its_own_parts_have_everyday_names() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/own_parts.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!("../../../tests/people/own_parts_unseen.tsv"));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }
}

// END OF FILE
