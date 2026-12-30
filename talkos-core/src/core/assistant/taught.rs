// ============================================================================
// File: talkos-core/src/core/assistant/taught.rs
// Module: Teaching Goes On (changing shortcuts in passing)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lets people add to, change and shorten what words of theirs stand for, in
// passing: "when I say story hour, also dim the screen", "story hour shouldn't
// mute anything anymore", "and open the curtains first".
//
//   - How it is kept: a shortcut holds its steps one below the other, one on
//     each line.
//   - Changing it: a model writes the whole list anew each time, because only
//     the whole sentence says what stays.
//   - Running it: each step is read like something they typed. So all that he
//     can do can be a step, his own look and habits as well, and each goes
//     through the same door when its turn comes.
//   - How it fits in: shortcuts.rs keeps the shortcuts and calls the helpers
//     that are here.
// ============================================================================

use super::engine::Assistant;
use super::shortcuts::{key, words_of};
use crate::t;

/// Returns the steps of a shortcut in one line, to be read: "mute, then open
/// the mail". `does` has one step on each line.
pub(super) fn in_words(does: &str) -> String {
    does.split('\n').collect::<Vec<_>>().join(t!("taught.then"))
}

impl Assistant {
    /// Remembers that this shortcut was taught or used just now, so that "that
    /// should also mute" is about it. The number counts the messages since.
    pub(super) fn was_about_these(&mut self, words: &str) {
        self.last_taught = Some((words.to_string(), 0));
    }

    /// Handles "also" in what someone teaches, and returns the words and the
    /// steps to keep.
    ///
    /// "When I say story hour, also dim the screen" takes nothing away from
    /// what it did until now, so the new step goes below the old ones. The
    /// "also" can end up in `words` or in `does`, depending on where the
    /// sentence was split.
    pub(super) fn with_what_it_did(&self, words: String, does: String) -> (String, String) {
        let does_now = |words: &str| {
            let all = self.shortcuts();
            let one = all.into_iter().find(|one| key(words_of(one)) == key(words));
            one.map(|one| one.text)
        };
        let ends = words.strip_suffix(" also").unwrap_or(&words).to_string();
        let starts = does.strip_prefix("also ").unwrap_or(&does);
        // Nothing to do without an "also", and when a shortcut's own name ends
        // in it.
        if (&ends, starts) == (&words, &does) || does_now(&words).is_some() && ends != words {
            return (words, does);
        }
        match does_now(&ends) {
            Some(first) => (ends, [first.as_str(), starts].join("\n")),
            None => (words, starts.to_string()),
        }
    }
}

// END OF FILE
