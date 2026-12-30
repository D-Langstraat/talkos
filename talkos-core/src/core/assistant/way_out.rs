// ============================================================================
// File: talkos-core/src/core/assistant/way_out.rs
// Module: Way Out (help after a failed answer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What the model here couldn't do, and what would help.
//
// Every reason comes in one plain sentence, and with it the one way out that
// fits: a shorter text, more room, a smaller model, or a model in the cloud.
// What the model's own program said goes to the log and to nobody's eyes.
//
//   - How it fits in: brain.rs writes the sentence and notes the reason. The
//     engine sends every reply through `with_a_way_out`, which adds a button
//     or the words about the cloud.
//   - The cloud is only offered here. `same_again` runs when the person
//     takes up the offer.
// ============================================================================

use super::brain::Beyond;
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::settings::AiMode;
use crate::t;

impl Assistant {
    /// Adds what would help to an answer that isn't there, or that is only
    /// about a part of it. Any other reply comes back as it was.
    pub(super) fn with_a_way_out(&mut self, reply: Reply) -> Reply {
        // Takes the note out, so it counts for this reply only. A lock counts
        // as poisoned when a thread crashed while it held it. The text inside
        // is still good, so it is used anyway.
        let take = |slot: &std::sync::Mutex<Option<String>>| {
            slot.lock().unwrap_or_else(|e| e.into_inner()).take()
        };
        if let Some(raw) = take(&self.brain.said_wrong) {
            self.log("WARN", &format!("the model said: {raw}"));
        }
        let beyond = self
            .brain
            .beyond
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let in_part = std::mem::take(&mut self.read_in_part);
        // `&&` binds tighter than `||`. Left alone are a question, a good and
        // whole answer, and a failure that has nothing to do with the limits of
        // a model.
        if reply.asks || reply.ok && !in_part || beyond.is_none() && !in_part {
            return reply;
        }
        let reply = match beyond {
            Some(Beyond::TooLong) => reply,
            Some(Beyond::NoMemory) => {
                reply.choice(t!("way_out.what_uses_it"), "what is using my memory?")
            }
            _ => reply,
        };
        self.with_the_cloud_beside_it(reply, in_part)
    }

    /// Adds "... or use a cloud model for all of it" with a link to the reply.
    ///
    /// Never where someone turned that off, never when the cloud answers
    /// already, and never in a private chat, where each step to the cloud is
    /// theirs to think of. `in_part` is true when only a part was read.
    fn with_the_cloud_beside_it(&mut self, mut reply: Reply, in_part: bool) -> Reply {
        let there = self.brain.mode == AiMode::Cloud || self.brain.cloud_this_time;
        if !self.settings.cloud.offer_it || there || self.is_private() {
            return reply;
        }
        reply.text = reply.text.trim_end().to_string();
        reply.text.push(' ');
        reply.text.push_str(match in_part {
            true => t!("way_out.cloud_for_all_of_it"),
            false => t!("way_out.cloud_for_this"),
        });
        reply.link(t!("way_out.the_word"), "ask the cloud")
    }

    /// Asks the same question again, for the cloud, and returns the new answer.
    ///
    /// What was read for it is read for it once more. The caller has switched the
    /// brain to the cloud for this one question.
    pub(super) fn same_again(
        &mut self,
        session: &mut Session,
        question: &str,
        progress: OnProgress,
    ) -> Reply {
        // A chat, a private one or a deleted one began since: nothing to go
        // back to, because the question isn't in the chat either.
        let was_read = self.reads_for.as_deref() == Some(question) && self.knows(question);
        match self.has_tools() {
            // His own reader puts all of it in front of the one who answers.
            _ if was_read => self.as_settled(session, question, progress),
            true => self.straight_to_the_ai(session, question, progress),
            false => self.without_an_ai(session, question, progress),
        }
    }
}

// END OF FILE
