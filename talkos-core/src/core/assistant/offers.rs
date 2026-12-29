//! What a model offers in its own words, made real.
//!
//! "Want me to play it?" is a question, so the yes to it has to do that. An
//! offer that ends an answer becomes a request, as if the person had typed
//! it, with no more rights than that. One that is about nothing there is, or
//! nothing I can do, isn't made at all.
//!
//! And what an answer says about their own things has to be there: a name
//! that isn't in their music or their files is no name of theirs.

use super::engine::Assistant;

impl Assistant {
    /// The last thing I said, when it ended with a question.
    pub(super) fn asked_last(&self) -> bool {
        self.turns
            .iter()
            .rev()
            .find(|turn| turn.role == "assistant")
            .is_some_and(|turn| turn.text.trim_end().ends_with('?'))
    }
}
