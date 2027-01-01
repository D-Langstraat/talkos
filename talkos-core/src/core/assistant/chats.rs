//! The chats themselves: see them all, open one, read it from the start, and
//! delete it.
//!
//! What someone said to their computer is theirs. So deleting a chat removes
//! it from every place it has reached, and nothing here only looks like it
//! does: putting a chat away says that it is still there.

use super::conversation::seconds;
use super::engine::{last_lines, Assistant, Pending, Session};
use super::everyday::day_before;
use super::leaving;
use super::reply::{Choice, Reply};
use super::said_at::{self, Said, Things};
use crate::core::chat_name::{self, NamedBy};
use crate::core::memory::{Conversation, ConversationMessage};
use crate::core::semantic_search::chat_indexer;
use crate::core::stores::{self, Went};
use crate::t;
use chrono::{Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

/// More than this many are in the list only as a number.
const LISTED: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    /// All of them, without so many of the newest.
    List(usize),
    /// All of one, in order.
    Show(Which),
    Open(Which),
    Delete(Which),
    /// Call it this.
    Rename(Which, String),
    /// The one that was just deleted, back again.
    BringBack,
    /// Whether deleting one asks first.
    AskFirst(bool),
    /// "Clear the chat" may mean the window or the words in it.
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Which {
    This,
    /// The one before this.
    Last,
    All,
    Id(i64),
    Day(NaiveDate),
    About(String),
}

/// One line in the list of chats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatLine {
    pub id: i64,
    pub title: String,
    pub when: String,
    /// The same in seconds since 1970, for a window that stays open.
    #[serde(default)]
    pub at: Option<i64>,
    /// How many times something was said.
    pub said: usize,
    /// It is the one that is going on.
    pub open: bool,
}

impl Doomed {
    pub(super) fn of(ids: Vec<i64>) -> Self {
        Self { ids, facts: false }
    }
}

/// What deleting would take away.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Doomed {
    ids: Vec<i64>,
    /// There is something in them that was kept as a fact.
    facts: bool,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    renames(text).or_else(|| understand_on(text, Local::now().date_naive()))
}

/// "rename this chat to Garden", "call this conversation Garden", "rename the
/// chat about taxes to Taxes 2026". The name stays as they spell it.
fn renames(text: &str) -> Option<Wish> {
    let text = text.trim().trim_end_matches(['.', '!']);
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return None;
    }
    let mut at = 0;
    for polite in ["please ", "can you ", "could you ", "now ", "just "] {
        if low[at..].starts_with(polite) {
            at += polite.len();
        }
    }
    let (start, needs_to) = [
        ("change the name of ", true),
        ("change the title of ", true),
        ("rename ", true),
        ("call ", false),
        ("name ", false),
        ("title ", false),
    ]
    .into_iter()
    .find(|(verb, _)| low[at..].starts_with(verb))?;
    at += start.len();
    for article in ["this ", "the ", "our ", "my ", "current "] {
        if low[at..].starts_with(article) {
            at += article.len();
        }
    }
    let mut which = Which::This;
    for last in ["last ", "previous "] {
        if low[at..].starts_with(last) {
            at += last.len();
            which = Which::Last;
        }
    }
    let noun = ["chat ", "conversation "]
        .iter()
        .find(|noun| low[at..].starts_with(**noun))?;
    at += noun.len();
    if low[at..].starts_with("about ") {
        let to = low[at..].find(" to ")?;
        which = Which::About(low[at + 6..at + to].trim().to_string());
        at += to + 1;
    } else if let Some((number, _)) = low[at..].split_once(" to ") {
        if let Ok(id) = number.trim().trim_start_matches('#').parse() {
            which = Which::Id(id);
            at += number.len() + 1;
        }
    }
    if low[at..].starts_with("to ") {
        at += 3;
    } else if needs_to {
        return None;
    }
    let name = chat_name::tidy(&text[at..])?;
    Some(Wish::Rename(which, name))
}

