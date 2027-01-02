// ============================================================================
// File: talkos-core/src/core/assistant/to_do.rs
// Module: Lists, To-Dos, and What Is Still Open
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps the user's lists and to-dos, and tells what Paco himself still has to
// do or did alone: "add bread to my shopping list", "what do I have to do
// today?", "what are you working on?", "later".
//
//   - Where it is kept: all of it is in one table, see core/todos.rs.
//   - Theirs and mine: an item on a list is for the user to do. The other
//     rows are Paco's: reminders, planned work, and questions he comes back
//     to.
//   - Each change to the user's rows comes with a way back.
//   - Lists were files once. A file with the name of a list is taken over
//     when that list is first used, and stays as it is.
//   - None of it needs a model. The sentences it understands are English.
// ============================================================================

use super::engine::{confirmation, Assistant, Confirmation, OnProgress, Session};
use super::everyday::{capital, together};
use super::private_chat::Later;
use super::reply::Reply;
use super::said_at;
use super::schedule::{self, content_words, same};
use super::speaking_up::{Kind as Subject, Topic};
use crate::core::settings::BringsUp;
use crate::core::text::shorten;
use crate::core::todos::{Back, Kind, State, Todo};
use crate::core::undo::TODOS;
use crate::t;
use chrono::{DateTime, Duration, Local};

/// The list that is meant when none is named.
pub(super) const TO_DO: &str = "to-do";
/// Someone who says nothing for this long was away.
const AWAY: Duration = Duration::minutes(15);
/// A file with more lines than this is no list to take over.
const LONGEST_LIST: usize = 300;

// ============================================================================
// Understanding What Is Said
// ============================================================================

/// What someone asks about lists and to-dos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    /// "What are you working on?"
    WhatNow,
    /// "What did you do while I was gone?"
    WhileGone,
    /// "What do I have to do today?"
    Mine,
    /// "Don't let me forget to buy stamps"
    Add(String),
    /// "I finished the report"
    Finished(String),
    /// "Drop to-do 12"
    Drop(i64),
    /// "Remind me about to-do 12 tomorrow at 9 am"
    RemindOf(i64, String),
    /// "Show me all my lists"
    Lists,
    /// "Save my shopping list as a file"
    AsFile(String),
    /// "Clear my shopping list"
    Clear(String),
}

impl Ask {
    /// Returns true if this only shows something and changes nothing.
    pub(super) fn only_shows(&self) -> bool {
        matches!(
            self,
            Self::WhatNow | Self::WhileGone | Self::Mine | Self::Lists
        )
    }
}

