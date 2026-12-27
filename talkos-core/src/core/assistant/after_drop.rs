//! After something was let go over the taco, TalkOS comes up, or they stay
//! where they are. What was dropped lies here either way.

use super::again::CHATTER;
use crate::core::desktop::preferences::{Ask, To};

/// As the list of settings calls it.
pub(super) const NAME: &str = "coming to me after a drop on the taco";

/// Whether a drop brings them here, when that is what they decide.
pub(super) fn understand(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let any_part = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let drops = has(&[
        "drop", "drops", "dropped", "dropping", "drag", "dragged", "dragging",
    ]) || low.contains("let go");
    let on_it = has(&["taco", "icon"]) || any_part(&["on you", "onto you", "over you", "to you"]);
    // A rule, and not the one drop that is meant.
    let lasting = has(&[
        "when", "whenever", "after", "always", "never", "if", "once", "every", "each",
    ]);
    if !drops || !on_it || !lasting || words.len() > 24 {
        return None;
    }
    let asks = [
        "what", "what's", "why", "how", "does", "is", "where", "who", "did",
    ];
    if words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    let stays = has(&["stay", "stays"])
        || any_part(&[
            "where i am",
            "keep me here",
            "leave me",
            "in the background",
        ]);
    let goes = has(&[
        "take", "bring", "brings", "switch", "jump", "go", "open", "opens", "come", "move", "pop",
        "show",
    ]);
    let not = has(&["don't", "dont", "not", "never", "stop", "without", "no"]);
    match (stays, goes) {
        (true, _) => Some(not && !goes),
        (false, true) => Some(!not),
        (false, false) => None,
    }
}

pub(super) fn ask(goes: bool) -> Ask {
    Ask {
        setting: NAME.to_string(),
        to: if goes { To::On } else { To::Off },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_brings_them_here_or_leaves_them() {
        for (said, goes) in [
            ("when i drop something on the taco, stay here", Some(false)),
            ("don't switch to you after a drop on the taco", Some(false)),
            (
                "leave me where i am when i drag a file to the taco",
                Some(false),
            ),
            (
                "whenever I drop a file on you don't jump to the terminal",
                Some(false),
            ),
            ("never open up when i drop files on the icon", Some(false)),
            (
                "bring me to you when i drop something on the taco",
                Some(true),
            ),
            (
                "always take me along after dropping a file on the taco",
                Some(true),
            ),
            ("if i drop a picture on the taco open yourself", Some(true)),
            // One drop, a question, or something else.
            ("i dropped a file on the taco", None),
            ("what happens when i drop a file on the taco", None),
            ("when i drop a file in downloads, stay here", None),
            ("open the file i dropped on you", None),
        ] {
            assert_eq!(understand(said), goes, "{said}");
        }
    }
}