fn understand_on(text: &str, today: NaiveDate) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = low.trim_end_matches(['.', '!', '?', ' ']);
    let mut words: Vec<&str> = low.split_whitespace().collect();
    while words
        .first()
        .is_some_and(|w| ["please", "just", "now", "ok", "okay"].contains(w))
    {
        words.remove(0);
    }
    if words.last() == Some(&"please") {
        words.pop();
    }
    let said = words.join(" ");
    if [
        "bring that chat back",
        "bring the chat back",
        "undo deleting the chat",
        "undelete the chat",
    ]
    .contains(&said.as_str())
    {
        return Some(Wish::BringBack);
    }
    let about_asking =
        said.contains("delet") && (said.contains("chat") || said.contains("conversation"));
    if about_asking {
        if ["ask before", "ask me before", "ask first", "always ask"]
            .iter()
            .any(|ask| said.contains(ask))
            && !said.contains("don't ask")
        {
            return Some(Wish::AskFirst(true));
        }
        if ["don't ask", "stop asking", "without asking", "never ask"]
            .iter()
            .any(|no| said.contains(no))
        {
            return Some(Wish::AskFirst(false));
        }
    }
    const CHAT: &[&str] = &["chat", "conversation", "talk", "discussion"];
    const CHATS: &[&str] = &["chats", "conversations", "talks", "discussions"];
    if [
        "scroll back to the start",
        "scroll to the start",
        "go back to the start",
        "go back to the beginning",
        "scroll to the top",
        "show everything we said",
        "show me everything we said",
        "what did we say so far",
        "what have we said so far",
        "show what we said",
    ]
    .contains(&said.as_str())
    {
        return Some(Wish::Show(Which::This));
    }
    if let Some(day) = said
        .strip_prefix("what did we talk about ")
        .or_else(|| said.strip_prefix("what did we say "))
        .or_else(|| said.strip_prefix("what did we discuss "))
    {
        return day_before(day, today).map(|day| Wish::Show(Which::Day(day)));
    }
    let lists = [
        "my chats",
        "our chats",
        "all chats",
        "all my chats",
        "all our chats",
        "chats",
        "chat history",
        "our chat history",
        "my chat history",
        "chat list",
        "list of chats",
        "what chats do we have",
        "what chats do i have",
        "which chats do we have",
        "previous chats",
    ];
    if lists.contains(&said.as_str()) {
        return Some(Wish::List(0));
    }
    // "Older" is from where the list ends that they see.
    let bare = said.strip_prefix("show ").unwrap_or(&said);
    let older = [
        "older chats",
        "my older chats",
        "our older chats",
        "even older chats",
    ];
    if older.contains(&bare) {
        return Some(Wish::List(LISTED));
    }
    if let Some(after) = bare.strip_prefix("chats after ") {
        return after.parse().ok().map(Wish::List);
    }

    let two = |a: &str, b: &str| words.first() == Some(&a) && words.get(1) == Some(&b);
    enum Verb {
        Delete,
        Clear,
        Show,
        Open,
    }
    let (verb, skip) = match *words.first()? {
        "delete" | "remove" | "erase" | "forget" | "wipe" | "trash" | "destroy" | "discard" => {
            (Verb::Delete, 1)
        }
        "get" if two("get", "rid") && words.get(2) == Some(&"of") => (Verb::Delete, 3),
        "throw" if two("throw", "away") => (Verb::Delete, 2),
        "clear" | "clean" | "empty" => (Verb::Clear, 1),
        "show" | "see" | "list" | "view" | "display" | "read" => (Verb::Show, 1),
        "look" if two("look", "at") => (Verb::Show, 2),
        "open" | "continue" | "reopen" | "resume" => (Verb::Open, 1),
        "go" if two("go", "back") && words.get(2) == Some(&"to") => (Verb::Open, 3),
        "switch" if two("switch", "to") => (Verb::Open, 2),
        _ => return None,
    };
    let rest: Vec<&str> = words[skip..]
        .iter()
        .copied()
        .filter(|w| !["me", "us", "out", "up"].contains(w))
        .collect();
    // "Chat history" and "chat list" are about all of them.
    let at = rest.iter().position(|w| {
        CHAT.contains(w) || CHATS.contains(w) || *w == "history" || w.trim_end_matches("'s") != *w
    })?;
    let mut many = false;
    let mut which = None;
    let mut before: Vec<&str> = rest[..at].to_vec();
    let mut after: Vec<&str> = rest[at + 1..].to_vec();
    let mut noun = rest[at];
    if let Some(day) = noun.strip_suffix("'s") {
        // "yesterday's chat"
        which = Some(Which::Day(day_before(day, today)?));
        noun = after.first().copied()?;
        after.remove(0);
        if !CHAT.contains(&noun) && !CHATS.contains(&noun) {
            return None;
        }
    }
    if noun == "history" && !before.iter().any(|w| ["our", "my"].contains(w)) {
        return None;
    }
    many |= CHATS.contains(&noun) || noun == "history";
    if after
        .first()
        .is_some_and(|w| ["history", "list", "histories"].contains(w))
    {
        after.remove(0);
        many = true;
    }
    if after.first() == Some(&"so") && after.get(1) == Some(&"far") {
        after.drain(..2);
    }
    for word in before.drain(..) {
        match word {
            "the" | "a" | "my" | "our" | "that" | "of" | "your" | "one" => {}
            "this" | "current" => which = Some(Which::This),
            "whole" | "full" | "entire" | "complete" => {}
            "all" | "every" | "everything" => many = true,
            "last" | "previous" | "earlier" => which = Some(Which::Last),
            _ => return None,
        }
    }
    match after.as_slice() {
        [] => {}
        [number] | ["number", number] => {
            let id = number.trim_start_matches('#').parse().ok()?;
            which = Some(Which::Id(id));
            many = false;
        }
        ["from", "the", "start"] | ["from", "the", "beginning"] => {}
        ["about" | "on" | "regarding", topic @ ..]
        | ["where", "we", "talked", "about", topic @ ..]
            if !topic.is_empty() && day_before(&topic.join(" "), today).is_none() =>
        {
            which = Some(Which::About(topic.join(" ")));
        }
        ["from" | "on" | "of", day @ ..] => {
            which = Some(Which::Day(day_before(&day.join(" "), today)?));
        }
        day => which = Some(Which::Day(day_before(&day.join(" "), today)?)),
    }
    let one = which.unwrap_or(if many { Which::All } else { Which::This });
    Some(match (verb, one) {
        (Verb::Clear, Which::This) => Wish::Clear,
        (Verb::Delete | Verb::Clear, which) => Wish::Delete(which),
        (Verb::Show | Verb::Open, Which::All) => Wish::List(0),
        (Verb::Show, which) => Wish::Show(which),
        (Verb::Open, Which::This) => return None,
        (Verb::Open, which) => Wish::Open(which),
    })
}