/// Reads what someone asks about lists and to-dos, or returns None when it is
/// about something else.
pub(super) fn understand(text: &str) -> Option<Ask> {
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    let low = text.to_lowercase().replace('\u{2019}', "'");
    // The text is cut at places that were found in the copy with small letters.
    // That is only right when both have the same length.
    if low.len() != text.len() || text.lines().count() > 1 {
        return None;
    }
    let after = |starts: &[&str]| {
        let found = starts.iter().find(|s| low.starts_with(*s))?;
        let rest = text[found.len()..].trim();
        (!rest.is_empty()).then(|| rest.to_string())
    };
    if let Some(rest) = after(&["drop to-do "]) {
        return rest.parse().ok().map(Ask::Drop);
    }
    if let Some(rest) = after(&["remind me about to-do "]) {
        let (id, when) = rest.split_once(' ')?;
        return Some(Ask::RemindOf(id.parse().ok()?, when.to_string()));
    }
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let only = |known: &[&str]| words.iter().all(|w| known.contains(w));
    let to_dos = has(&["to-do", "to-dos", "todo", "todos"]) || low.contains("to do");
    // First what is about Paco: what he is at, and what he did alone.
    let asks_what = has(&["what", "what's", "whats", "anything", "did", "tell", "show"]);
    let gone = has(&["while", "when", "since"])
        && has(&[
            "gone", "away", "out", "asleep", "sleeping", "slept", "left", "here",
        ])
        || has(&["overnight"]) && has(&["you"]);
    if asks_what
        && gone
        && has(&["i", "my"])
        && has(&["did", "do", "done", "happened", "happen", "up"])
        && words.len() <= 12
    {
        return Some(Ask::WhileGone);
    }
    let at_it = [
        "what",
        "what's",
        "whats",
        "are",
        "is",
        "you",
        "paco",
        "working",
        "doing",
        "busy",
        "on",
        "with",
        "right",
        "now",
        "at",
        "the",
        "moment",
        "up",
        "to",
        "currently",
        "still",
        "your",
        "list",
        "to-do",
        "todo",
        "do",
        "in",
        "background",
        "anything",
        "have",
        "left",
        "got",
    ];
    if only(&at_it)
        && has(&["you", "your", "paco"])
        && (has(&["working", "busy"])
            || has(&["what", "what's", "whats"]) && has(&["doing"])
            || low.contains("you up to")
            || has(&["your"]) && (has(&["list"]) || to_dos))
    {
        return Some(Ask::WhatNow);
    }
    // Now what is about the user's own day.
    let my_day = [
        "what", "what's", "whats", "is", "do", "i", "have", "to", "today", "should", "need",
        "left", "on", "my", "the", "list", "to-do", "to-dos", "todo", "todos", "show", "me", "see",
        "tasks", "task", "for", "still", "open", "this", "week", "tomorrow", "got", "any", "all",
        "read", "are", "there", "be", "done", "s", "of", "a", "gotta", "must",
    ];
    if only(&my_day)
        && (to_dos && has(&["my", "me", "i"]) && !has(&["how"])
            || has(&["my"]) && has(&["tasks"]) && !has(&["open"]))
    {
        return Some(Ask::Mine);
    }
    // "Give me all my lists", in whatever words around it.
    let of_lists = [
        "show",
        "me",
        "my",
        "all",
        "the",
        "lists",
        "list",
        "which",
        "what",
        "do",
        "i",
        "have",
        "are",
        "is",
        "there",
        "see",
        "give",
        "of",
        "to",
        "let",
        "want",
        "can",
        "got",
        "any",
        "please",
        "read",
        "tell",
        "everything",
        "that",
        "you",
    ];
    if has(&["lists"]) && has(&["my", "i"]) && only(&of_lists) {
        return Some(Ask::Lists);
    }
    if let Some(list) = list_in(&low) {
        let verb = words.first()?;
        let file =
            low.contains("as a file") || low.contains("in a file") || low.contains("to a file");
        if file && ["save", "put", "write", "export", "keep"].contains(verb) {
            return Some(Ask::AsFile(list));
        }
        let clears = ["clear", "empty", "delete", "remove"].contains(verb) && words.len() <= 5
            || low.starts_with("throw away") && words.len() <= 6;
        if clears {
            return Some(Ask::Clear(list));
        }
    }
    if let Some(what) = after(&[
        "don't let me forget to ",
        "dont let me forget to ",
        "don't let me forget about ",
        "don't let me forget ",
        "dont let me forget ",
        "i have to remember to ",
        "i need to remember to ",
        "add a to-do: ",
        "add a todo: ",
        "add a to-do to ",
        "add a todo to ",
        "new to-do: ",
        "new todo: ",
        "to-do: ",
        "todo: ",
        "to do: ",
        "remind me to ",
        "remind me about ",
        "note to self: ",
        "note to self, ",
        "note to self ",
    ]) {
        return Some(Ask::Add(what));
    }
    // "Add renew passport to my todos"
    if let Some(rest) = after(&["add ", "put "]) {
        let ends = ["todos", "to-dos", "to dos", "tasks", "todo", "to-do"];
        let what = ends.iter().find_map(|end| {
            // The end is found without looking at capitals, and cut off the
            // text as it was typed.
            let rest = &rest[..rest.to_lowercase().strip_suffix(end)?.trim_end().len()];
            [" to my", " on my", " to the", " on the", " in my"]
                .iter()
                .find_map(|link| rest.strip_suffix(link))
        });
        if let Some(what) = what {
            return Some(Ask::Add(what.to_string()));
        }
    }
    let done = after(&[
        "i finished ",
        "i've finished ",
        "i'm done with ",
        "im done with ",
        "i am done with ",
        "done with ",
        "i did ",
        "check off ",
        "tick off ",
        "cross off ",
        "mark off ",
    ]);
    if let Some(what) = done {
        return Some(Ask::Finished(what));
    }
    let mark = after(&["mark "])?;
    let what = [" as done", " as finished", " done", " off"]
        .iter()
        .find_map(|end| mark.strip_suffix(end))?;
    Some(Ask::Finished(what.to_string()))
}

/// Returns the name of the list in a sentence: "my shopping list" gives
/// "shopping". None when no list is named. `low` is in small letters.
fn list_in(low: &str) -> Option<String> {
    let before = &low[..low.find(" list")?];
    let name = ["my ", "the "]
        .iter()
        .filter_map(|whose| before.rfind(whose).map(|at| &before[at + whose.len()..]))
        // The shortest name is the one that begins right before the word
        // "list".
        .min_by_key(|name| name.len())?;
    let fine = (1..=3).contains(&name.split_whitespace().count())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -".contains(c));
    fine.then(|| match name {
        "to do" | "todo" => TO_DO.to_string(),
        "groceries" | "grocery" => "shopping".to_string(),
        name => name.to_string(),
    })
}

