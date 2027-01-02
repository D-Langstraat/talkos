// ============================================================================
// File: talkos-core/src/core/assistant/thinking.rs
// Module: How long the model on this computer thinks
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A model can answer right away or think it through first. Thinking makes some
// answers better and all of them slower, so it is the person's choice:
//
//   - Low: it answers right away.
//   - High: it thinks first. Nobody sees the thoughts, and they are gone once
//     the answer is there.
//
// The choice is a row in the menu and works by asking. "Think harder about
// this" is for one question: whoever answers calls a tool, and only that answer
// gets the time.
//
// A model in the cloud decides by itself how long it thinks. Nothing here
// changes that.
// ============================================================================

use super::engine::{Assistant, Session};
use super::reply::Reply;
use super::with_tools::{Found, Ran};
use crate::core::settings::Thinking;
use crate::t;
use serde_json::Value;

/// What the two buttons in the menu say to Paco.
pub(super) const LOW: &str = "set thinking to low";
pub(super) const HIGH: &str = "set thinking to high";

/// The tool for one question that needs more thought.
pub(super) const LONGER: &str = "think_longer";

/// Reads the order of the menu, with or without a "please". Other ways to say
/// it are for the model, which finds this order in the list of what Paco can do.
pub(super) fn understand(text: &str) -> Option<Thinking> {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let bare = low
        .trim_start_matches("please ")
        .trim_end_matches(" please");
    match bare {
        LOW => Some(Thinking::Low),
        HIGH => Some(Thinking::High),
        _ => None,
    }
}

impl Assistant {
    /// Keeps the choice for all questions from now on, and says what it means.
    pub(super) fn set_thinking(&mut self, how: Thinking) -> Reply {
        let mut settings = self.settings.clone();
        settings.ai.thinking = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.brain.thinking = how;
        Reply::say(match how {
            Thinking::Low => t!("thinking.is_low"),
            Thinking::High => t!("thinking.is_high"),
        })
    }

    /// The tool. From here on the model thinks, until this answer is there.
    pub(super) fn think_longer(&mut self, _: &mut Session, _: &Value) -> Ran {
        self.brain.thinks_this_time = true;
        Ok(Found::facts(t!("thinking.take_your_time")))
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_order_itself_is_read_here() {
        assert_eq!(understand("Set thinking to high."), Some(Thinking::High));
        assert_eq!(
            understand("please set thinking to low"),
            Some(Thinking::Low)
        );
        for other in [
            "think",
            "i think high prices are bad",
            "set the volume to high",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }
}

// END OF FILE