impl Assistant {
    pub(super) fn chats(&mut self, session: &mut Session, wish: Wish) -> Reply {
        self.from_another_chat = true;
        match wish {
            Wish::List(after) => self.list_chats(after),
            Wish::Show(which) => self.show_chat(&which),
            Wish::Open(which) => match self.which_chats(&which) {
                Ok(found) if found.len() == 1 => self.open_chat(&found[0]),
                Ok(found) => self.pick_one(found, t!("chats.which_one_shall_i_open")),
                Err(reply) => *reply,
            },
            Wish::Delete(which) => match self.which_chats(&which) {
                // More than one fits what was said, so nothing is guessed.
                Ok(found) if found.len() > 1 && matches!(which, Which::About(_)) => {
                    self.pick_one(found, t!("chats.more_than_one_is_about_that"))
                }
                Ok(found) => self.ask_to_delete(session, &found, which == Which::All),
                Err(reply) => *reply,
            },
            Wish::Rename(which, name) => self.rename_chat(&which, &name),
            Wish::BringBack => self
                .bring_back()
                .unwrap_or_else(|| Reply::sorry(t!("chats.that_one_is_gone_for_good"))),
            Wish::AskFirst(ask) => {
                self.settings.chats.delete_without_asking = !ask;
                match self.settings.save() {
                    Ok(()) if ask => Reply::say(t!("chats.i_ask_before_i_delete_a")),
                    Ok(()) => Reply::say(t!("chats.one_chat_goes_without_a_question")),
                    Err(e) => Reply::sorry(t!("chats.i_couldnt_keep_that", e = e)),
                }
            }
            Wish::Clear => {
                let id = self.conversation;
                let mut reply = self.new_chat();
                reply.text = t!("chats.a_clean_window_the_chat_before").into();
                match id {
                    Some(id) if reply.ok => reply
                        .choice(t!("chats.delete_it"), format!("delete chat {id}"))
                        .choice(t!("chats.all_chats"), "show my chats"),
                    _ => reply,
                }
            }
        }
    }

