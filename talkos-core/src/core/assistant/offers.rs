// ============================================================================
// File: talkos-core/src/core/assistant/offers.rs
// Module: Offers (what Paco asked last)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells whether the last thing that Paco said ended with a question.
//
//   - Why: "Want me to play it?" is a question, so a yes to it is meant for
//     that. When there is no button for the yes, the engine asks here and
//     then answers with a question of what it should be.
//   - Making an offer into a request does not happen in this file.
// ============================================================================

use super::engine::Assistant;

impl Assistant {
    /// Whether the last thing that Paco said in this chat ended with a question
    /// mark. False when nothing was said yet.
    pub(super) fn asked_last(&self) -> bool {
        self.turns
            .iter()
            .rev()
            .find(|turn| turn.role == "assistant")
            .is_some_and(|turn| turn.text.trim_end().ends_with('?'))
    }
}

// END OF FILE
