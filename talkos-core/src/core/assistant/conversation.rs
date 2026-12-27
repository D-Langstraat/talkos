//! The running conversation: what is kept, what is summed up, and the quiet
//! work done between questions.

use std::time::{Duration, Instant};

use super::brain::Question;
use super::engine::{confirmation, is_housekeeping, tokens, Assistant, Turn};
use super::reply::Reply;
use super::said_at::Things;
use crate::core::ai_router::LlmChatMessage;
use crate::core::chat_name::{self, NamedBy};
use crate::core::exec::runner::stopping;
use crate::core::memory::ConversationMessage;
use crate::core::semantic_search::{database, meaning};
use crate::core::settings::AiMode;
use crate::core::text::shorten;
use crate::t;

/// Turns that stay word for word after a summary.
const KEEP_AFTER_SUMMARY: usize = 4;
/// A conversation shorter than this needs no summary.
const WORTH_SUMMING_UP: usize = 6;
/// Texts embedded per quiet moment, so a new question never waits long.
const EMBED_AT_A_TIME: usize = 4;

/// Fewer messages than this keep the first guess as their name.
const WORTH_A_NAME: i64 = 6;

const NAME_REQUEST: &str = "\
Below is what someone asked for in one chat, in order. Give the chat a name for a list, like a \
label on a folder: two to five words that say what most of it was about, in their own words. \
Answer with the name only.";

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
    /// Says which message it became, when it was written down.
    pub(super) fn remember(
        &mut self,
        role: &'static str,
        text: &str,
        private: bool,
    ) -> Option<i64> {
        let mut message = None;
        if let Some(id) = self.conversation {
            let saved = self
                .parts
                .memory
                .add_conversation_message(id, role, text, tokens(text));
            match saved {
                Ok(id) => message = Some(id),
                Err(e) => self.log("WARN", &format!("message not saved: {e}")),
            }
        }
        self.turns.push(Turn {
            role,
            text: text.to_string(),
            private,
            stayed: self.brain.mode == AiMode::Local,
            sent: None,
            at: chrono::Utc::now().timestamp(),
            cloud: None,
            things: Things::default(),
        });
        message
    }

    /// What was shown with the last answer stays with it.
    pub(super) fn it_showed(&mut self, message: Option<i64>, reply: &Reply) {
        let things = Things::of(reply);
        let Some(turn) = self.turns.last_mut().filter(|_| !things.is_empty()) else {
            return;
        };
        turn.things = things.clone();
        let kept = serde_json::to_string(&things).unwrap_or_default();
        if let Some(id) = message {
            if let Err(e) = self.parts.memory.showed(id, &kept) {
                self.log("WARN", &format!("what was shown isn't kept: {e}"));
            }
        }
    }

    /// The last answer is from the cloud, and stays marked as that.
    pub(super) fn it_was_the_cloud(&mut self, message: Option<i64>, model: &str) {
        let Some(turn) = self.turns.last_mut() else {
            return;
        };
        turn.cloud = Some(model.to_string());
        if let Some(id) = message {
            if let Err(e) = self.parts.memory.came_from_the_cloud(id, model) {
                self.log("WARN", &format!("not marked as from the cloud: {e}"));
            }
        }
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
                cloud: m.cloud.clone(),
                things: super::chats::things_in(m),
            })
            .collect();
    }

    pub(super) fn new_chat(&mut self) -> Reply {
        // The old conversation is summed up in a quiet moment, so this is
        // instant even on a slow computer.
        self.forget_if_nothing_was_said();
        match self.parts.memory.archive_active_conversation() {
            Ok(id) => {
                self.conversation = Some(id);
                self.turns.clear();
                Reply::say(super::voice::fresh_start())
            }
            Err(e) => Reply::sorry(t!("conversation.i_couldnt_start_a_new_chat", e = e)),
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
        if let Err(e) = self.parts.system.look_now_and_then() {
            self.log(
                "WARN",
                &format!("the record of the system can't be kept: {e}"),
            );
        }
        self.look_after_settings();
        self.tidy_after_firefox();
        self.look_for_trouble();
        if crate::core::exec::runner::gives_way() {
            return true;
        }
        self.no_button_for_a_name();
        // A name takes a moment and is seen at once. The rest can take a while.
        self.name_a_chat() || self.embed_some() || self.sum_up_long_chat() || self.sum_up_old_chat()
    }

    fn embed_some(&mut self) -> bool {
        const TRY_AGAIN_AFTER: Duration = Duration::from_secs(300);
        let Some(model) = self.parts.embedder.clone() else {
            return false;
        };
        let lately = |(at, _): &(Instant, String)| at.elapsed() < TRY_AGAIN_AFTER;
        if self.no_meaning.as_ref().is_some_and(lately) {
            return false;
        }
        let done = database::open_database()
            .map_err(|e| e.to_string())
            .and_then(|conn| meaning::catch_up(&conn, model.as_ref(), EMBED_AT_A_TIME));
        match done {
            Ok(count) => {
                self.no_meaning = None;
                count == EMBED_AT_A_TIME
            }
            Err(e) => {
                // Usually the model isn't installed, and it may be there later.
                // Words still work.
                if self.no_meaning.is_none() {
                    self.log("INFO", &format!("search by meaning is off: {e}"));
                }
                self.no_meaning = Some((Instant::now(), e));
                false
            }
        }
    }

    /// Chats from before buttons stayed out of them are called "show my chats"
    /// or "window options", two or three at a time. They get the first thing
    /// that was really said, and from there the model takes over.
    fn no_button_for_a_name(&mut self) {
        const BEFORE: &str = "Only buttons";
        if std::mem::replace(&mut self.looked_for_buttons, true) {
            return;
        }
        let chats = self.parts.memory.list_conversations(usize::MAX >> 1);
        for chat in chats.unwrap_or_default() {
            let title = chat.title.as_deref().unwrap_or_default();
            if !(is_housekeeping(title) || title == BEFORE) || self.waits_behind_private(chat.id) {
                continue;
            }
            let said = self.said_in(chat.id);
            let better = said
                .iter()
                .filter(|said| !is_housekeeping(said))
                .find_map(|said| chat_name::guess(said));
            let better = better.unwrap_or_else(|| named_by_its_buttons(&said));
            if let Err(e) = self.parts.memory.guess_again(chat.id, &better) {
                self.log("WARN", &format!("chat not named: {e}"));
            }
        }
    }

    fn said_in(&self, chat: i64) -> Vec<String> {
        let messages = self.parts.memory.load_conversation_messages(chat);
        let messages = messages.unwrap_or_default().into_iter();
        messages
            .filter(|m| m.role == "user")
            .map(|m| m.message)
            .collect()
    }

    /// A chat in which nothing was asked and only the window was moved, is
    /// nothing that anyone looks for later.
    fn forget_if_nothing_was_said(&mut self) {
        let Some(chat) = self.conversation.filter(|_| !self.is_private()) else {
            return;
        };
        let said = self.said_in(chat);
        let nothing = |said: &String| is_housekeeping(said) || confirmation(said).is_some();
        let named = self.parts.memory.chat_named(chat).ok().flatten();
        if said.is_empty() || !said.iter().all(nothing) || named.is_some() {
            return;
        }
        if let Err(e) = self.parts.memory.delete_conversations(&[chat]) {
            self.log("WARN", &format!("an empty chat stays: {e}"));
        }
    }

    /// Let the model here call one chat after what it was about. Newest first,
    /// because those are on top of the list.
    fn name_a_chat(&mut self) -> bool {
        const LISTED: usize = 40;
        let chats = self.parts.memory.list_conversations(LISTED);
        for chat in chats.unwrap_or_default() {
            let named = self.parts.memory.chat_named(chat.id).unwrap_or_default();
            let enough = match named {
                Some((by, _)) if by == "user" => false,
                // It may have gone somewhere else since.
                Some((_, said)) => chat.message_count >= said * 4,
                None => chat.message_count >= WORTH_A_NAME,
            };
            if !enough || self.no_name_for.contains(&chat.id) || self.waits_behind_private(chat.id)
            {
                continue;
            }
            // Once. A chat without a topic doesn't get one by asking again.
            self.no_name_for.insert(chat.id);
            let messages = self.parts.memory.load_conversation_messages(chat.id);
            let said: Vec<String> = messages
                .unwrap_or_default()
                .iter()
                .filter(|m| m.role == "user" && !is_housekeeping(&m.message))
                .filter_map(|m| chat_name::guess(&m.message))
                .collect();
            let Some(name) = self.name_for(&said) else {
                if stopping() {
                    self.no_name_for.remove(&chat.id);
                }
                return true;
            };
            let kept = self.parts.memory.name_chat(chat.id, &name, NamedBy::Model);
            if let Err(e) = kept {
                self.log("WARN", &format!("chat not named: {e}"));
            }
            self.no_name_for.remove(&chat.id);
            return true;
        }
        false
    }

    /// Always on this computer, like a summary.
    fn name_for(&mut self, said: &[String]) -> Option<String> {
        let lines: Vec<&str> = said.iter().take(30).map(String::as_str).collect();
        if lines.len() < 2 {
            return None;
        }
        let question = Question {
            messages: vec![
                LlmChatMessage::new("system", NAME_REQUEST),
                LlmChatMessage::new("user", lines.join("\n")),
            ],
            max_tokens: Some(20),
            ..Question::default()
        };
        let name = chat_name::tidy(&self.brain.ask_here(&question)?)?;
        // Only from what was said, and nothing long.
        let all = lines.join(" ").to_lowercase();
        let theirs = name.to_lowercase().split_whitespace().any(|word| {
            let stem: String = word
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(4)
                .collect();
            stem.len() == 4 && all.contains(&stem)
        });
        (theirs && name.split_whitespace().count() <= 7).then_some(name)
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
            cloud: None,
            things: Things::default(),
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
/// "Move to the left, show my chats": what was pressed is what it was about.
fn named_by_its_buttons(said: &[String]) -> String {
    let mut pressed: Vec<&str> = Vec::new();
    for one in said {
        let one = one.trim();
        if !one.is_empty() && !pressed.contains(&one) {
            pressed.push(one);
        }
    }
    let all = shorten(
        &pressed
            .iter()
            .take(2)
            .copied()
            .collect::<Vec<_>>()
            .join(", "),
        48,
    );
    let mut letters = all.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => t!("conversation.only_looked_around").to_string(),
    }
}
