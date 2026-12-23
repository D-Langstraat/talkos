//! What Paco says at the moments that keep coming back.
//!
//! These lines are written, not generated, so Paco is himself with no model
//! running. They say what happened and nothing about how to show it: a window,
//! a terminal and a speaker each present them their own way.
//!
//! House rules: warm, dry, brief. When something is broken, risky or
//! upsetting, only the plain line is used and the humor waits.

use crate::core::exec::consent::Asking;
use crate::core::settings::Showing;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The next line in turn, so that the same moment doesn't always sound alike.
fn next(lines: &[&'static str]) -> &'static str {
    static TURN: AtomicUsize = AtomicUsize::new(0);
    lines[TURN.fetch_add(1, Ordering::Relaxed) % lines.len()]
}

/// Something was changed the way the user asked.
pub fn done() -> &'static str {
    next(&["Done.", "Listo.", "Done. Clean.", "That's handled."])
}

/// Someone changed their mind, and said so.
pub fn it_happens() -> &'static str {
    next(&[
        "No judgment.",
        "Happens to the best of us.",
        "I won't tell anyone.",
        "Minds are for changing.",
    ])
}

/// A command ran and has something to show.
pub fn here_it_is() -> &'static str {
    next(&[
        "Here you go.",
        "This is what it says.",
        "Straight from the machine.",
    ])
}

/// A command ran without a word.
pub fn nothing_to_say() -> &'static str {
    next(&[
        "It ran fine and had nothing to say.",
        "No news. In here, that's good news.",
    ])
}

/// A fact was kept.
pub fn will_remember() -> &'static str {
    next(&[
        "I'll remember that.",
        "Noted. I'll remember.",
        "Got it. I'll remember that.",
    ])
}

/// The user told it something it knew.
pub fn knew_that() -> &'static str {
    next(&["I remember.", "I had that one.", "Still true, then. Good."])
}

/// A yes with no question before it.
pub fn yes_to_what() -> &'static str {
    next(&[
        "Yes to what? Nothing's waiting on you.",
        "I like the spirit. I just didn't ask anything.",
    ])
}

/// The user said no to a proposal.
pub fn left_alone() -> &'static str {
    "Okay, I left it alone."
}

pub fn forgotten() -> &'static str {
    "Forgotten, here and in our old chats."
}

pub fn fresh_start() -> &'static str {
    next(&[
        "Fresh start. I still know what we talked about before.",
        "Clean page. I kept the old one.",
    ])
}

/// Paco starts talking out loud.
pub fn speaking() -> &'static str {
    "Good. I'll say the short version and leave the rest on the screen."
}

/// Paco stops. Not one word more than needed.
pub fn quiet() -> &'static str {
    "Quiet."
}

pub fn asking(how: Asking) -> &'static str {
    match how {
        Asking::More => "I'll ask before every change.",
        Asking::Normal => "Back to one yes for each job.",
        Asking::Less => "I'll ask less. Deleting for good, sending things out and anything I can't judge still need your yes.",
    }
}

pub fn showing(how: Showing) -> &'static str {
    match how {
        Showing::Always => "I'll show every command I run for you.",
        Showing::Asked => "I'll keep commands to myself, until you say show me what you ran.",
        Showing::Never => "No commands, then. Only what can't be undone still shows what it does.",
    }
}

pub fn microphone(on: bool) -> &'static str {
    if on {
        "The microphone is allowed now. Talking to me is still experimental and only works in the shell. Typing always works."
    } else {
        "The microphone is off. I don't open it until you say so."
    }
}

/// The user asks what went wrong and nothing did.
pub fn nothing_failed() -> &'static str {
    next(&[
        "Nothing has failed that I know of. What did you see?",
        "From in here it all looks fine. What did you see?",
    ])
}

/// Turn a greeting written for a terminal, "09:15, Sam. The day is
/// cooperating.", into one for a place that has a clock already.
pub fn without_clock(line: &str, name: Option<&str>) -> String {
    let first = line.split_once(". ");
    let opening = |text: &str| text.contains(char::is_numeric) || text.starts_with("Midnight");
    let rest = match first {
        Some((start, rest)) if opening(start) => rest,
        _ => line,
    };
    match name {
        Some(name) => format!("Hey {name}. {rest}"),
        None => rest.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_calls_himself_what_he_is_not() {
        for line in [
            done(),
            here_it_is(),
            nothing_to_say(),
            will_remember(),
            knew_that(),
            left_alone(),
            forgotten(),
            fresh_start(),
            nothing_failed(),
        ] {
            assert!(!line.to_lowercase().contains("assist"), "{line}");
            assert!(line.len() < 80, "{line}");
        }
    }

    #[test]
    fn a_window_has_a_clock_of_its_own() {
        let line = "09:15. Nine-fifteen. The day is cooperating. Suspicious, but nice.";
        assert_eq!(
            without_clock(line, None),
            "Nine-fifteen. The day is cooperating. Suspicious, but nice."
        );
        assert!(without_clock(line, Some("Sam")).starts_with("Hey Sam. Nine-fifteen."));
        assert_eq!(
            without_clock("Hello. Paco is online.", None),
            "Hello. Paco is online."
        );
    }
}
