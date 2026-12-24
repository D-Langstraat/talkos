//! The running conversation: what is kept, what is summed up, and the quiet
//! work done between questions.

use super::brain::Question;
use super::engine::{tokens, Assistant, Turn};
use super::reply::Reply;
use crate::core::ai_router::LlmChatMessage;
use crate::core::memory::ConversationMessage;
use crate::core::semantic_search::{database, meaning};
use crate::core::settings::AiMode;

/// Turns that stay word for word after a summary.
const KEEP_AFTER_SUMMARY: usize = 4;
/// A conversation shorter than this needs no summary.
const WORTH_SUMMING_UP: usize = 6;
/// Texts embedded per quiet moment, so a new question never waits long.
const EMBED_AT_A_TIME: usize = 4;

const SUMMARY_REQUEST: &str = "\
Write a summary of this conversation for your own memory, so you can pick it up \
later as a friend would. Keep names, dates, numbers and exact wording that matter. \
Use these headings and leave out any that have nothing in them:
People and relationships
Places and life
What matters to them
Topics and decisions
Technical details
Unresolved
Write only what was said. Do not add advice.";

impl Assistant {
    /// Keep one side of the conversation, in memory and on disk.
    pub(super) fn remember(&mut self, role: &'static str, text: &str, private: bool) {
        if let Some(id) = self.conversation {
            let saved = self
                .parts
                .memory
                .add_conversation_message(id, role, text, tokens(text));
            if let Err(e) = saved {
                self.log("WARN", &format!("message not saved: {e}"));
            }
        }
        self.turns.push(Turn {
            role,
            text: text.to_string(),
            private,
            stayed: self.brain.mode == AiMode::Local,
            sent: None,
            at: chrono::Utc::now().timestamp(),
        });
    }

    /// Pick up where the last run left off: the newest summary and everything
    /// said after it.
    pub(super) fn load_conversation(&mut self) {
        let messages: Vec<ConversationMessage> = self
            .conversation
            .and_then(|id| self.parts.memory.load_conversation_messages(id).ok())
            .unwrap_or_default();
        let start = messages
            .iter()
            .rposition(|m| m.role == "summary")
            .unwrap_or(0);
        self.turns = messages[start..]
            .iter()
            .map(|m| Turn {
                role: match m.role.as_str() {
                    "assistant" => "assistant",
                    "summary" => "summary",
                    _ => "user",
                },
                text: m.message.clone(),
                // Which of these held private material isn't stored, so all of
                // them stay on this computer.
                private: true,
                stayed: true,
                sent: None,
                at: seconds(&m.timestamp).unwrap_or_default(),
            })
            .collect();
    }

    pub(super) fn new_chat(&mut self) -> Reply {
        // The old conversation is summed up in a quiet moment, so this is
        // instant even on a slow computer.
        match self.parts.memory.archive_active_conversation() {
            Ok(id) => {
                self.conversation = Some(id);
                self.turns.clear();
                Reply::say(super::voice::fresh_start())
            }
            Err(e) => Reply::sorry(format!("I couldn't start a new chat: {e}.")),
        }
    }

    /// Do one piece of background work. Returns whether there may be more.
    /// Called when nobody is waiting for an answer.
    pub fn quiet_work(&mut self) -> bool {
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        if !self.settings.files.indexed_folders.is_empty() {
            if let Err(e) = self.update_files() {
                self.log("WARN", &format!("file index update failed: {e}"));
            }
        }
        self.index_own_code();
        self.embed_some() || self.sum_up_long_chat() || self.sum_up_old_chat()
    }

    fn embed_some(&mut self) -> bool {
        let Some(model) = self.parts.embedder.clone() else {
            return false;
        };
        let done = database::open_database()
            .map_err(|e| e.to_string())
            .and_then(|conn| meaning::catch_up(&conn, model.as_ref(), EMBED_AT_A_TIME));
        match done {
            Ok(count) => count == EMBED_AT_A_TIME,
            Err(e) => {
                // Usually the model isn't installed. Words still work.
                self.log("INFO", &format!("search by meaning is off: {e}"));
                self.parts.embedder = None;
                false
            }
        }
    }

    /// Sum up the current conversation before it outgrows the model.
    fn sum_up_long_chat(&mut self) -> bool {
        let size: usize = self
            .turns
            .iter()
            .map(|t| tokens(t.sent.as_ref().unwrap_or(&t.text)))
            .sum();
        let full = size * 2 > self.brain.prompt_budget();
        if !full || self.turns.len() <= KEEP_AFTER_SUMMARY {
            return false;
        }
        let transcript = transcript(self.turns.iter().map(|t| (t.role, t.text.as_str())));
        let Some(summary) = self.sum_up(&transcript) else {
            return false;
        };
        if let Some(id) = self.conversation {
            let _ = self.parts.memory.add_conversation_message(
                id,
                "summary",
                &summary,
                tokens(&summary),
            );
        }
        let mut kept = self.turns.split_off(self.turns.len() - KEEP_AFTER_SUMMARY);
        let at = self.turns.last().map_or(0, |turn| turn.at);
        self.turns = vec![Turn {
            at,
            role: "summary",
            text: summary,
            private: true,
            stayed: true,
            sent: None,
        }];
        self.turns.append(&mut kept);
        false
    }

    /// Sum up one finished conversation that has no summary yet.
    fn sum_up_old_chat(&mut self) -> bool {
        let Ok(ids) = self.parts.memory.conversation_ids() else {
            return false;
        };
        for id in ids
            .into_iter()
            .rev()
            .filter(|id| Some(*id) != self.conversation && !self.waits_behind_private(*id))
        {
            let Ok(messages) = self.parts.memory.load_conversation_messages(id) else {
                continue;
            };
            let done = messages.last().is_none_or(|m| m.role == "summary");
            if done || messages.len() < WORTH_SUMMING_UP {
                continue;
            }
            let transcript = transcript(
                messages
                    .iter()
                    .map(|m| (m.role.as_str(), m.message.as_str())),
            );
            return match self.sum_up(&transcript) {
                Some(summary) => self
                    .parts
                    .memory
                    .add_conversation_message(id, "summary", &summary, tokens(&summary))
                    .is_ok(),
                // No model right now: try again another time.
                None => false,
            };
        }
        false
    }

    /// Always on this computer: a summary holds everything that was said.
    fn sum_up(&mut self, transcript: &str) -> Option<String> {
        let room = self.brain.prompt_budget().saturating_sub(400) * 4;
        let skipped = transcript.chars().count().saturating_sub(room);
        let recent: String = transcript.chars().skip(skipped).collect();
        let question = Question {
            messages: vec![
                LlmChatMessage::new("system", SUMMARY_REQUEST),
                LlmChatMessage::new("user", recent),
            ],
            ..Question::default()
        };
        self.brain.ask_here(&question)
    }
}

/// When a stored message was said, in seconds since 1970.
pub(super) fn seconds(time: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|time| time.timestamp())
}

fn transcript<'a>(turns: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    turns
        .map(|(role, text)| format!("{role}: {text}\n"))
        .collect()
}
