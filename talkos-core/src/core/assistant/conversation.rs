// ============================================================================
// File: talkos-core/src/core/assistant/conversation.rs
// Module: Conversation (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Looks after the running conversation: what is kept, what is summed up, and
// the quiet work done between questions.
//
//   - Quiet work: naming chats, summaries, search and the record of the
//     system are done while nobody waits for an answer. The service calls
//     for one small piece at a time, so a new question never waits long.
//   - Privacy: names and summaries are always made by the model on this
//     computer, never by the cloud, because they need a whole chat.
//   - Marks: each message is kept with whether it goes along to the cloud,
//     so that a restart doesn't change that.
//   - Limits: without a model here, chats keep their first words as a name
//     and get no summary.
// ============================================================================

use super::brain::{Carries, Question};
use super::engine::{confirmation, is_housekeeping, tokens, Assistant, Turn};
use super::in_manuals::Manuals;
use super::old_talk::SEARCH;
use super::reply::Reply;
use super::said_at::Things;
use crate::core::ai_router::LlmChatMessage;
use crate::core::chat_name::{self, NamedBy};
use crate::core::exec::runner::stopping;
use crate::core::memory::ConversationMessage;
use crate::core::semantic_search::{database, meaning, meaning::Embedder};
use crate::core::text::shorten;
use crate::t;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Turns that stay word for word after a summary.
const KEEP_AFTER_SUMMARY: usize = 4;
/// A conversation shorter than this needs no summary.
const WORTH_SUMMING_UP: usize = 6;
/// Texts embedded per quiet moment, so a new question never waits long.
const EMBED_AT_A_TIME: usize = 4;
/// Vectors from an older version that are made shorter per quiet moment.
const PACK_AT_A_TIME: usize = 200;

// ============================================================================
// Public API: Quiet Work Without the Assistant
// ============================================================================

/// What background work comes to next.
pub enum Quiet {
    /// Read what was said for what it means, with this. It can take minutes on
    /// a slow computer, and needs nothing of him.
    Meaning(Arc<dyn Embedder>),
    /// Done for now, and whether there may be more.
    More(bool),
}

/// Reads a few more texts for what they mean, with `model`. Returns how many,
/// where EMBED_AT_A_TIME means that there may be more to do.
///
/// It opens the database itself and doesn't need the assistant, so questions
/// can be answered while it runs.
pub fn read_meaning(model: &dyn Embedder) -> Result<usize, String> {
    let conn = database::open_database().map_err(|e| e.to_string())?;
    let smaller = database::pack_some(&conn, PACK_AT_A_TIME).unwrap_or(false);
    let read = meaning::catch_up(&conn, model, EMBED_AT_A_TIME)?;
    // Their own things first, and then the manuals.
    let goes_on = read < EMBED_AT_A_TIME && Manuals::usual().read_on(Some(model))?;
    Ok(if goes_on || smaller {
        EMBED_AT_A_TIME
    } else {
        read
    })
}

/// Fewer messages than this keep the first guess as their name.
const WORTH_A_NAME: i64 = 6;

/// What the model is asked for a name. The chat itself follows in a message of
/// its own.
const NAME_REQUEST: &str = "\
Below is what someone asked for in one chat, in order. Give the chat a name for a list, like a \
label on a folder: two to five words that say what most of it was about, in their own words. \
Answer with the name only.";

/// What the model is asked for a summary.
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

// ============================================================================
// Integration Points: Keeping What Is Said
// ============================================================================