/// Reads an answer that puts something off: "later", "ask me again tomorrow",
/// "not now, in an hour".
///
/// The outer None means that it is no such answer. The inner None means some
/// time, without saying when.
pub(super) fn later(text: &str, now: DateTime<Local>) -> Option<Option<DateTime<Local>>> {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let low = low.replace('\u{2019}', "'").replace(',', " ");
    let mut rest = low.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut said_so = false;
    // Takes such beginnings off one after the other, so the order is that in
    // which people say them. A plain "no" or "not now" by itself is no "later".
    for start in [
        "not now",
        "no",
        "maybe",
        "ask me again",
        "ask me",
        "ask again",
        "remind me again",
        "remind me",
        "do it",
        "do that",
        "let's do it",
        "let's do that",
        "i'll do it",
        "later",
        "another time",
        "some other time",
        "not yet",
    ] {
        if let Some(after) = rest.strip_prefix(start) {
            if after.is_empty() || after.starts_with(' ') {
                said_so |= ["later", "ask", "remind", "another", "some", "not yet"]
                    .iter()
                    .any(|w| start.starts_with(w));
                rest = after.trim().to_string();
            }
        }
    }
    match rest.as_str() {
        "" | "please" => said_so.then_some(None),
        "today" if said_so => Some(None),
        "tomorrow" => Some(Some(now + Duration::days(1))),
        "tonight" => Some(at_hour(now, 19)),
        "next week" => Some(Some(now + Duration::days(7))),
        "in a bit" | "in a while" | "in a minute" | "soon" => {
            Some(Some(now + Duration::minutes(30)))
        }
        time => {
            // Everything else is read by schedule.rs, as the time in a reminder
            // about "x". When more than "x" comes back as the thing to be
            // reminded of, some words were no time.
            let draft = schedule::understand(&format!("remind me to x {time}"))?;
            let whole = draft.request == "x" && draft.unclear.is_none();
            let due = draft.once(now).filter(|_| whole)?;
            Some(Some(due))
        }
    }
}

/// Returns the next moment with this hour: today, or tomorrow when it has
/// passed.
fn at_hour(now: DateTime<Local>, hour: u32) -> Option<DateTime<Local>> {
    let at = now.date_naive().and_hms_opt(hour, 0, 0)?;
    let at = at.and_local_timezone(Local).earliest()?;
    Some(if at > now { at } else { at + Duration::days(1) })
}

/// Returns a to-do as a line for the user, with its time when it has one.
fn shown(todo: &Todo) -> String {
    match todo.due {
        Some(due) => t!(
            "schedule.what_and_when",
            what = todo.text,
            when = schedule::When::Once(due).in_words()
        ),
        None => todo.text.clone(),
    }
}

/// Returns these to-dos as text, one on each line.
pub(super) fn lines(items: &[Todo]) -> String {
    items.iter().map(shown).collect::<Vec<_>>().join("\n")
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the to-do that these words are about, or None when none or more than
/// one fits.
///
/// The exact text wins. Else all words that count in one of the two have to be
/// in the other: "the report" is "finish the report".
pub(super) fn meant<'a>(all: &'a [Todo], said: &str) -> Option<&'a Todo> {
    let exact = all
        .iter()
        .find(|t| t.text.eq_ignore_ascii_case(said.trim()));
    if exact.is_some() {
        return exact;
    }
    let said = content_words(said);
    let mut fits = all.iter().filter(|todo| {
        let text = content_words(&todo.text);
        let has = |a: &[String], b: &[String]| a.iter().all(|w| b.iter().any(|t| same(t, w)));
        !said.is_empty() && !text.is_empty() && (has(&said, &text) || has(&text, &said))
    });
    let first = fits.next()?;
    fits.next().is_none().then_some(first)
}

