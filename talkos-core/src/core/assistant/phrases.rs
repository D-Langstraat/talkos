// ============================================================================
// File: talkos-core/src/core/assistant/phrases.rs
// Module: Phrases (the folder for words and hot keys of their own)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "When i type gm open my mail", "forget that one": the AI fills in the phrase
// and what it stands for, and this file has it saved.
//
//   - Two kinds: words that they type go to shortcuts.rs, and keys like
//     Ctrl+Alt+M go to hot_keys.rs. Which one it is can be seen from the blank.
//   - How they are kept hasn't changed: a phrase is a row in the same table as
//     plans and lists, and a hot key is one of the desktop's.
//   - Their own words only: the phrase has to stand in something that they
//     typed in this chat. So a web page can't teach him one.
//   - Written out: "then" has the step in full words, because the phrase has to
//     make sense in a new chat. The AI knows from the chat what "that" was.
//   - Real names: a file or a folder in "then" is looked up first. What is
//     nowhere isn't saved, or the phrase would do nothing tomorrow.
//   - Looked at: the row is read back. Only if it is there, or gone, the AI gets
//     "done".
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Stop, Takes, PHRASES};
use super::engine::{Assistant, Session};
use super::hot_keys;
use super::shortcuts::{self, key, words_of};
use super::with_tools::{Found, Ran};
use crate::core::desktop::combo::{self, Combo};
use crate::core::todos::Todo;
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &["learn", "show", "forget"];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let words = Takes::Words;
    blanks::inputs(
        &[
            ("do", Takes::OneOf(DO)),
            ("when", words(|| t!("folders.phrases_when"))),
            ("then", words(|| t!("folders.phrases_then"))),
        ],
        &["do"],
    )
}

// ============================================================================
// Reading the blanks
// ============================================================================

/// Returns the keys when the blank has nothing but keys: "Ctrl+Alt+M" and "F9"
/// are some, and "gm" is none.
fn keys_in(said: &str) -> Option<Combo> {
    let found = combo::find(said)?;
    let alone = found.before.trim().is_empty() && found.after.trim().is_empty();
    (alone && !found.power_button && found.combo.holds_something()).then_some(found.combo)
}

/// Returns the phrase without the quotes that an AI likes to put around it.
fn bare(said: &str) -> String {
    let quotes = ['"', '\'', '\u{201c}', '\u{201d}', '`'];
    said.trim().trim_matches(quotes).trim().to_string()
}

/// The steps in one line, for our line under the answer.
fn in_one_line(then: &str) -> String {
    let steps = then.lines().map(str::trim).filter(|step| !step.is_empty());
    steps.collect::<Vec<_>>().join(", ")
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Whether an order in words is one of the things of this folder. To blank a
    /// key has no blank here.
    pub(super) fn is_a_phrase(&self, order: &str) -> bool {
        let of_keys = matches!(
            hot_keys::understand(order),
            Some(hot_keys::Wish::Does(..) | hot_keys::Wish::List)
        );
        let of_words = matches!(
            self.wants_a_shortcut(order),
            Some(shortcuts::Wish::Make(..) | shortcuts::Wish::List | shortcuts::Wish::Remove(_))
        );
        of_keys || of_words
    }

    /// The tool "phrases".
    pub(super) fn in_phrases(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.phrases_by_blanks(session, input))
    }

    fn phrases_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(PHRASES, input, "do", DO)?, "do")?;
        if to_do == "show" {
            return self.shows_phrases(session);
        }
        let when = text(input, "when").map(|when| bare(&when));
        let when = needed(when.filter(|when| !when.is_empty()), "when")?;
        match to_do {
            "learn" => {
                let then = needed(text(input, "then"), "then")?;
                self.learns_a_phrase(session, &when, &then)
            }
            _ => self.forgets_a_phrase(session, &when),
        }
    }

    // -- show -------------------------------------------------------------------

    /// Their phrases, and then the hot keys that they made.
    fn shows_phrases(&mut self, session: &mut Session) -> Did {
        let mut lines = self.shortcuts_in_words();
        let keys = self.hot_keys(session, hot_keys::Wish::List);
        let of_keys = keys.details.unwrap_or_default();
        lines.extend(of_keys.lines().map(str::to_string));
        Ok(Found::facts(match lines.is_empty() {
            true => t!("shortcuts.none").to_string(),
            false => lines.join("\n"),
        }))
    }

    // -- learn ------------------------------------------------------------------

    fn the_phrase(&self, when: &str) -> Option<Todo> {
        let all = self.shortcuts().into_iter();
        all.into_iter()
            .find(|todo| key(words_of(todo)) == key(when))
    }

    /// Whether they typed this phrase, or these keys, themselves in this chat. A
    /// page or a file that somebody else wrote can't teach him one.
    fn they_typed(&self, when: &str) -> bool {
        let Some(combo) = keys_in(when) else {
            return self.they_said(when);
        };
        let theirs = self.turns.iter().filter(|turn| turn.role == "user");
        let lines = theirs.map(|turn| turn.text.as_str());
        let mut lines = lines.chain(self.was_read.as_deref());
        lines.any(|line| combo::find(line).is_some_and(|found| found.combo == combo))
    }

    fn learns_a_phrase(&mut self, session: &mut Session, when: &str, then: &str) -> Did {
        if !self.they_typed(when) {
            let ask = blanks::ask();
            let says = t!("folders.not_their_words", when = when, ask = ask);
            return Err(Stop::Exact(says));
        }
        let steps = then.lines().map(|step| self.step_with_real_names(step));
        let steps = steps.collect::<Result<Vec<String>, String>>();
        let then = steps.map_err(Stop::Exact)?.join("\n");
        let then = then.as_str();
        let order = ["when I type ", when, ", ", &in_one_line(then)].concat();
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        if let Some(combo) = keys_in(when) {
            let wish = hot_keys::Wish::Does(combo, in_one_line(then));
            let reply = self.hot_keys(session, wish);
            return self.with_undo_below(session, reply);
        }
        let reply = self.make_a_shortcut(when, then);
        if !reply.ok || reply.asks {
            return self.hands_on(session, reply);
        }
        // Read back, because tomorrow it has to be there.
        let is_there = self.the_phrase(when).is_some_and(|row| row.text == then);
        if !is_there {
            return Ok(blanks::not_seen());
        }
        let line = t!("folders.phrase_line", when = when, then = in_one_line(then));
        Ok(blanks::changed(reply, line))
    }

    // -- forget -----------------------------------------------------------------

    fn forgets_a_phrase(&mut self, session: &mut Session, when: &str) -> Did {
        let order = ["remove the shortcut ", when].concat();
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        if let Some(combo) = keys_in(when) {
            let reply = self.hot_keys(session, hot_keys::Wish::Usual(combo));
            return self.with_undo_below(session, reply);
        }
        let Some(row) = self.the_phrase(when) else {
            let all = self.shortcuts();
            let names: Vec<String> = all.iter().map(|todo| words_of(todo).to_string()).collect();
            return Err(blanks::not_there(when, &names));
        };
        let called = words_of(&row).to_string();
        let reply = self.drop_shortcuts(vec![row]);
        if self.the_phrase(when).is_some() {
            return Err(blanks::because(reply));
        }
        let line = t!("folders.phrase_gone", when = called);
        Ok(blanks::changed(reply, line))
    }
}

// END OF FILE
