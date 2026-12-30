//! A chat that is never written down. It lives in the memory of this program
//! and nowhere else: no history, no search, nothing learned, nothing in a log.
//! It can read what earlier chats and facts hold, and it leaves nothing for
//! later ones.
//!
//! What is done in it is real: a folder made in a private chat stays. Only the
//! words go.

use super::chats;
use super::engine::{unwrapped, Assistant, Pending, Session, Turn};
use super::intent::Intent;
use super::learned::Lesson;
use super::reply::Reply;
use super::schedule;
use super::setups;
use super::understand::understand as built_in;
use crate::core::settings::AiMode;
use crate::t;

/// What was going on before, to go back to.
pub(super) struct Private {
    conversation: Option<i64>,
    turns: Vec<Turn>,
    last_answer: Option<(String, Option<String>)>,
    /// A yes to writing something down, which holds for that one request.
    pub(super) may_write: bool,
}

impl Private {
    /// The chat from before was deleted in the meantime.
    pub(super) fn forget(&mut self, ids: &[i64]) {
        if self.conversation.is_some_and(|id| ids.contains(&id)) {
            self.conversation = None;
            self.turns.clear();
            self.last_answer = None;
        }
    }
}

/// Something that can only be done by writing it down.
pub(super) enum Later {
    Learn(Lesson),
    /// Several at once, and how they read back.
    LearnAll(Vec<Lesson>, String),
    Plan(schedule::Draft),
    Setup(String, setups::Wish),
    /// The whole sentence again.
    Say(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Start,
    End,
    /// The chat so far, which has been written down already.
    MakeThisPrivate,
    /// Is this one private?
    IsIt,
    /// What does private mean here?
    Explain,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let mut words: Vec<&str> = low.split_whitespace().collect();
    while words.first().is_some_and(|w| {
        [
            "please", "just", "now", "ok", "okay", "hey", "paco", "lets", "let's",
        ]
        .contains(w)
    }) {
        words.remove(0);
    }
    while words
        .last()
        .is_some_and(|w| ["please", "now", "paco"].contains(w))
    {
        words.pop();
    }
    if words.is_empty() || words.len() > 12 {
        return None;
    }
    let said = words.join(" ");
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let private = has(&["private", "incognito", "secret"]) || said.contains("off the record");
    if !private {
        // "Don't save this chat" asks for the same thing.
        let not = has(&["don't", "dont", "not", "never"]);
        let this = said.contains("this chat") || said.contains("this conversation");
        let kept = has(&["save", "keep", "record", "remember", "store", "log"]);
        return (not && this && kept).then_some(Wish::MakeThisPrivate);
    }
    if has(&[
        "window", "tab", "browser", "firefox", "chrome", "chromium", "edge", "brave", "vivaldi",
        "file", "files", "folder", "key", "keys", "browsing",
    ]) {
        return None;
    }
    let chat = has(&[
        "chat",
        "chats",
        "conversation",
        "talk",
        "mode",
        "session",
        "chatting",
    ]) || said.contains("off the record");
    let first = words[0];
    if [
        "what's", "whats", "what", "how", "why", "explain", "who", "where",
    ]
    .contains(&first)
        || said.starts_with("tell me about")
    {
        return chat.then_some(Wish::Explain);
    }
    if ["is", "are", "am"].contains(&first) {
        let here = has(&["this", "we", "it", "i"]);
        return here.then_some(Wish::IsIt);
    }
    if ["does", "do", "will", "can"].contains(&first) && !has(&["we", "i"]) && chat {
        let start = has(&["start", "open", "make", "begin", "go"]);
        return Some(if start { Wish::Start } else { Wish::Explain });
    }
    if !chat && !["go private", "private", "go incognito", "incognito"].contains(&said.as_str()) {
        return None;
    }
    if has(&[
        "end", "close", "leave", "stop", "exit", "quit", "finish", "delete", "off", "over", "done",
        "forget", "clear",
    ]) && !said.contains("off the record")
    {
        return Some(Wish::End);
    }
    if has(&["this", "current"]) && has(&["make", "turn", "switch", "set", "keep"]) {
        return Some(Wish::MakeThisPrivate);
    }
    // "Show my private chats" is about chats that aren't there.
    if has(&["show", "list", "find", "search", "chats"]) {
        return Some(Wish::Explain);
    }
    Some(Wish::Start)
}

/// "End it", when the chat that is going on is a private one.
pub(super) fn ends_this(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let low = low.trim_end_matches(['.', '!']);
    matches!(
        low,
        "end it"
            | "end this"
            | "end chat"
            | "end this chat"
            | "end the chat"
            | "close chat"
            | "close this chat"
            | "close the chat"
            | "delete it"
    ) || matches!(
        chats::understand(low),
        Some(chats::Wish::Delete(chats::Which::This))
    )
}

/// "Do you save this?", asked in a private chat.
pub(super) fn asks_if_kept(text: &str) -> bool {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = words.first().is_some_and(|w| {
        [
            "do", "does", "are", "is", "will", "can", "did", "who", "where",
        ]
        .contains(w)
    });
    asks && words.len() <= 10
        && has(&["this", "that", "it", "we"])
        && has(&[
            "save",
            "saved",
            "saving",
            "record",
            "recorded",
            "recording",
            "store",
            "stored",
            "storing",
            "log",
            "logged",
            "logging",
            "keep",
            "keeping",
            "kept",
            "remember",
            "written",
            "see",
        ])
        && !has(&["file", "folder", "document", "screen", "picture", "window"])
}

/// Something that would put another chat in the place of this one, or this
/// program away.
fn leaves_it(text: &str) -> bool {
    let bare = unwrapped(text).map(|(bare, _)| bare);
    let text = bare.as_deref().unwrap_or(text);
    matches!(
        chats::understand(text),
        Some(chats::Wish::Open(_) | chats::Wish::Clear)
    ) || matches!(
        built_in(text),
        Some(Intent::NewChat | Intent::RestartTalkos)
    )
}

impl Assistant {
    pub(super) fn is_private(&self) -> bool {
        self.private.is_some()
    }

