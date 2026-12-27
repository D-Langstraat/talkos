//! Programs that draw on a whole terminal run in the window, or in a terminal
//! of their own.

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

pub(super) const APART: &str = "open programs like htop in their own window";
pub(super) const HERE: &str = "run programs like htop in your window";

/// Words that belong to this wish and say nothing else.
const ALSO_SAID: &[&str] = &[
    "like", "such", "as", "their", "its", "from", "now", "on", "always", "open", "start", "run",
    "keep", "let", "programs", "commands", "tools",
];

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Wish {
    pub apart: bool,
    /// What else of the sentence was read.
    also: Vec<&'static str>,
}

/// Whether they go into a window of their own, when that is what is wanted
/// from now on. One program by name is only about that one.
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

#[cfg(test)]
mod tests {
    use super::*;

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