    /// Newest first, without the ones in which nothing was said.
    pub(super) fn all_chats(&self) -> Vec<Conversation> {
        let mut all = self
            .parts
            .memory
            .list_conversations(usize::MAX >> 1)
            .unwrap_or_default();
        let leaving = leaving::ids();
        all.retain(|chat| {
            (chat.message_count > 0 || Some(chat.id) == self.conversation)
                && !leaving.contains(&chat.id)
        });
        // The one that is open is the newest, whatever the clock says.
        all.sort_by_key(|chat| Some(chat.id) != self.conversation);
        all
    }

    pub(super) fn line(&self, chat: &Conversation) -> ChatLine {
        ChatLine {
            id: chat.id,
            title: chat.title.clone().unwrap_or_else(|| "No name yet".into()),
            when: seconds(&chat.updated_at).map_or("earlier".into(), |at| {
                said_at::beside(at, said_at::now(), self.counts_to_24)
            }),
            at: seconds(&chat.updated_at),
            said: chat.message_count as usize,
            open: Some(chat.id) == self.conversation,
        }
    }

    /// The newest few, for the menu.
    pub(super) fn chat_lines(&self, most: usize) -> Vec<ChatLine> {
        let all = self.all_chats();
        all.iter().take(most).map(|chat| self.line(chat)).collect()
    }

    /// How many there are.
    pub(super) fn count_chats(&self) -> usize {
        self.all_chats().len()
    }

    fn list_chats(&self, after: usize) -> Reply {
        let all = self.all_chats();
        let to = all.len().min(after + LISTED);
        let mut reply = Reply::say(match all.len() {
            n if after > 0 && after >= n => t!("chats.no_older_ones").to_string(),
            n if after > 0 => t!(
                "chats.these_are_older",
                from = after + 1,
                to = to,
                count = n
            ),
            0 => t!("chats.we_havent_talked_yet").to_string(),
            1 => t!("chats.this_is_the_only_one").to_string(),
            n if n > LISTED => t!(
                "chats.we_have_chats_these_are_the",
                count = n,
                shown = LISTED
            ),
            n => t!("chats.we_have_chats_the_newest_first", count = n),
        });
        let shown = all.iter().skip(after).take(LISTED);
        reply.chats = shown.map(|c| self.line(c)).collect();
        if to < all.len() {
            reply = reply.choice(t!("chats.older"), format!("show chats after {to}"));
        }
        reply
            .choice(t!("chats.new_chat"), "new chat")
            .choice(t!("chats.delete_all"), "delete all chats")
    }

    fn pick_one(&self, found: Vec<Conversation>, question: &str) -> Reply {
        let mut reply = Reply::say(question);
        reply.chats = found.iter().take(LISTED).map(|c| self.line(c)).collect();
        reply
    }

    /// The chats that someone means. Never an empty list.
    pub(super) fn which_chats(&self, which: &Which) -> Result<Vec<Conversation>, Box<Reply>> {
        let all = self.all_chats();
        let (found, missing): (Vec<Conversation>, String) = match which {
            Which::This => (
                all.into_iter()
                    .filter(|c| Some(c.id) == self.conversation)
                    .collect(),
                t!("chats.theres_nothing_in_this_chat_yet").into(),
            ),
            Which::Last => (
                all.into_iter()
                    .filter(|c| Some(c.id) != self.conversation)
                    .take(1)
                    .collect(),
                t!("chats.theres_no_chat_before_this_one").into(),
            ),
            Which::All => (all, t!("chats.there_are_no_chats").into()),
            Which::Id(id) => (
                all.into_iter().filter(|c| c.id == *id).collect(),
                t!("chats.that_chat_isnt_here_any_more").into(),
            ),
            Which::Day(day) => (
                all.into_iter()
                    .filter(|c| {
                        self.messages(c.id)
                            .iter()
                            .any(|m| local_day(&m.timestamp) == Some(*day))
                    })
                    .collect(),
                t!("chats.we_didnt_talk_on", format = day.format("%A, %B %-d")),
            ),
            Which::About(topic) => {
                // Without this very request, which also names it.
                let topic = topic.to_lowercase();
                // One that is called that is what they mean.
                let called = |c: &Conversation| {
                    let name = c.title.as_deref().unwrap_or_default().to_lowercase();
                    name.contains(&topic)
                };
                let by_name: Vec<Conversation> =
                    all.iter().filter(|c| called(c)).cloned().collect();
                if by_name.len() == 1 {
                    return Ok(by_name);
                }
                let found = all.into_iter().filter(|c| {
                    let mut messages = self.messages(c.id);
                    if Some(c.id) == self.conversation && self.kept_request {
                        messages.pop();
                    }
                    let mut said = messages.iter();
                    called(c) || said.any(|m| m.message.to_lowercase().contains(&topic))
                });
                (found.collect(), t!("chats.no_chat_mentions", topic = topic))
            }
        };
        if found.is_empty() {
            return Err(Box::new(
                Reply::say(missing).choice(t!("chats.all_chats"), "show my chats"),
            ));
        }
        Ok(found)
    }