impl Assistant {
    /// Keeps one side of the conversation, in memory and on disk.
    ///
    /// `role` is "user" or "assistant". `private` says that `text` holds something
    /// read from the user's files, logs or chats. Returns which message it became,
    /// or None if it was not written down.
    pub(super) fn remember(
        &mut self,
        role: &'static str,
        text: &str,
        private: bool,
    ) -> Option<i64> {
        let mut message = None;
        let things = Things {
            pictures: match role {
                "user" => std::mem::take(&mut self.brought),
                _ => Vec::new(),
            },
            goes: !private && self.this_chat_goes_along(),
            ..Things::default()
        };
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
            // Until the cloud has read it itself, or it is the one that this
            // chat is with.
            stayed: !self.this_chat_goes_along(),
            sent: None,
            at: chrono::Utc::now().timestamp(),
            cloud: None,
            things: things.clone(),
            looked_at: Vec::new(),
            message,
            as_read: None,
            stays_here: Default::default(),
        });
        if let (Some(id), false) = (message, things.is_empty()) {
            let kept = serde_json::to_string(&things).unwrap_or_default();
            if let Err(e) = self.parts.memory.showed(id, &kept) {
                self.log("WARN", &format!("the pictures aren't kept with it: {e}"));
            }
        }
        message
    }

    /// Keeps what was shown with the last answer together with it, such as pictures
    /// and buttons. `message` is the answer on disk, if it was written down.
    pub(super) fn it_showed(&mut self, message: Option<i64>, reply: &Reply) {
        let goes = self.turns.last().is_some_and(|turn| turn.things.goes);
        let things = Things {
            goes,
            ..Things::of(reply)
        };
        let Some(turn) = self.turns.last_mut().filter(|_| !things.is_empty()) else {
            return;
        };
        turn.things = things.clone();
        // A piece of an older chat isn't written down a second time. It would
        // still be there when that chat is deleted.
        let mut things = things;
        for one in things.used.iter_mut().filter(|one| one.name == SEARCH) {
            one.result = t!("tools.let_go_of_talk").to_string();
        }
        let kept = serde_json::to_string(&things).unwrap_or_default();
        if let Some(id) = message {
            if let Err(e) = self.parts.memory.showed(id, &kept) {
                self.log("WARN", &format!("what was shown isn't kept: {e}"));
            }
        }
    }

    /// Keeps which button of an answer they took. `label` is what stood on it. If
    /// no recent answer had that button, nothing happens.
    pub(super) fn they_took(&mut self, label: &str) {
        /// They may have asked how far it is in between.
        const BACK: usize = 6;
        let mut last = self.turns.iter_mut().rev().take(BACK);
        let Some(turn) = last.find(|turn| turn.things.offered.iter().any(|one| one == label))
        else {
            return;
        };
        turn.things.picked = Some(label.to_string());
        let kept = serde_json::to_string(&turn.things).unwrap_or_default();
        let Some(id) = turn.message else {
            return;
        };
        if let Err(e) = self.parts.memory.showed(id, &kept) {
            self.log("WARN", &format!("what they took isn't kept: {e}"));
        }
    }

    /// Keeps a question that was asked while something ran, like "how far is it?",
    /// and what he said to that. Only if the request that runs is kept as well.
    pub fn said_aside(&mut self, asked: &str, reply: &Reply) {
        if !self.kept_request {
            return;
        }
        self.remember("user", asked, true);
        let message = self.remember("assistant", &reply.text, true);
        self.it_showed(message, reply);
    }

    /// Marks the last answer as one from the cloud, from the model called `model`.
    ///
    /// It also marks which messages the cloud has read by now, so that they don't
    /// count as staying here any more.
    pub(super) fn it_was_the_cloud(&mut self, message: Option<i64>, model: &str) {
        let Some(turn) = self.turns.last_mut() else {
            return;
        };
        turn.cloud = Some(model.to_string());
        // With something of theirs in it, one yes was for one question.
        // Said yes to, it has read what led to it as well.
        let read = match self.brain.said_yes {
            true => 4,
            false => 2,
        };
        if self.brain.nothing_went_along || self.brain.said_yes {
            for turn in self.turns.iter_mut().rev().take(read) {
                turn.stayed = false;
            }
        }
        if let Some(id) = message {
            if let Err(e) = self.parts.memory.came_from_the_cloud(id, model) {
                self.log("WARN", &format!("not marked as from the cloud: {e}"));
            }
        }
    }

    /// Picks up where the last run left off: loads the newest summary and
    /// everything said after it.
    pub(super) fn load_conversation(&mut self) {
        // What lay in one chat is none of the other's business.
        self.dropped = None;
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
                // What isn't marked as going along may hold private material.
                private: !super::chats::things_in(m).goes,
                stayed: !super::chats::things_in(m).goes,
                sent: None,
                at: seconds(&m.timestamp).unwrap_or_default(),
                cloud: m.cloud.clone(),
                things: super::chats::things_in(m),
                looked_at: Vec::new(),
                message: Some(m.id),
                as_read: None,
                stays_here: Default::default(),
            })
            .collect();
    }

    /// Closes this chat, starts a new one and returns the greeting. A chat in
    /// which nothing was said is deleted.
    pub(super) fn new_chat(&mut self) -> Reply {
        // The old conversation is summed up in a quiet moment, so this is
        // instant even on a slow computer.
        self.forget_if_nothing_was_said();
        match self.parts.memory.archive_active_conversation() {
            Ok(id) => {
                self.conversation = Some(id);
                self.turns.clear();
                self.dropped = None;
                self.get_ready_again();
                Reply::say(super::voice::fresh_start())
            }
            Err(e) => Reply::sorry(t!("conversation.i_couldnt_start_a_new_chat", e = e)),
        }
    }

    // ============================================================================
    // Integration Points: Quiet Work
    // ============================================================================

    /// Does one piece of background work and returns whether there may be more.
    /// Called when nobody is waiting for an answer.
    pub fn quiet_work(&mut self) -> bool {
        match self.begin_quiet_work() {
            Quiet::Meaning(model) => {
                let read = read_meaning(model.as_ref());
                self.end_quiet_work(read)
            }
            Quiet::More(more) => more,
        }
    }

    /// Does the part of the quiet work that needs him.
    ///
    /// What takes long and doesn't need him is handed back as `Quiet::Meaning`, so
    /// that whoever asks something meanwhile gets an answer.
    pub fn begin_quiet_work(&mut self) -> Quiet {
        use crate::core::exec::runner::gives_way;
        self.look_after_what_he_keeps();
        if gives_way() {
            return Quiet::More(true);
        }
        self.no_button_for_a_name();
        // A name takes a moment and is seen at once. The rest can take a while.
        if self.name_a_chat() || gives_way() {
            return Quiet::More(true);
        }
        match self.reads_meaning() {
            Some(model) => {
                self.search.get_ready(model.model());
                Quiet::Meaning(model)
            }
            None => Quiet::More(self.sum_up_long_chat() || self.sum_up_old_chat()),
        }
    }

    /// Takes in what came of [`read_meaning`] and does the rest. Returns whether
    /// there may be more to do.
    pub fn end_quiet_work(&mut self, read: Result<usize, String>) -> bool {
        use crate::core::exec::runner::gives_way;
        self.has_read(read) || gives_way() || self.sum_up_long_chat() || self.sum_up_old_chat()
    }

    /// Brings the search, the record of the system and the settings up to date.
    /// Each of these takes a moment, and someone may come after any of them.
    fn look_after_what_he_keeps(&mut self) {
        use crate::core::exec::runner::gives_way;
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        if !gives_way() && !self.settings.files.indexed_folders.is_empty() {
            if let Err(e) = self.update_files() {
                self.log("WARN", &format!("file index update failed: {e}"));
            }
        }
        if gives_way() {
            return;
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
        if !gives_way() {
            self.look_for_trouble();
        }
    }

    /// Returns the model that reads texts for their meaning, or None if there
    /// is none or it failed a few minutes ago.
    pub(super) fn reads_meaning(&self) -> Option<Arc<dyn Embedder>> {
        const TRY_AGAIN_AFTER: Duration = Duration::from_secs(300);
        let lately = |(at, _): &(Instant, String)| at.elapsed() < TRY_AGAIN_AFTER;
        if self.no_meaning.as_ref().is_some_and(lately) {
            return None;
        }
        self.parts.embedder.clone()
    }

    /// Takes in how `read_meaning` went and returns whether there may be more.
    /// After an error the model is left alone for a while.
    fn has_read(&mut self, done: Result<usize, String>) -> bool {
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

    /// Gives chats a better name that are called after a button.
    ///
    /// Chats from before buttons stayed out of them are called "show my chats"
    /// or "window options", two or three at a time. They get the first thing
    /// that was really said, and from there the model takes over. This looks
    /// through all chats, so it runs once after each start.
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

    /// Returns everything that the user said in a chat, in the order in which
    /// it was said.
    fn said_in(&self, chat: i64) -> Vec<String> {
        let messages = self.parts.memory.load_conversation_messages(chat);
        let messages = messages.unwrap_or_default().into_iter();
        messages
            .filter(|m| m.role == "user")
            .map(|m| m.message)
            .collect()
    }

    /// Deletes the current chat if nothing was asked and only the window was moved.
    /// Nobody looks for that later. A chat with a name of its own stays.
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
        if let Err(e) = self.frustrations.forget_chat(chat) {
            self.log(
                "WARN",
                &format!("what went wrong in a chat wasn't deleted: {e}"),
            );
        }
        if let Err(e) = self.parts.memory.delete_conversations(&[chat]) {
            self.log("WARN", &format!("an empty chat stays: {e}"));
        }
    }

    /// Lets the model here call one chat after what it was about. Newest first,
    /// because those are on top of the list. Returns whether it worked on one.
    fn name_a_chat(&mut self) -> bool {
        // Whole chats go nowhere by themselves. They get a name when he thinks
        // here again, and until then they have their first words.
        if self.brain.thinks_there() {
            return false;
        }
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

    /// Asks the model on this computer for a name for a chat, never the cloud.
    ///
    /// `said` is what the user asked in it. Returns None if that is too little, if
    /// no model answers, or if the name doesn't come from what was said.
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
            ..Question::with(Carries::StaysHere("a whole chat"))
        };
        let name = chat_name::tidy(&self.brain.ask_here(&question)?)?;
        // Only from what was said, and nothing long.
        // The first four letters of a word are enough to compare, so that
        // "invoices" still fits "invoice".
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

    // ============================================================================
    // Internal Helpers: Summaries
    // ============================================================================

    /// Sums up the current conversation before it outgrows the model.
    ///
    /// The cloud never gets to see what the model here wrote, so there the
    /// chat stays as it was said. Always returns false, because one summary is all
    /// there is to do here.
    fn sum_up_long_chat(&mut self) -> bool {
        if self.brain.thinks_there() {
            return false;
        }
        let size: usize = self
            .turns
            .iter()
            .map(|t| tokens(t.sent.as_ref().unwrap_or(&t.text)))
            .sum();
        let full = size * 2 > self.brain.chat_budget();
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
        // The last few turns stay word for word. Everything before them is
        // replaced by the summary.
        let mut kept = self.turns.split_off(self.turns.len() - KEEP_AFTER_SUMMARY);
        let at = self.turns.last().map_or(0, |turn| turn.at);
        self.turns = vec![Turn {
            looked_at: Vec::new(),
            at,
            role: "summary",
            text: summary,
            private: true,
            stayed: true,
            sent: None,
            cloud: None,
            things: Things::default(),
            message: None,
            as_read: None,
            stays_here: Default::default(),
        }];
        self.turns.append(&mut kept);
        false
    }

    /// Sums up one finished conversation that has no summary yet. Returns true if
    /// it wrote one, because there may be another.
    fn sum_up_old_chat(&mut self) -> bool {
        if self.brain.thinks_there() {
            return false;
        }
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

    /// Asks the model on this computer for a summary of `transcript`, or returns
    /// None if there is none. Never the cloud: a summary holds everything that was
    /// said. If the text is too long, its beginning is left out.
    fn sum_up(&mut self, transcript: &str) -> Option<String> {
        // Four letters to a token, as `tokens` counts, and some room for the
        // answer.
        let room = self.brain.prompt_budget().saturating_sub(400) * 4;
        let skipped = transcript.chars().count().saturating_sub(room);
        let recent: String = transcript.chars().skip(skipped).collect();
        let question = Question {
            messages: vec![
                LlmChatMessage::new("system", SUMMARY_REQUEST),
                LlmChatMessage::new("user", recent),
            ],
            ..Question::with(Carries::StaysHere("a whole chat"))
        };
        self.brain.ask_here(&question)
    }
}

/// Returns when a stored message was said, in seconds since 1970, or None if
/// the time can't be read.
pub(super) fn seconds(time: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|time| time.timestamp())
}

/// Writes a conversation as plain text, one line for each turn, with who said
/// it in front. The `'a` says that role and text are only borrowed.
fn transcript<'a>(turns: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    turns
        .map(|(role, text)| format!("{role}: {text}\n"))
        .collect()
}

/// Returns a name for a chat in which only buttons were pressed: "Move to the
/// left, show my chats". What was pressed is what it was about.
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

// END OF FILE