/// Turns two sentences about a thing into one: "We're out of coffee, put it on
/// the shopping list" gives "add coffee to my shopping list". What "it" is
/// comes first there. Returns None for anything else.
///
/// `last` is the list that is meant when none is named.
pub(super) fn put_together(text: &str, last: Option<&str>) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    let low = text.to_lowercase().replace('\u{2019}', "'");
    if low.len() != text.len() {
        return None;
    }
    // Looks for the place between the two: a link, then a word like "add", then
    // a word like "it".
    let (at, len) = [", and ", ", so ", ", ", " and ", " so ", ". "]
        .iter()
        .flat_map(|link| low.match_indices(link))
        .map(|(at, link)| (at, link.len()))
        .find(|(at, len)| {
            let mut next = low[at + len..].split_whitespace();
            let verb = next.find(|w| !["please", "can", "could", "you"].contains(w));
            verb.is_some_and(|w| ["add", "put", "write", "stick"].contains(&w))
                && next
                    .next()
                    .is_some_and(|w| ["it", "them", "that", "this", "those", "these"].contains(&w))
        })?;
    // Who needs it, and that it is needed.
    const AROUND: &[&str] = &[
        "i", "i'm", "im", "we", "we're", "were", "we've", "i've", "am", "are", "is", "there",
        "there's", "theres", "have", "has", "had", "need", "needs", "want", "get", "buy", "out",
        "of", "ran", "run", "running", "low", "on", "no", "not", "any", "some", "more", "the", "a",
        "an", "to", "also", "oh", "still", "almost", "nearly", "all", "don't", "dont", "got",
        "must", "should", "really", "new", "short",
    ];
    const BEHIND: &[&str] = &[
        "left", "again", "too", "anymore", "is", "are", "gone", "empty", "out",
    ];
    let mut thing: Vec<&str> = text[..at].split_whitespace().collect();
    let bare = |w: &str| w.trim_matches(',').to_lowercase();
    while thing
        .first()
        .is_some_and(|w| AROUND.contains(&bare(w).as_str()))
    {
        thing.remove(0);
    }
    while thing
        .last()
        .is_some_and(|w| BEHIND.contains(&bare(w).as_str()))
    {
        thing.pop();
    }
    if thing.is_empty() || thing.len() > 6 {
        return None;
    }
    let to = &low[at + len..];
    let list = match list_in(to) {
        Some(list) => list,
        None if to.contains(" list") => last?.to_string(),
        None => return None,
    };
    Some(format!("add {} to my {list} list", thing.join(" ")))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns a reply that says what changed in the table, and remembers how to
    /// take it back.
    ///
    /// `about` names what was changed. `back` holds the rows as they were.
    pub(super) fn with_a_way_back(&mut self, says: &str, about: &str, back: &Back) -> Reply {
        let back = serde_json::to_string(back).unwrap_or_default();
        self.remember_change(
            says,
            about.into(),
            Vec::new(),
            vec![format!("{TODOS}{back}")],
        )
    }

    /// Does what was asked, and returns the reply. None means that it is about
    /// something else after all, for example when no to-do has such words.
    ///
    /// `text` is the whole sentence, to be said again when a private chat has to
    /// ask first whether it may write something down.
    pub(super) fn do_with_to_dos(
        &mut self,
        session: &mut Session,
        ask: Ask,
        text: &str,
    ) -> Option<Reply> {
        let keeps = matches!(ask, Ask::Add(_) | Ask::RemindOf(..));
        if keeps {
            if let Some(ask) = self.ask_to_write(session, || Later::Say(text.to_string())) {
                return Some(ask);
            }
        }
        Some(match ask {
            Ask::WhatNow => self.what_im_at(),
            Ask::WhileGone => self.what_i_did_alone(),
            Ask::Mine => self.what_they_have_to_do(),
            Ask::Add(what) => self.add_a_to_do(&what),
            Ask::Finished(what) => {
                let all = self.parts.todos.open().ok()?;
                let theirs: Vec<Todo> = all.into_iter().filter(Todo::is_theirs).collect();
                let todo = meant(&theirs, &what)?.clone();
                self.close(vec![todo], State::Done)
            }
            Ask::Drop(id) => {
                let todo = self.parts.todos.get(id).filter(|t| t.state.is_open())?;
                self.close(vec![todo], State::Dropped)
            }
            Ask::RemindOf(id, when) => self.remind_of(id, &when)?,
            Ask::Lists => {
                let all = self.parts.todos.lists().unwrap_or_default();
                if all.is_empty() {
                    return Some(Reply::say(t!("to_do.no_lists")));
                }
                all.iter().take(8).fold(
                    Reply::say(t!("to_do.your_lists", count = all.len())),
                    |reply, list| {
                        let label = capital(&t!("everyday.list", list = list));
                        reply.choice(label, format!("show my {list} list"))
                    },
                )
            }
            Ask::AsFile(list) => self.list_as_a_file(&list)?,
            Ask::Clear(list) => {
                if !self.parts.todos.has_list(&list) {
                    return None;
                }
                // The rows are read before they go, because they are the way
                // back.
                let rows = self.parts.todos.on_list(&list).unwrap_or_default();
                if let Err(e) = self.parts.todos.remove_list(&list) {
                    return Some(Reply::sorry(t!("everyday.i_couldnt_write_the_list", e = e)));
                }
                let back = Back {
                    rows,
                    removed_list: Some(list.clone()),
                    ..Back::default()
                };
                let says = t!("to_do.the_list_is_gone", list = list);
                self.with_a_way_back(&says, &t!("everyday.list", list = list), &back)
            }
        })
    }

    /// Marks these to-dos as done or dropped, and says so with a way back.
    pub(super) fn close(&mut self, all: Vec<Todo>, to: State) -> Reply {
        let what: Vec<String> = all.iter().map(|t| t.text.clone()).collect();
        let what = capital(&together(&what));
        for todo in &all {
            if let Err(e) = self.parts.todos.change(todo.clone(), to, "") {
                return Reply::sorry(t!("to_do.couldnt_change_it", e = e));
            }
        }
        let says = match (to, all.as_slice()) {
            (State::Done, [_]) => t!("to_do.is_done", what = what),
            (State::Done, _) => t!("to_do.are_done", what = what),
            (_, [one]) if !one.is_theirs() => t!("to_do.is_off", what = what),
            _ => t!("to_do.is_off_the_list", what = what),
        };
        let back = Back {
            rows: all,
            ..Back::default()
        };
        self.with_a_way_back(&says, t!("to_do.the_to_dos"), &back)
    }

    // -- lists --------------------------------------------------------------

    /// Returns what is on a list, or None when there is no such list.
    ///
    /// Lists were files once. When there is a file of that name and no list yet,
    /// its lines become the list, and the file stays as it is. A private chat
    /// takes nothing over, and neither is a file taken that is too long or has
    /// very long lines.
    pub(super) fn list(&self, list: &str) -> Option<Vec<Todo>> {
        if self.parts.todos.has_list(list) {
            return self.parts.todos.on_list(list).ok();
        }
        let text = std::fs::read_to_string(self.list_path(list)).ok()?;
        let items: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if items.len() > LONGEST_LIST
            || items.iter().any(|item| item.len() > 200)
            || self.is_private()
        {
            return None;
        }
        self.parts.todos.make_list(list).ok()?;
        for item in items {
            self.parts.todos.add(on_list(list, item)).ok()?;
        }
        self.parts.todos.on_list(list).ok()
    }

    /// Adds items to a list, and makes the list when there is none. `new` is
    /// true when they asked for a new list, and only changes what is said when
    /// there is one already.
    pub(super) fn add_to_list(
        &mut self,
        session: &mut Session,
        list: &str,
        items: Vec<String>,
        new: bool,
    ) -> Reply {
        let again = match items.is_empty() {
            true => format!("make a {list} list"),
            false => format!("add {} to my {list} list", items.join(", ")),
        };
        if let Some(ask) = self.ask_to_write(session, || Later::Say(again)) {
            return ask;
        }
        let before = self.list(list);
        let there = before.clone().unwrap_or_default();
        let is_there = |item: &String| there.iter().any(|t| t.text.eq_ignore_ascii_case(item));
        let (already, items): (Vec<String>, Vec<String>) = items.into_iter().partition(is_there);
        if items.is_empty() && before.is_some() {
            return match already.is_empty() {
                true => Reply::say(t!("everyday.you_have_a_list_already", list = list)),
                false => Reply::say(t!(
                    "everyday.is_on_it_already",
                    already = capital(&together(&already))
                )),
            }
            .details(lines(&there));
        }
        let mut back = Back::default();
        let wrote = (|| -> Result<(), String> {
            if self.parts.todos.make_list(list)? {
                back.made_list = Some(list.to_string());
            }
            for item in &items {
                back.added
                    .push(self.parts.todos.add(on_list(list, item))?.id);
            }
            Ok(())
        })();
        if let Err(e) = wrote {
            return Reply::sorry(t!("everyday.i_couldnt_write_the_list", e = e));
        }
        let says = match (&before, items.is_empty()) {
            (None, true) => t!("to_do.made_an_empty_list", list = list),
            (None, false) => t!("to_do.made_a_list", list = list, items = together(&items)),
            (Some(_), _) if new => t!(
                "everyday.you_had_a_list_already_so",
                list = list,
                items = together(&items)
            ),
            (Some(_), _) => t!("everyday.added", items = together(&items)),
        };
        let now = self.parts.todos.on_list(list).unwrap_or_default();
        let reply = self.with_a_way_back(&says, &t!("everyday.list", list = list), &back);
        match now.is_empty() {
            true => reply,
            false => reply.details(lines(&now)),
        }
    }

    /// Takes one item off a list. It must be clear from `item` which one is
    /// meant.
    pub(super) fn off_the_list(&mut self, list: &str, item: &str) -> Reply {
        let Some(there) = self.list(list) else {
            return Reply::say(t!("everyday.you_dont_have_a_list_yet", list = list));
        };
        let Some(todo) = meant(&there, item).cloned() else {
            return Reply::say(t!("everyday.i_dont_see_on_it", item = item)).details(lines(&there));
        };
        let says = t!("everyday.is_off_the_list", item = capital(&todo.text));
        let back = Back {
            rows: vec![todo.clone()],
            ..Back::default()
        };
        // Off a shopping list is bought, and off a to-do list is done.
        if let Err(e) = self.parts.todos.change(todo, State::Done, "") {
            return Reply::sorry(t!("everyday.i_couldnt_write_the_list", e = e));
        }
        let now = self.parts.todos.on_list(list).unwrap_or_default();
        self.with_a_way_back(&says, &t!("everyday.list", list = list), &back)
            .details(lines(&now))
    }

    /// Shows a list. When there is none, a document with that name is opened
    /// instead, or making the list is offered.
    pub(super) fn show_list(&mut self, list: &str) -> Reply {
        if list == TO_DO {
            return self.what_they_have_to_do();
        }
        // A document of theirs can be called a list as well.
        if !self.parts.todos.has_list(list) && !self.list_path(list).exists() {
            if let Some(hit) = self.one_called(&t!("everyday.list", list = list)) {
                let name = crate::core::paths::friendly(&hit);
                return self.launch_target(&name, &hit.to_string_lossy());
            }
        }
        match self.list(list) {
            None => Reply::say(t!("everyday.you_dont_have_a_list_yet", list = list))
                .choice(t!("everyday.make_one"), format!("make a {list} list")),
            Some(items) if items.is_empty() => {
                Reply::say(t!("everyday.your_list_is_empty", list = list))
            }
            Some(items) => {
                let says = t!("everyday.on_your_list", count = items.len(), list = list);
                Reply::say(says).details(lines(&items)).choice(
                    t!("to_do.save_as_a_file"),
                    format!("save my {list} list as a file"),
                )
            }
        }
    }

    /// Writes a list into a file, one item on each line. Returns None when
    /// there is no such list.
    fn list_as_a_file(&mut self, list: &str) -> Option<Reply> {
        let items = self.list(list)?;
        let path = self.list_path(list);
        let before = std::fs::read_to_string(&path).ok();
        // There is something with that name that can't be read, so it isn't
        // replaced.
        if before.is_none() && path.exists() {
            let path = crate::core::paths::friendly(&path);
            return Some(Reply::sorry(t!("everyday.i_cant_read", path = path)));
        }
        let now: String = items
            .iter()
            .map(|item| format!("{}\n", shown(item)))
            .collect();
        let shown = crate::core::paths::friendly(&path);
        let says = t!("to_do.saved_as", path = shown);
        let reply = self.write_list(&path, before.as_deref(), &now, &says);
        Some(reply.choice(t!("everyday.open_it"), format!("open {shown}")))
    }

    // -- theirs ---------------------------------------------------------------

    /// Puts something on the to-do list, with buttons for a reminder. What is
    /// on it already is not added twice.
    fn add_a_to_do(&mut self, what: &str) -> Reply {
        let what = what.trim().trim_end_matches('.');
        let mut back = Back::default();
        let added = (|| -> Result<Todo, String> {
            // Take over a file with that name first.
            if self.list(TO_DO).is_none() && self.parts.todos.make_list(TO_DO)? {
                back.made_list = Some(TO_DO.to_string());
            }
            let there = self.parts.todos.on_list(TO_DO)?;
            match there
                .into_iter()
                .find(|t| t.text.eq_ignore_ascii_case(what))
            {
                Some(todo) => Ok(todo),
                None => {
                    let todo = self.parts.todos.add(on_list(TO_DO, what))?;
                    back.added.push(todo.id);
                    Ok(todo)
                }
            }
        })();
        let todo = match added {
            Ok(todo) => todo,
            Err(e) => return Reply::sorry(t!("everyday.i_couldnt_write_the_list", e = e)),
        };
        let says = t!("to_do.its_on_your_list", what = capital(&todo.text));
        let reply = self.with_a_way_back(&says, t!("to_do.the_to_dos"), &back);
        // What to press comes before the way back.
        let undo = reply.choices.clone();
        let mut reply = Reply {
            choices: Vec::new(),
            ..reply
        };
        for (label, when) in [
            (t!("to_do.in_an_hour"), "in 1 hour"),
            (t!("to_do.tomorrow_at_9"), "tomorrow at 9 am"),
        ] {
            reply = reply.choice(label, format!("remind me about to-do {} {when}", todo.id));
        }
        reply.choices.extend(undo);
        reply
    }

    /// Sets when to remind of a to-do. Returns None when there is no such one,
    /// or when `when` is no time.
    fn remind_of(&mut self, id: i64, when: &str) -> Option<Reply> {
        let todo = self.parts.todos.get(id).filter(|t| t.state.is_open())?;
        let draft = schedule::understand(&format!("remind me to x {when}"))?;
        let due = draft.once(Local::now())?;
        let back = Back {
            rows: vec![todo.clone()],
            ..Back::default()
        };
        let todo = Todo {
            due: Some(due),
            ..todo
        };
        let says = t!(
            "schedule.ill_remind_you",
            in_words = schedule::When::Once(due).in_words(),
            request = todo.text
        );
        Some(match self.parts.todos.keep(&todo) {
            Ok(()) => self.with_a_way_back(&says, t!("to_do.the_to_dos"), &back),
            Err(e) => Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e)),
        })
    }

    /// Shows the to-do list and the reminders until the end of today, with
    /// buttons to check off the first four.
    fn what_they_have_to_do(&mut self) -> Reply {
        let items = self.list(TO_DO).unwrap_or_default();
        let today = Local::now().date_naive();
        let reminders = self.plans().into_iter().filter(|todo| {
            todo.kind == Kind::Remind && todo.due.is_some_and(|due| due.date_naive() <= today)
        });
        let reminders: Vec<String> = reminders.map(|todo| shown(&todo)).collect();
        let mut all: Vec<String> = items.iter().map(shown).collect();
        let says = match (items.len(), reminders.is_empty()) {
            (0, true) => return Reply::say(t!("to_do.nothing_to_do")),
            (0, false) => t!("to_do.only_reminders", count = reminders.len()),
            (n, _) => t!("everyday.on_your_list", count = n, list = TO_DO),
        };
        all.extend(reminders);
        items
            .iter()
            .take(4)
            .fold(Reply::say(says).details(all.join("\n")), |reply, item| {
                let what = shorten(&item.text, 30);
                reply.choice(
                    t!("to_do.done_with", what = what),
                    format!("check off {}", item.text),
                )
            })
    }

    // -- mine -----------------------------------------------------------------

    /// Tells what Paco is at, what waits for an answer and what is planned,
    /// with buttons to drop the first four. A download is told as well.
    fn what_im_at(&mut self) -> Reply {
        let all = self.parts.todos.open().unwrap_or_default();
        let mut said = Vec::new();
        let mut mine: Vec<&Todo> = Vec::new();
        for todo in all.iter().filter(|t| !t.is_theirs()) {
            let what = &todo.text;
            let line = match (todo.kind, todo.state) {
                (Kind::Remind, _) => continue,
                (_, State::Doing) => t!("to_do.at_it_now", what = what),
                (Kind::Unfinished, _) => t!("to_do.stopped_partway", what = what),
                (Kind::Later, State::Open) => {
                    t!("to_do.i_come_back_to", what = shown(todo))
                }
                (_, State::Waiting) => t!("to_do.waits_for_you", what = what),
                (Kind::Do, _) => schedule::in_words(todo),
                _ => continue,
            };
            said.push(line);
            mine.push(todo);
        }
        let download = self.download_in_words();
        if mine.is_empty() {
            return match download {
                Some(download) => Reply::say(download),
                None => Reply::say(t!("to_do.im_at_nothing"))
                    .choice(t!("schedule.whats_planned"), "what's planned"),
            };
        }
        let says = t!("to_do.on_my_list", count = mine.len());
        let says = match download {
            Some(download) => format!("{download} {says}"),
            None => says,
        };
        mine.iter()
            .take(4)
            .fold(Reply::say(says).details(said.join("\n")), |reply, todo| {
                let what = shorten(&todo.text, 30);
                reply.choice(
                    t!("to_do.drop", what = what),
                    format!("drop to-do {}", todo.id),
                )
            })
    }

    /// Tells what Paco did while nobody was there. When it isn't known since
    /// when, it is the last 12 hours.
    fn what_i_did_alone(&mut self) -> Reply {
        let since = self
            .away_since
            .unwrap_or_else(|| Local::now() - Duration::hours(12));
        let runs = self.parts.todos.runs_since(since).unwrap_or_default();
        let now = Local::now();
        let mut lines: Vec<String> = runs
            .iter()
            .map(|run| {
                let at = said_at::beside(run.at.timestamp(), now, self.counts_to_24);
                let outcome = shorten(&run.outcome.replace('\n', " "), 160);
                t!(
                    "to_do.i_did_at",
                    at = at,
                    what = run.text,
                    outcome = outcome
                )
                .trim_end()
                .to_string()
            })
            .collect();
        if lines.is_empty() {
            return Reply::say(t!("to_do.i_did_nothing_alone"));
        }
        // The newest is what someone comes back to.
        lines.reverse();
        if lines.len() == 1 {
            return Reply::say(lines.remove(0));
        }
        let says = t!("to_do.i_did_alone", count = lines.len(), last = lines[0]);
        Reply::say(says).details(lines[1..].join("\n"))
    }

    /// Notes that someone is here now. When the last word was long ago, they
    /// were away since then.
    ///
    /// The time is also kept in the memory, for after a restart.
    pub(super) fn someone_is_here(&mut self) {
        const KEY: &str = "last here";
        if self.by_menu {
            return;
        }
        let now = Local::now();
        let last = self.last_here.or_else(|| {
            let kept = self.parts.memory.get_value(KEY).ok()??;
            Some(
                DateTime::parse_from_rfc3339(&kept)
                    .ok()?
                    .with_timezone(&Local),
            )
        });
        if let Some(last) = last.filter(|last| now - *last > AWAY) {
            self.away_since = Some(last);
        }
        self.last_here = Some(now);
        if !self.is_private() {
            // Nothing breaks when this isn't kept.
            let _ = self.parts.memory.set(KEY, &now.to_rfc3339());
        }
    }

    /// Returns one thing for the hello: a question that waits, or else what was
    /// done while they were away. None when there is neither.
    pub(super) fn what_waits_on_my_list(&self) -> Option<String> {
        if self.is_private() || self.settings.paco.brings_up == BringsUp::WhenAsked {
            return None;
        }
        let topic = Topic::all(Subject::Unfinished);
        let all = self.parts.todos.open().ok()?;
        let waiting = all.iter().find(|todo| {
            todo.state == State::Waiting && todo.tries == 0 && self.may_bring_up(&topic, true)
        });
        if let Some(todo) = waiting {
            // Once is enough. After that it is on my list.
            let seen = Todo {
                tries: 1,
                ..todo.clone()
            };
            self.parts.todos.keep(&seen).ok()?;
            self.asked_about.set(Some(todo.id));
            return Some(match (todo.kind, todo.outcome.is_empty()) {
                (Kind::Later, true) => t!("to_do.do_it_now", what = todo.text),
                (_, true) => t!("to_do.do_it_now", what = todo.text),
                (_, false) => t!("to_do.shall_i_after_all", why = todo.outcome),
            });
        }
        let since = self.last_here.filter(|last| Local::now() - *last > AWAY)?;
        let runs = self.parts.todos.runs_since(since).ok()?;
        let done: Vec<&str> = runs
            .iter()
            .filter(|r| r.ok)
            .map(|r| r.text.as_str())
            .collect();
        match done.as_slice() {
            [] => None,
            [one] => Some(t!("to_do.while_you_were_away_one", what = shorten(one, 60))),
            many => Some(t!("to_do.while_you_were_away", count = many.len())),
        }
    }

    /// Handles an answer to a question from Paco's list: later, no or yes.
    /// Returns None when no question was asked or the text answers none.
    ///
    /// A yes does what the to-do says, as if the user had typed it.
    pub(super) fn about_my_list(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let id = self.asked_about.take()?;
        let todo = self.parts.todos.get(id).filter(|t| t.state.is_open())?;
        if let Some(when) = later(text, Local::now()) {
            return Some(self.come_back_to(Todo { tries: 0, ..todo }, when));
        }
        let answer = confirmation(text)?;
        self.brought_up.take();
        match answer {
            Confirmation::No => {
                if let Err(e) = self.parts.todos.change(todo, State::Dropped, "") {
                    self.log("WARN", &format!("a to-do stays: {e}"));
                }
                Some(Reply::say(t!("speaking_up.okay_ill_leave_it")))
            }
            _ => {
                let (what, kind) = (todo.text.clone(), todo.kind);
                if let Err(e) = self.parts.todos.change(todo, State::Done, "") {
                    self.log("WARN", &format!("a to-do stays: {e}"));
                }
                if kind == Kind::Unfinished {
                    return Some(self.explain_failure(session, false, progress));
                }
                Some(self.answer(session, &what, progress))
            }
        }
    }

    /// Handles "later" as the answer to a question. It isn't a no, so the
    /// request is kept. Returns None when it isn't such an answer.
    pub(super) fn answer_later(&mut self, text: &str) -> Option<Reply> {
        let when = later(text, Local::now())?;
        // What was asked for, before the question and any small answers.
        let mut said = self.turns.iter().rev().filter(|turn| turn.role == "user");
        // The "later" itself may be in the chat already, and is no request.
        if self.kept_request {
            said.next();
        }
        let request = said
            .map(|turn| turn.text.clone())
            .find(|said| confirmation(said).is_none() && said.parse::<u32>().is_err())?;
        if self.is_private() {
            return Some(Reply::say(t!("to_do.later_in_private")));
        }
        Some(self.come_back_to(Todo::new(Kind::Later, &request), when))
    }

    /// Keeps a to-do for later, new or already there, and says when Paco comes
    /// back to it. Without a time it is due in 3 hours and has less weight.
    fn come_back_to(&mut self, todo: Todo, when: Option<DateTime<Local>>) -> Reply {
        let what = shorten(&todo.text, 60);
        let todo = Todo {
            kind: Kind::Later,
            state: State::Open,
            outcome: String::new(),
            // Without a time it is no more than a question for another day.
            weight: i64::from(when.is_some()),
            due: Some(when.unwrap_or_else(|| Local::now() + Duration::hours(3))),
            ..todo
        };
        let kept = match todo.id {
            0 => self.parts.todos.add(todo),
            _ => self.parts.todos.keep(&todo).map(|()| todo),
        };
        match (kept, when) {
            (Ok(_), Some(due)) => Reply::say(t!(
                "to_do.ill_come_back_at",
                what = what,
                when = schedule::When::Once(due).in_words()
            )),
            (Ok(_), None) => Reply::say(t!("to_do.ill_come_back", what = what)),
            (Err(e), _) => Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e)),
        }
    }
}