    /// The chat to go back to, which isn't over yet.
    pub(super) fn waits_behind_private(&self, id: i64) -> bool {
        self.private
            .as_ref()
            .is_some_and(|before| before.conversation == Some(id))
    }

    pub(super) fn private_chat(&mut self, wish: Wish) -> Reply {
        match (wish, self.is_private()) {
            (Wish::Start, false) => self.go_private(),
            (Wish::Start | Wish::IsIt | Wish::MakeThisPrivate, true) => {
                Reply::say(t!("private_chat.this_one_is_private_nothing_we"))
                    .choice(t!("private_chat.end_it"), "end the private chat")
                    .choice(
                        t!("private_chat.what_does_that_mean"),
                        "what is a private chat?",
                    )
            }
            (Wish::MakeThisPrivate, false) => {
                Reply::say(t!("private_chat.this_chat_has_been_written_down"))
                    .choice(t!("private_chat.start_a_private_chat"), "private chat")
                    .choice(t!("private_chat.delete_this_chat"), "delete this chat")
            }
            (Wish::IsIt, false) => Reply::say(t!("private_chat.no_this_chat_is_saved_on"))
                .choice(t!("private_chat.start_a_private_chat"), "private chat"),
            (Wish::End, true) => self.end_private(),
            (Wish::End, false) => Reply::say(t!("private_chat.theres_no_private_chat_open")),
            (Wish::Explain, on) => {
                let reply = Reply::say(EXPLAINED)
                    .details(self.what_stays())
                    .for_anyone();
                match on {
                    true => reply.choice(t!("private_chat.end_it"), "end the private chat"),
                    false => reply.choice(t!("private_chat.start_one"), "private chat"),
                }
            }
        }
    }