    fn messages(&self, id: i64) -> Vec<ConversationMessage> {
        self.parts
            .memory
            .load_conversation_messages(id)
            .unwrap_or_default()
    }

    /// All of the chat that is going on.
    pub(super) fn this_chat(&self) -> Vec<Said> {
        if self.is_private() {
            return self.in_mind();
        }
        let mut messages = self
            .conversation
            .map(|id| self.messages(id))
            .unwrap_or_default();
        if self.kept_request && messages.last().is_some_and(|m| m.role == "user") {
            messages.pop();
        }
        in_pairs(&messages)
    }

    fn rename_chat(&mut self, which: &Which, name: &str) -> Reply {
        if self.is_private() && *which == Which::This {
            return Reply::say(t!("chats.a_private_chat_has_no_name"));
        }
        let chat = match self.which_chats(which) {
            Ok(found) if found.len() == 1 => found[0].clone(),
            Ok(found) => return self.pick_one(found, t!("chats.which_of_these_do_you_mean")),
            Err(reply) => return *reply,
        };
        match self.parts.memory.name_chat(chat.id, name, NamedBy::User) {
            Ok(()) => Reply::say(match which {
                Which::This => t!("chats.this_chat_is_called_now", name = name),
                _ => t!("chats.that_one_is_called_now", name = name),
            })
            .choice(t!("chats.all_chats"), "show my chats"),
            Err(e) => Reply::sorry(t!("chats.i_couldnt_keep_that", e = e)),
        }
    }

    /// Everything that was said, in order.
    fn show_chat(&mut self, which: &Which) -> Reply {
        if self.is_private() && *which == Which::This {
            let mut reply = Reply::say(t!("chats.this_is_all_of_it"));
            reply.talk = Some(self.this_chat());
            return reply.choice(t!("chats.end_it"), "end the private chat");
        }
        let found = match which {
            Which::About(_) | Which::Id(_) => match self.which_chats(which) {
                Ok(found) if found.len() > 1 => return self.pick_one(found, t!("chats.which_one")),
                other => other,
            },
            _ => self.which_chats(which),
        };
        let mut found = match found {
            Ok(found) => found,
            Err(reply) => return *reply,
        };
        found.sort_by_key(|c| c.id);
        let day = match which {
            Which::Day(day) => Some(*day),
            _ => None,
        };
        let mut messages: Vec<ConversationMessage> = found
            .iter()
            .flat_map(|c| self.messages(c.id))
            .filter(|m| day.is_none_or(|day| local_day(&m.timestamp) == Some(day)))
            .collect();
        let mine = found.iter().any(|c| Some(c.id) == self.conversation);
        // The request itself isn't part of what it asks to see.
        if mine && self.kept_request && messages.last().is_some_and(|m| m.role == "user") {
            messages.pop();
        }
        let talk = in_pairs(&messages);
        let since = messages
            .first()
            .map(|m| day_and_time(&m.timestamp))
            .unwrap_or_default();
        let text = match (day, talk.len()) {
            (_, 0) => return Reply::say(t!("chats.theres_nothing_in_this_chat_yet")),
            (Some(day), _) => t!(
                "chats.this_is_what_we_said_on",
                format = day.format("%A, %B %-d")
            ),
            (None, _) if mine => t!("chats.this_is_all_of_it_since", since = since),
            (None, _) => t!("chats.this_is_that_chat_from", since = since),
        };
        let mut reply = Reply::say(text);
        reply.talk = Some(talk);
        if let ([one], false) = (found.as_slice(), mine) {
            reply = reply.choice(t!("chats.go_on_with_it"), format!("open chat {}", one.id));
        }
        reply.choice(t!("chats.all_chats"), "show my chats")
    }