/// Returns a new item for this list. It is not in the table yet.
fn on_list(list: &str, item: &str) -> Todo {
    Todo {
        list: Some(list.to_string()),
        ..Todo::new(Kind::Item, item)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Each question or order is read right, and similar sentences about other
    /// things are not taken.
    #[test]
    fn reads_what_is_asked_about_lists_and_to_dos() {
        let list = |name: &str| name.to_string();
        for (text, ask) in [
            ("What are you working on?", Ask::WhatNow),
            ("what are you doing right now", Ask::WhatNow),
            ("are you busy?", Ask::WhatNow),
            ("what's on your list?", Ask::WhatNow),
            ("what did you do while I was gone?", Ask::WhileGone),
            ("did anything happen while i was asleep", Ask::WhileGone),
            ("what do I have to do today?", Ask::Mine),
            ("what's on my to-do list", Ask::Mine),
            ("show my todos", Ask::Mine),
            (
                "don't let me forget to buy stamps",
                Ask::Add("buy stamps".into()),
            ),
            ("Remind me to call Ann", Ask::Add("call Ann".into())),
            ("i finished the report", Ask::Finished("the report".into())),
            (
                "mark the report as done",
                Ask::Finished("the report".into()),
            ),
            (
                "save my shopping list as a file",
                Ask::AsFile(list("shopping")),
            ),
            ("clear my packing list", Ask::Clear(list("packing"))),
            ("drop to-do 12", Ask::Drop(12)),
        ] {
            assert_eq!(understand(text), Some(ask), "{text}");
        }
        for text in [
            "what are you",
            "what can you do",
            "what is the weather doing today",
            "how do i do that",
            "what did i do yesterday",
            "open my tasks folder",
            "delete the list of files.txt",
            "show me what you ran",
            "what should i do about the noise",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    /// "Later" and times are read as putting off, and a plain no or yes is not.
    #[test]
    fn later_is_no_no() {
        let now = Local::now();
        let hours =
            |text: &str| later(text, now).map(|when| when.map(|at| (at - now).num_minutes()));
        assert_eq!(hours("later"), Some(None));
        assert_eq!(hours("not now, later"), Some(None));
        assert_eq!(hours("ask me again in an hour"), Some(Some(60)));
        assert_eq!(hours("in 20 minutes"), Some(Some(20)));
        assert_eq!(hours("tomorrow"), Some(Some(24 * 60)));
        for text in [
            "no",
            "not now",
            "yes",
            "leave it",
            "see you later alligator",
            "what's up",
        ] {
            assert_eq!(hours(text), None, "{text}");
        }
    }
}

// END OF FILE