    fn go_private(&mut self) -> Reply {
        // The request itself is one of the usual chat, and only opens a door.
        self.private = Some(Private {
            conversation: self.conversation.take(),
            turns: std::mem::take(&mut self.turns),
            last_answer: self.last_answer.take(),
            may_write: false,
        });
        self.parts.journal.write_nothing(true);
        self.parts.undo.write_nothing(true);
        self.parts.gate.write_no_words(true);
        self.brain.private = true;
        self.acted = None;
        self.deeds.clear();
        self.forget_what_was_shaky();
        self.before = None;
        self.brain.forget_answers();
        let mut said = t!("private_chat.this_chat_is_private_i_write").to_string();
        if self.brain.mode != AiMode::Local {
            said.push_str(t!("private_chat.the_model_on_this_computer_answers"));
        }
        Reply::say(said)
            .choice(t!("private_chat.end_it"), "end the private chat")
            .choice(
                t!("private_chat.what_does_that_mean"),
                "what is a private chat?",
            )
    }

    /// Gone, and back to the chat before it.
    pub(super) fn end_private(&mut self) -> Reply {
        let changes = self.forget_private();
        let mut said = t!("private_chat.that_chat_is_gone").to_string();
        if changes {
            said.push_str(t!("private_chat.what_i_changed_for_you_in"));
        }
        let mut reply = Reply::say(said);
        let before = self.this_chat();
        if !before.is_empty() {
            reply
                .text
                .push_str(t!("private_chat.were_back_in_the_one_from"));
            reply.talk = Some(before);
        }
        reply
    }

    /// Let go of every word of it. Returns whether something was changed that
    /// could still have been undone.
    pub(super) fn forget_private(&mut self) -> bool {
        let Some(before) = self.private.take() else {
            return false;
        };
        for turn in &mut self.turns {
            wipe(&mut turn.text);
            if let Some(sent) = &mut turn.sent {
                wipe(sent);
            }
            for one in turn.as_read.iter_mut().flat_map(|read| &mut read.messages) {
                wipe(&mut one.content);
                one.as_it_came.clear();
                one.calls.clear();
            }
        }
        for deed in &mut self.deeds {
            wipe(&mut deed.asked);
            wipe(&mut deed.answered);
        }
        self.deeds.clear();
        self.forget_what_was_shaky();
        if let Some((text, details)) = &mut self.last_answer {
            wipe(text);
            if let Some(details) = details {
                wipe(details);
            }
        }
        self.turns = before.turns;
        self.conversation = before
            .conversation
            .or_else(|| self.parts.memory.get_or_create_active_conversation().ok());
        self.last_answer = before.last_answer;
        self.ran.borrow_mut().clear();
        self.parts.journal.write_nothing(false);
        let changes = self.parts.undo.write_nothing(false);
        self.parts.copies.forget_private();
        super::get_picture::forget_private_ones();
        self.parts.gate.write_no_words(false);
        self.brain.private = false;
        self.acted = None;
        self.before = None;
        self.brain.forget_answers();
        // The model still has the last conversation in mind.
        let (local, embedder) = (self.brain.local.clone(), self.parts.embedder.clone());
        std::thread::spawn(move || {
            if let Some(local) = local {
                local.forget();
            }
            if let Some(embedder) = embedder {
                embedder.forget();
            }
        });
        give_back_memory();
        changes
    }

    /// Leaving it by the way: ask, because there is no way back.
    pub(super) fn ask_to_leave_private(
        &mut self,
        session: &mut Session,
        text: &str,
    ) -> Option<Reply> {
        if !self.is_private() || !leaves_it(text) {
            return None;
        }
        session.pending = Some(Pending::LeavePrivate(text.to_string()));
        Some(Reply::ask(
            t!("private_chat.this_private_chat_will_be_gone"),
            "yes",
        ))
    }

