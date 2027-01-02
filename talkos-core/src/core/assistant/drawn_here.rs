// ============================================================================
// File: talkos-core/src/core/assistant/drawn_here.rs
// Module: Programs in the Window (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Programs that draw on a whole terminal, like htop, run in the window of the
// Smart Terminal or in a terminal window of their own. This file reads which
// of the two someone wants from now on and keeps it in the settings.
//
//   - Used by: launch.rs looks at the setting when such a program starts.
//   - Limit: a wish about one program by name ("open vim in a separate
//     window") is only about that one, and is not read here.
// ============================================================================

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

/// What the buttons say for the person. `understand` reads both.
pub(super) const APART: &str = "open programs like htop in their own window";
pub(super) const HERE: &str = "run programs like htop in your window";

/// Words that belong to this wish and say nothing else.
const ALSO_SAID: &[&str] = &[
    "like", "such", "as", "their", "its", "from", "now", "on", "always", "open", "start", "run",
    "keep", "let", "programs", "commands", "tools",
];

/// Where such programs should run from now on.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Wish {
    /// True for a window of their own.
    pub apart: bool,
    /// The words from `ALSO_SAID` that the sentence had. They are kept so that
    /// the check for unread words (reading.rs) sees that they were read.
    also: Vec<&'static str>,
}

/// Reads where such programs should run from now on, or returns None when the
/// sentence is about something else, a question, or only one program by name.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let kind = has(&["programs", "commands", "tools"])
        && has(&["htop", "vim", "nano", "terminal", "fullscreen", "draw"]);
    let asks = [
        "what", "why", "how", "does", "do", "is", "are", "which", "where",
    ];
    if !kind || words.len() > 16 || words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    let not = has(&["don't", "dont", "not", "never", "stop"]);
    let own = low.contains("own window")
        || low.contains("own terminal")
        || low.contains("separate window")
        || low.contains("another window");
    let here = has(&["here", "inside"]) || low.contains("your window") || low.contains("in paco");
    // "Don't run them here" means apart, and "not in their own window" means
    // here. With both places or none it isn't clear, so it is left alone.
    let apart = match (own, here) {
        (true, false) => !not,
        (false, true) => not,
        _ => return None,
    };
    let said = |word: &&&str| words.contains(*word);
    let also = ALSO_SAID.iter().filter(said).copied().collect();
    Some(Wish { apart, also })
}

impl Assistant {
    /// Keeps in the settings whether such programs get their own window.
    /// Returns the answer with a button for the other way.
    pub(super) fn draw_apart(&mut self, apart: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.window.programs_apart = apart;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        let (says, back) = match apart {
            true => (t!("drawn.apart"), HERE),
            false => (t!("drawn.here"), APART),
        };
        Reply::say(says).choice(t!("engine.take_that_back"), back)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that both ways are read, and that one program or a question is
    /// left alone.
    #[test]
    fn where_they_run_from_now_on() {
        for (said, apart) in [
            (APART, Some(true)),
            (HERE, Some(false)),
            (
                "don't open terminal programs in their own window",
                Some(false),
            ),
            ("keep tools like vim inside your window please", Some(false)),
            ("open htop", None),
            ("open vim in a separate window", None),
            ("what programs like htop are there", None),
        ] {
            assert_eq!(understand(said).map(|w| w.apart), apart, "{said}");
        }
    }
}

// END OF FILE