    fn open_chat(&mut self, chat: &Conversation) -> Reply {
        if Some(chat.id) == self.conversation {
            return Reply::say(t!("chats.thats_this_one"));
        }
        if let Err(e) = self.parts.memory.switch_to_conversation(chat.id) {
            return Reply::sorry(t!("chats.i_couldnt_open_it", e = e));
        }
        self.conversation = Some(chat.id);
        self.load_conversation();
        let line = self.line(chat);
        let mut reply = Reply::say(t!(
            "chats.back_in_from",
            title = line.title,
            when = line.when
        ));
        reply.talk = Some(in_pairs(&self.messages(chat.id)));
        reply
    }

    fn ask_to_delete(&mut self, session: &mut Session, found: &[Conversation], all: bool) -> Reply {
        let ids: Vec<i64> = found.iter().map(|c| c.id).collect();
        if let ([one], false, true) = (
            ids.as_slice(),
            all,
            self.settings.chats.delete_without_asking,
        ) {
            return self.let_go(*one);
        }
        let facts = self.learned.from_chats(&ids);
        let what = match found {
            [_] if all => t!("chats.delete_the_only_chat_there_is").to_string(),
            _ if all => t!("chats.delete_all_chats", found = found.len()),
            [one] if Some(one.id) == self.conversation => t!("chats.delete_this_chat").to_string(),
            [one] => {
                let line = self.line(one);
                t!("chats.delete_from", title = line.title, when = line.when)
            }
            many => t!("chats.delete_these_chats", count = many.len()),
        };
        let mut reply = Reply::ask(t!("chats.its_gone_for_good_also_from", what = what), "yes");
        let dont_ask = Choice::new(
            t!("chats.yes_and_dont_ask_again_for"),
            "yes, and don't ask again",
        );
        if !facts.is_empty() {
            reply.text.push_str(&t!(
                "chats.i_also_learned_something_from_listed",
                count = ids.len()
            ));
            reply.choices = vec![
                Choice::new(t!("chats.yes_and_keep_what_you_learned"), "yes"),
                Choice::new(t!("chats.yes_and_forget_that_too"), "yes, everything"),
                Choice::new(t!("reply.no"), "no"),
            ];
            if ids.len() == 1 {
                reply.choices.insert(2, dont_ask);
            }
            reply = reply.details(facts.join("\n"));
        } else if ids.len() == 1 {
            reply.choices.insert(1, dont_ask);
        } else if found.len() > 1 {
            let lines: Vec<String> = found
                .iter()
                .take(LISTED)
                .map(|c| self.line(c))
                .map(|line| format!("{}  {}", line.when, line.title))
                .collect();
            reply = reply.details(last_lines(&lines.join("\n"), LISTED));
        }
        session.pending = Some(Pending::DeleteChats(Doomed {
            ids,
            facts: !facts.is_empty(),
        }));
        reply
    }

    pub(super) fn delete_chats(&mut self, doomed: &Doomed, with_facts: bool) -> Reply {
        match self.really_delete(doomed, with_facts) {
            Ok(()) => {
                let kept = if doomed.facts && !with_facts {
                    t!("chats.what_i_learned_from_it_i")
                } else {
                    ""
                };
                let gone = match doomed.ids.len() {
                    1 => t!("chats.gone").to_string(),
                    n => t!("chats.gone_all", count = n),
                };
                Reply::say(format!("{gone}{kept}")).choice(t!("chats.all_chats"), "show my chats")
            }
            Err(e) => Reply::sorry(t!("chats.not_all_of_it_is_gone", e = e)),
        }
    }