    /// Something that has to be written down to work at all.
    pub(super) fn ask_to_write(
        &self,
        session: &mut Session,
        later: impl FnOnce() -> Later,
    ) -> Option<Reply> {
        if self.private.as_ref()?.may_write {
            return None;
        }
        let later = later();
        let question = match &later {
            Later::Learn(_) | Later::LearnAll(..) => {
                t!("private_chat.this_chat_is_private_should_i")
            }
            Later::Say(_) => t!("private_chat.this_chat_is_private_and_a_list"),
            Later::Plan(_) => {
                t!("private_chat.this_chat_is_private_and_a")
            }
            Later::Setup(..) => {
                t!("private_chat.this_chat_is_private_and_id")
            }
        };
        session.pending = Some(Pending::Write(later));
        Some(Reply::ask(question, "yes"))
    }

    pub(super) fn write_after_all(&mut self, session: &mut Session, later: Later) -> Reply {
        if let Some(private) = &mut self.private {
            private.may_write = true;
        }
        match later {
            Later::Learn(lesson) => self.keep_lesson(lesson, false),
            Later::LearnAll(lessons, says) => self.keep_all(lessons, &says),
            Later::Plan(draft) => self.schedule(session, draft),
            Later::Setup(name, wish) => self.setup(session, &name, wish),
            Later::Say(text) => self.answer(session, &text, &mut |_| {}),
        }
    }

    /// What a private chat can't keep clean. Said plainly, or it's a promise
    /// that breaks.
    fn what_stays(&self) -> String {
        t!("private_chat.not_written_down_what_you_say").to_string()
    }
}

const EXPLAINED: &str = "A private chat is never written down. It isn't in your chats or in \
     search, I learn nothing from it, and it's gone when you end it, log out or restart. I can \
     still look things up in your older chats while we're in it.";

/// Overwrite it, so that it isn't left lying around in memory.
fn wipe(text: &mut String) {
    let mut bytes = std::mem::take(text).into_bytes();
    bytes.fill(0);
    std::hint::black_box(&bytes);
}

/// Hand memory that is no longer used back to the system, which clears it.
fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: takes a number and touches only the allocator's own free memory.
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_chat_is_understood() {
        for text in [
            "private chat",
            "new private chat",
            "start a private chat please",
            "Open a private conversation",
            "go private",
            "lets go off the record",
            "incognito mode",
            "can you start a private chat?",
            "i want a private chat",
        ] {
            assert_eq!(understand(text), Some(Wish::Start), "{text}");
        }
        for text in [
            "end the private chat",
            "close private chat",
            "leave private mode",
            "stop private chat",
            "turn private mode off",
        ] {
            assert_eq!(understand(text), Some(Wish::End), "{text}");
        }
        for text in ["what is a private chat?", "how private is private chat"] {
            assert_eq!(understand(text), Some(Wish::Explain), "{text}");
        }
        for text in ["is this private?", "is this chat private"] {
            assert_eq!(understand(text), Some(Wish::IsIt), "{text}");
        }
        for text in [
            "make this chat private",
            "don't save this chat",
            "dont remember this conversation",
        ] {
            assert_eq!(understand(text), Some(Wish::MakeThisPrivate), "{text}");
        }
        for text in [
            "open firefox in private mode",
            "open a private window",
            "new chat",
            "make my documents folder private",
            "write a private note to my sister",
            "is my data private?",
            "what's a private key",
            "remember this chat",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    #[test]
    fn a_question_about_keeping_this_is_known() {
        for text in [
            "do you save this chat?",
            "are you recording this",
            "is this being saved?",
            "will you remember this?",
        ] {
            assert!(asks_if_kept(text), "{text}");
        }
        for text in [
            "save this",
            "where is it",
            "is this file saved",
            "do you know him",
        ] {
            assert!(!asks_if_kept(text), "{text}");
        }
    }

    #[test]
    fn what_leaves_the_chat_is_known() {
        for text in [
            "new chat",
            "restart talkos",
            "open chat 3",
            "clear the chat",
        ] {
            assert!(leaves_it(text), "{text}");
        }
        for text in ["show my chats", "open files", "what time is it"] {
            assert!(!leaves_it(text), "{text}");
        }
    }
}
