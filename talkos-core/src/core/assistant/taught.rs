//! Teaching goes on. "When I say story hour, also dim the screen", "story
//! hour shouldn't mute anything anymore", "and open the curtains first": what
//! words of theirs stand for is added to, changed and shortened in passing.
//!
//! A shortcut holds its steps one below the other. A model writes the whole
//! list anew each time, because only the whole sentence says what stays. Each
//! step is then read like something they typed, so all that he can do can be
//! a step, his own look and habits as well, and each goes through the same
//! door when its turn comes.

use super::engine::Assistant;
use super::shortcuts::{key, words_of};
use crate::t;

/// The steps of a shortcut, to be read: "mute, then open the mail".
pub(super) fn in_words(does: &str) -> String {
    does.split('\n').collect::<Vec<_>>().join(t!("taught.then"))
}

impl Assistant {
    /// It was taught or used just now, so "that should also mute" is about it.
    pub(super) fn was_about_these(&mut self, words: &str) {
        self.last_taught = Some((words.to_string(), 0));
    }

    /// "When I say story hour, also dim the screen" takes nothing away from
    /// what it did until now.
    pub(super) fn with_what_it_did(&self, words: String, does: String) -> (String, String) {
        let does_now = |words: &str| {
            let all = self.shortcuts();
            let one = all.into_iter().find(|one| key(words_of(one)) == key(words));
            one.map(|one| one.text)
        };
        let ends = words.strip_suffix(" also").unwrap_or(&words).to_string();
        let starts = does.strip_prefix("also ").unwrap_or(&does);
        if (&ends, starts) == (&words, &does) || does_now(&words).is_some() && ends != words {
            return (words, does);
        }
        match does_now(&ends) {
            Some(first) => (ends, [first.as_str(), starts].join("\n")),
            None => (words, starts.to_string()),
        }
    }
}
