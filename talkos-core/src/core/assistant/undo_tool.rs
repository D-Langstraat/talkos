// ============================================================================
// File: talkos-core/src/core/assistant/undo_tool.rs
// Module: Undo (the folder for taking things back)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Undo that": takes back the last thing that was changed, or the newest change
// to what the AI names.
//
//   - Who does it: put_back() in engine.rs, the same as for the button "Undo".
//     It looks at each step whether it worked.
//   - Nothing else in between: when something else happened since, or it is a
//     while ago, put_back() says what it would take back and asks.
//   - A name like "text size" is compared with what the changes were about. One
//     that fits nothing takes nothing back.
// ============================================================================

use super::blanks::{self, text, Did, Takes};
use super::engine::{Assistant, Session};
use super::intent::Intent;
use super::schedule::{content_words, same};
use super::understand::exactly;
use super::with_tools::Ran;
use crate::core::undo::PutBack;
use crate::t;
use serde_json::Value;

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let what = Takes::Words(|| t!("folders.undo_what"));
    blanks::inputs(&[("what", what)], &[])
}

/// Whether an order in words takes the last thing back, or one by its name. To
/// take everything back has no blank here.
pub(super) fn is_its(order: &str) -> bool {
    matches!(
        exactly(order),
        Some(Intent::PutBack(PutBack::Last | PutBack::About(_)))
    )
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "undo".
    pub(super) fn in_undo(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.undo_by_blanks(session, input))
    }

    fn undo_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let what = text(input, "what").unwrap_or_default();
        let low = what.to_lowercase();
        let the_last = [
            "",
            "that",
            "it",
            "this",
            "last",
            "the last thing",
            "last thing",
            "empty",
        ];
        let order = ["undo ", if what.is_empty() { "that" } else { &what }].concat();
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        if the_last.contains(&low.as_str()) {
            // A plan that was just made is taken off, like "undo that" does it.
            let planned = session.just_planned.take();
            let plan = planned.and_then(|id| self.parts.todos.get(id));
            if let Some(plan) = plan.filter(|plan| plan.state.is_open()) {
                let which = super::schedule::Which::Number(plan.id);
                let reply = self.cancel_plans(&which);
                return self.hands_on(session, reply);
            }
            let reply = self.put_back(session, &PutBack::Last);
            return self.hands_on(session, reply);
        }
        let all = self.parts.undo.all();
        let open = all.iter().rev().filter(|change| !change.undone);
        let wanted = content_words(&what);
        let is_it = |about: &str| {
            let words = content_words(about);
            !wanted.is_empty() && wanted.iter().all(|w| words.iter().any(|a| same(a, w)))
        };
        let found = open
            .clone()
            .find(|change| is_it(&change.about) || is_it(&change.asked));
        match found.map(|change| change.about.clone()) {
            Some(about) => {
                let reply = self.put_back_about(&about);
                self.hands_on(session, reply)
            }
            None => {
                let mut names: Vec<String> = Vec::new();
                for change in open {
                    if !names.contains(&change.about) {
                        names.push(change.about.clone());
                    }
                }
                Err(blanks::not_there(&what, &names))
            }
        }
    }
}

// END OF FILE