    /// Out of the database, the search index, the logs and what is in mind.
    pub(super) fn really_delete(
        &mut self,
        doomed: &Doomed,
        with_facts: bool,
    ) -> Result<(), String> {
        let mut went = Went::default();
        for id in &doomed.ids {
            let all = self.messages(*id);
            let times: Vec<Option<i64>> = all.iter().map(|m| in_ms(&m.timestamp)).collect();
            for (at, message) in all.into_iter().enumerate() {
                if let Some(from) = times[at].filter(|_| message.role == "user") {
                    // Until the answer, which is written down last.
                    let to = times.get(at + 1).copied().flatten().unwrap_or(from);
                    went.when.push((from - 100, to.max(from) + 500));
                }
                went.said.push(message.message);
            }
        }
        // Every place is gone through, also after one that couldn't be. The
        // chats themselves come last: as long as something is left somewhere,
        // they are needed to find it, and the next try starts from them again.
        let mut each = vec![
            chat_indexer::erase_chats(&doomed.ids),
            stores::scrub_said(&went).map_err(|e| e.to_string()),
            self.parts.undo.forget_words(&went),
            self.parts.looked_up.forget(&went),
        ];
        for chat in &doomed.ids {
            each.push(self.frustrations.forget_chat(*chat).map(|_| ()));
            each.push(self.what_he_read().forget_chat(*chat).map(|_| ()));
        }
        self.brain.forget_answers();
        if with_facts {
            for id in &doomed.ids {
                each.push(self.learned.forget_chat(*id, &self.parts.memory));
            }
        }
        each.into_iter().collect::<Result<(), String>>()?;
        self.parts
            .memory
            .delete_conversations(&doomed.ids)
            .map_err(|e| e.to_string())?;
        self.let_go_of_chats(&doomed.ids);
        if let Some(before) = &mut self.private {
            before.forget(&doomed.ids);
        } else if self.conversation.is_none_or(|id| doomed.ids.contains(&id)) {
            self.turns.clear();
            self.deeds.clear();
            self.conversation = self
                .parts
                .memory
                .get_or_create_active_conversation()
                .map(Some)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn in_ms(time: &str) -> Option<i64> {
    let time = chrono::DateTime::parse_from_rfc3339(time).ok()?;
    Some(time.timestamp_millis())
}

/// What was said and what was answered, side by side.
pub(super) fn things_in(message: &ConversationMessage) -> Things {
    let kept = message.things.as_deref();
    kept.and_then(|kept| serde_json::from_str(kept).ok())
        .unwrap_or_default()
}

fn in_pairs(messages: &[ConversationMessage]) -> Vec<Said> {
    let mut all: Vec<Said> = Vec::new();
    for message in messages {
        let at = seconds(&message.timestamp);
        match message.role.as_str() {
            "user" => all.push(Said {
                asked: message.message.clone(),
                brought: things_in(message).pictures,
                at,
                ..Said::default()
            }),
            "assistant" => match all.last_mut() {
                Some(said) if said.answer.is_empty() => {
                    said.answer = message.message.clone();
                    said.things = things_in(message);
                    said.cloud.clone_from(&message.cloud);
                }
                _ => all.push(Said {
                    answer: message.message.clone(),
                    things: things_in(message),
                    cloud: message.cloud.clone(),
                    at,
                    ..Said::default()
                }),
            },
            // A summary is a note to the model.
            _ => {}
        }
    }
    all
}

/// "today at 6:33 AM", "on June 1, 2025"
pub(super) fn on_day_and_time(time: chrono::DateTime<Local>) -> String {
    let when = day_and_time(&time.to_rfc3339());
    let when = when.replacen(", ", " at ", usize::from(when.ends_with('M')));
    match when.starts_with("today") || when.starts_with("yesterday") {
        true => when,
        false => format!("on {when}"),
    }
}

fn local(time: &str) -> Option<chrono::DateTime<Local>> {
    chrono::DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|t| Local.from_utc_datetime(&t.naive_utc()))
}

fn local_day(time: &str) -> Option<NaiveDate> {
    local(time).map(|t| t.date_naive())
}

/// "today, 8:07 AM", "Monday, 3:15 PM", "June 1, 2025"
pub(super) fn day_and_time(time: &str) -> String {
    let Some(time) = local(time) else {
        return "earlier".into();
    };
    let today = Local::now().date_naive();
    let days = (today - time.date_naive()).num_days();
    let how = match days {
        0 => "today, %-I:%M %p",
        1 => "yesterday, %-I:%M %p",
        2..=6 => "%A, %-I:%M %p",
        7..=300 => "%B %-d",
        _ => "%B %-d, %Y",
    };
    time.format(&said_at::by_the_clock(how)).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_gets_the_name_they_give_it() {
        let named = |which, name: &str| Some(Wish::Rename(which, name.into()));
        for (said, wish) in [
            (
                "rename this chat to Garden Plans",
                named(Which::This, "Garden Plans"),
            ),
            (
                "please rename the chat to garden",
                named(Which::This, "Garden"),
            ),
            (
                "call this chat Taxes 2026",
                named(Which::This, "Taxes 2026"),
            ),
            (
                "change the name of this conversation to Mia's party!",
                named(Which::This, "Mia's party"),
            ),
            (
                "rename the chat about the boat to Boat",
                named(Which::About("the boat".into()), "Boat"),
            ),
            ("rename chat 12 to Work", named(Which::Id(12), "Work")),
            ("rename the last chat to Work", named(Which::Last, "Work")),
            ("rename this to garden", None),
            ("call me Robin", None),
            ("rename the chat", None),
            ("name a chat app", None),
        ] {
            assert_eq!(renames(said), wish, "{said}");
        }
    }

    #[test]
    fn asked_for_in_plain_words() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 23).unwrap();
        let day = |d| Which::Day(NaiveDate::from_ymd_opt(2026, 12, d).unwrap());
        for (said, wish) in [
            ("delete the chat?", Some(Wish::Delete(Which::This))),
            ("delete this chat", Some(Wish::Delete(Which::This))),
            ("forget this conversation", Some(Wish::Delete(Which::This))),
            (
                "please erase our conversation",
                Some(Wish::Delete(Which::This)),
            ),
            ("get rid of this chat", Some(Wish::Delete(Which::This))),
            ("delete the last chat", Some(Wish::Delete(Which::Last))),
            ("delete all chats", Some(Wish::Delete(Which::All))),
            ("delete my chats", Some(Wish::Delete(Which::All))),
            (
                "delete all our conversations",
                Some(Wish::Delete(Which::All)),
            ),
            ("delete my chat history", Some(Wish::Delete(Which::All))),
            ("clear chat history", Some(Wish::Delete(Which::All))),
            ("delete chat 12", Some(Wish::Delete(Which::Id(12)))),
            ("delete yesterday's chat", Some(Wish::Delete(day(22)))),
            (
                "delete the chat from yesterday",
                Some(Wish::Delete(day(22))),
            ),
            ("delete the chats from monday", Some(Wish::Delete(day(21)))),
            (
                "delete the chat about the boat trip",
                Some(Wish::Delete(Which::About("the boat trip".into()))),
            ),
            ("clear the chat", Some(Wish::Clear)),
            ("clear chat", Some(Wish::Clear)),
            ("show my chats", Some(Wish::List(0))),
            ("show me all our chats", Some(Wish::List(0))),
            ("list conversations", Some(Wish::List(0))),
            ("show older chats", Some(Wish::List(LISTED))),
            ("show my older chats", Some(Wish::List(LISTED))),
            ("show chats after 80", Some(Wish::List(80))),
            ("see all chats", Some(Wish::List(0))),
            ("show me our chat history", Some(Wish::List(0))),
            ("show our full chat", Some(Wish::Show(Which::This))),
            ("show the whole conversation", Some(Wish::Show(Which::This))),
            ("show our chat", Some(Wish::Show(Which::This))),
            ("scroll back to the start", Some(Wish::Show(Which::This))),
            ("show yesterday's chat", Some(Wish::Show(day(22)))),
            (
                "what did we talk about yesterday",
                Some(Wish::Show(day(22))),
            ),
            ("show our chat from december 20", Some(Wish::Show(day(20)))),
            ("open chat 3", Some(Wish::Open(Which::Id(3)))),
            (
                "go back to the chat about boats",
                Some(Wish::Open(Which::About("boats".into()))),
            ),
            // About something else.
            ("delete the chat app", None),
            ("open the chat with anna", None),
            ("delete all .log files", None),
            ("clear my browser history", None),
            ("show my downloads", None),
            ("forget my sister's birthday", None),
            ("show me the history of rome", None),
            ("what did we talk about", None),
            ("open the chat", None),
        ] {
            assert_eq!(understand_on(said, today), wish, "{said}");
        }
    }
}
