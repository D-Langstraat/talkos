//! "When I type 1234, list my mp3 files": words of the person's own that stand
//! for something else they could have said.
//!
//! A shortcut is a row in the same table as the plans, with other words where
//! a plan has a time. What it does goes through the same door as something that
//! is typed, so it never may more than its steps would by themselves. It is
//! matched letter for letter, without a model, and only the person's own
//! sentence makes one.

use super::bash_or_talk::{self, Read};
use super::claims;
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::menu::{self, Row};
use super::reply::Reply;
use super::schedule::When;
use super::taught::in_words;
use super::understand::understand as intent_of;
use crate::core::text::shorten;
use crate::core::todos::{Back, Kind, State, Todo};
use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// These words, and what they stand for. Empty when that wasn't said.
    Make(String, String),
    List,
    Remove(String),
    RemoveAll,
}

/// Between "when" and the words.
const WHEN: &[&str] = &[
    "when",
    "whenever",
    "if",
    "anytime",
    "once",
    "every time",
    "each time",
    "any time",
    "next time",
    "as soon as",
];
const TYPES: &[&str] = &[
    "type",
    "say",
    "send",
    "press",
    "enter",
    "write",
    "hit",
    "tell",
    "text",
    "message",
    "punch",
    "input",
    "put",
    "use",
    "give",
    "just say",
    "just type",
    "only type",
    "only say",
];
/// What the words may be called, right before them.
const CALLED: &[&str] = &[
    "you", "u", "ya", "in", "just", "only", "the", "a", "message", "messege", "msg", "number",
    "code", "word", "words", "letter", "letters", "phrase", "key", "text", "shortcut",
];
/// In front of what has to be done.
const LEADS: &[&str] = &[
    "i want you to",
    "i'd like you to",
    "id like you to",
    "i would like you to",
    "i need you to",
    "i want u to",
    "you should",
    "you have to",
    "you need to",
    "you must",
    "you can",
    "you",
    "please",
    "then",
    "do this",
    "do",
    "just",
    "go ahead and",
    "that means",
    "it means",
    "i mean",
    "i mean that you should",
    "i mean you should",
    "it should",
    "make it",
    "have it",
    "that should",
    "can you",
    "could you",
    "will you",
    "and",
    "to",
    "so",
    "that",
    "run",
];
/// It says that there is something, and not what.
const VAGUE: &[&str] = &[
    "do something",
    "something",
    "do something specific",
    "something specific",
    "do a thing",
    "do something special",
    "something special",
    "do something for me",
    "do that",
    "do it",
    "that",
    "it",
    "do this",
    "this",
];
const LIST: &[&str] = &[
    "what are my shortcuts",
    "what shortcuts do i have",
    "show my shortcuts",
    "my shortcuts",
    "list my shortcuts",
    "show me my shortcuts",
    "shortcuts",
    "what are the shortcuts",
    "do i have any shortcuts",
    "do i have shortcuts",
    "which shortcuts do i have",
    "show shortcuts",
    "list shortcuts",
];

/// How the words are compared: without case, and without a mark at the end.
pub(super) fn key(words: &str) -> String {
    let low = words.trim().to_lowercase().replace('\u{2019}', "'");
    let bare = low.trim_end_matches(['.', '!', '?', ',', ' ']);
    let bare = if bare.is_empty() { low.trim() } else { bare };
    bare.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_quotes(text: &str) -> &str {
    text.trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}', '\u{2018}', '`'])
        .trim_matches('\'')
        .trim()
}

/// The rest after a start, whatever the case and wherever the spaces fell:
/// "i wan tyou to". Only whole words of the text are taken off.
fn after_loosely<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let wanted: Vec<char> = start.chars().filter(|c| c.is_alphanumeric()).collect();
    let mut at = 0;
    for (i, c) in text.char_indices() {
        if at == wanted.len() {
            return (!c.is_alphanumeric()).then(|| text[i..].trim_start_matches([' ', ',', ':']));
        }
        if c.is_alphanumeric() {
            if c.to_lowercase().next() != Some(wanted[at]) {
                return None;
            }
            at += 1;
        } else if !" ,'\u{2019}:".contains(c) {
            return None;
        }
    }
    (at == wanted.len()).then_some("")
}

fn off(text: &str, starts: &[&str]) -> String {
    let mut starts: Vec<&str> = starts.to_vec();
    starts.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut text = text.trim().trim_start_matches([',', ':', ' ']);
    while let Some(rest) = starts.iter().find_map(|start| after_loosely(text, start)) {
        text = rest;
    }
    text.trim().to_string()
}

/// "When I send you the message ": how long that is, when it stands here.
fn trigger_at(text: &str) -> Option<usize> {
    let rest = WHEN
        .iter()
        .filter_map(|w| after_loosely(text, w))
        .min_by_key(|rest| rest.len())?;
    let rest = after_loosely(rest, "i")?;
    let rest = TYPES
        .iter()
        .filter_map(|w| after_loosely(rest, w))
        .min_by_key(|rest| rest.len())?;
    let mut left = rest;
    while let Some(less) = CALLED
        .iter()
        .find_map(|w| after_loosely(left, w).filter(|rest| !rest.is_empty()))
    {
        left = less;
    }
    Some(text.len() - left.len())
}

/// Where a trigger begins in here, and where its words begin.
pub(super) fn find_trigger(text: &str) -> Option<(usize, usize)> {
    let starts = std::iter::once(0).chain(text.match_indices(' ').map(|(at, _)| at + 1));
    starts
        .filter(|at| text.is_char_boundary(*at))
        .find_map(|at| trigger_at(&text[at..]).map(|len| (at, at + len)))
}

/// The words of a shortcut and what comes after them.
fn split_words(text: &str, makes_sense: &dyn Fn(&str) -> bool) -> Option<(String, String)> {
    let text = text.trim();
    for (open, close) in [
        ('"', '"'),
        ('\'', '\''),
        ('\u{201c}', '\u{201d}'),
        ('`', '`'),
    ] {
        if let Some((words, rest)) = text
            .strip_prefix(open)
            .and_then(|inside| inside.split_once(close))
        {
            return Some((words.trim().to_string(), rest.to_string()));
        }
    }
    let ends: Vec<usize> = text
        .match_indices([' ', ',', ':'])
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect();
    // A comma, or words that only lead to what has to be done.
    let clear = ends.iter().copied().find(|end| {
        let rest = &text[*end..];
        rest.starts_with([',', ':'])
            || [
                "i want you to",
                "i'd like you to",
                "id like you to",
                "i need you to",
                "you should",
                "you have to",
                "run",
                "then",
                "that means",
                "it means",
                "i mean",
                "please",
                "it should",
                "i want u to",
                "can you",
                "make it",
            ]
            .iter()
            .any(|lead| after_loosely(rest.trim_start(), lead).is_some())
    });
    let end = clear.or_else(|| {
        ends.iter()
            .copied()
            .filter(|end| *end > 0)
            .find(|end| makes_sense(text[*end..].trim()))
    });
    match end {
        Some(end) if end > 0 => Some((text[..end].trim().to_string(), text[end..].to_string())),
        // Only the words, and nothing about what they do.
        _ if text.split_whitespace().count() == 1 => Some((text.to_string(), String::new())),
        _ => None,
    }
}

/// What has to be done, without the talk around it.
fn action(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for part in text.split([',', ';', '.']).map(str::trim) {
        // "Can you do that when I press 1234?" says it all once more.
        let part = match find_trigger(part) {
            Some((at, _)) => &part[..at],
            None => part,
        };
        let part = off(part.trim_end_matches(['?', '!', ' ']), LEADS);
        let low = key(&part);
        if !part.is_empty() && !VAGUE.contains(&low.as_str()) {
            parts.push(part);
        }
    }
    parts.join(", ")
}

pub(super) fn understand(text: &str, makes_sense: &dyn Fn(&str) -> bool) -> Option<Wish> {
    let text = text.trim();
    if text.len() > 600 || text.contains('\n') {
        return None;
    }
    let low = key(text);
    if LIST.contains(&low.as_str()) {
        return Some(Wish::List);
    }
    if let Some(wish) = removes(&low) {
        return Some(wish);
    }
    if let Some((at, words_at)) = find_trigger(text) {
        let before = action(&text[..at]);
        let (words, after) = match before.is_empty() {
            true => split_words(&text[words_at..], makes_sense)?,
            // "List my mp3 files when I type 1234"
            false => (text[words_at..].to_string(), String::new()),
        };
        let does = match before.is_empty() {
            true => action(&after),
            false => before,
        };
        // "What happens when I type sudo", "if I say yes, does it matter"
        const QUESTIONS: &[&str] = &[
            "what", "why", "how", "does", "did", "do", "will", "would", "is", "are", "who", "can",
            "should", "which", "where", "when", "nothing", "it", "he", "they", "i", "there",
        ];
        let first = key(&does);
        let first = first.split(' ').next().unwrap_or_default();
        if QUESTIONS.contains(&first) && !makes_sense(&does) {
            return None;
        }
        // "When I say soon I mean next week" explains a word, and asks for
        // nothing.
        let explains = after_loosely(after.trim(), "i mean").is_some();
        if explains && !makes_sense(&does) {
            return None;
        }
        return made(&words, &does);
    }
    // "Make 1234 a shortcut for my mp3 files", "1234 should open firefox".
    for (between, starts) in [
        (" a shortcut for ", &["make", "set", "let", "use"][..]),
        (" the shortcut for ", &["make", "set", "let", "use"]),
        (
            " as a shortcut for ",
            &["make", "set", "use", "save", "add"],
        ),
        (" as a shortcut to ", &["make", "set", "use", "save", "add"]),
        (" a shortcut to ", &["make", "set", "let", "use"]),
        (" as shorthand for ", &["use"]),
    ] {
        if let Some(at) = low
            .find(between)
            .filter(|_| low.len() == text.trim_end_matches(['.', '!', '?', ',', ' ']).len())
        {
            let words = off(&text[..at], starts);
            // "Change the shortcut for screenshots" is about a key.
            if words == text[..at].trim() {
                continue;
            }
            return made(&words, &action(&text[at + between.len()..]));
        }
    }
    let named = ["shortcut", "short cut"].iter().any(|w| low.contains(w));
    if named {
        let rest = off(
            text,
            &[
                "make",
                "create",
                "add",
                "set up",
                "set",
                "new",
                "i want",
                "a",
                "me",
                "please",
                "can you",
                "could you",
                "define",
            ],
        );
        let rest = after_loosely(&rest, "shortcut").map(|r| {
            off(
                r,
                &[
                    "called",
                    "named",
                    "for",
                    "that says",
                    "where",
                    "so",
                    "that when i type",
                ],
            )
        })?;
        let (words, after) = split_words(&rest, makes_sense)?;
        return made(
            &words,
            &action(&off(&after, &["that", "which", "to", "for", "opens"])),
        );
    }
    None
}

fn made(words: &str, does: &str) -> Option<Wish> {
    let words = without_quotes(words.trim().trim_end_matches(['?', '!', '.', ',']));
    if words.is_empty() || words.len() > 80 || words.split_whitespace().count() > 8 {
        return None;
    }
    Some(Wish::Make(
        words.to_string(),
        without_quotes(does).to_string(),
    ))
}

fn removes(low: &str) -> Option<Wish> {
    let rest = [
        "remove",
        "delete",
        "forget",
        "drop",
        "get rid of",
        "cancel",
        "clear",
    ]
    .iter()
    .find_map(|verb| low.strip_prefix(verb)?.strip_prefix(' '))?;
    if [
        "all my shortcuts",
        "all shortcuts",
        "my shortcuts",
        "the shortcuts",
        "every shortcut",
    ]
    .contains(&rest)
    {
        return Some(Wish::RemoveAll);
    }
    let rest = rest.trim_start_matches("the ").trim_start_matches("my ");
    let name = rest
        .strip_prefix("shortcut ")
        .or_else(|| rest.strip_suffix(" shortcut"))?;
    let name = name.strip_prefix("for ").unwrap_or(name);
    Some(Wish::Remove(key(without_quotes(name))))
}

pub(super) fn is_a_shortcut(todo: &Todo) -> bool {
    todo.state.is_open() && matches!(todo.repeat, Some(When::Said { .. }))
}

pub(super) fn words_of(todo: &Todo) -> &str {
    match &todo.repeat {
        Some(When::Said { words }) => words,
        _ => "",
    }
}

/// "Print good morning everyone" as a step: the words are what was asked for,
/// and they are here already. `knows` tells whether it is an order for
/// something else, like "show the weather".
pub(super) fn words_to_say(step: &str, knows: &dyn Fn(&str) -> bool) -> Option<String> {
    const SAYS: &[&str] = &[
        "answer with",
        "reply with",
        "respond with",
        "answer",
        "reply",
        "respond",
        "print out",
        "print",
        "say",
        "write",
        "tell me",
    ];
    /// These begin the name of a thing, and that thing is somewhere.
    const NAMES: &[&str] = &[
        "a",
        "an",
        "the",
        "my",
        "our",
        "your",
        "this",
        "that",
        "these",
        "those",
        "it",
        "them",
        "all",
        "every",
        "each",
        "some",
        "what",
        "how",
        "when",
        "where",
        "who",
        "which",
        "why",
        "whether",
        "if",
        "about",
        "to",
        "in",
        "on",
        "out",
        "me",
        "today",
        "today's",
        "something",
        "down",
    ];
    let step = step.trim();
    let low = step.to_lowercase();
    let verb = SAYS.iter().find(|verb| {
        let rest = low.strip_prefix(**verb);
        rest.is_some_and(|rest| rest.starts_with([' ', ':']))
    })?;
    let rest = step.get(verb.len()..)?.trim_start_matches([' ', ':']);
    let words = without_quotes(rest);
    let quoted = words.len() < rest.len() || low[verb.len()..].starts_with(':');
    let first = words.split_whitespace().next()?.to_lowercase();
    let is_a_file = || {
        words
            .split_whitespace()
            .any(|w| w.contains('/') || has_an_ending(w))
    };
    let plain = !NAMES.contains(&first.as_str()) && !is_a_file() && !knows(step);
    (quoted || plain).then(|| words.to_string())
}

/// "report.pdf", and not "Hello."
fn has_an_ending(word: &str) -> bool {
    let end = word
        .rsplit_once('.')
        .map(|(_, end)| end)
        .unwrap_or_default();
    (2..=4).contains(&end.len()) && end.chars().all(char::is_alphanumeric)
}

impl Assistant {
    pub(super) fn shortcuts(&self) -> Vec<Todo> {
        let all = self.parts.todos.open().unwrap_or_default();
        all.into_iter().filter(is_a_shortcut).collect()
    }

    /// Whether a line could have been typed by itself: a command, or something
    /// that is understood.
    fn could_be_said(&self, text: &str) -> bool {
        let first = text.split_whitespace().next().unwrap_or_default();
        !first.is_empty()
            && (intent_of(text).is_some()
                || matches!(
                    bash_or_talk::read_here(text, &(self.parts.apps)()),
                    Read::Bash { .. }
                )
                || super::everyday::understand(text).is_some()
                || self.knows(text))
    }

    pub(super) fn does_that_in_so_many_words(&self, text: &str) -> bool {
        let apps = (self.parts.apps)();
        let bash = matches!(bash_or_talk::read_here(text, &apps), Read::Bash { .. });
        // "Tea time" opens a setup of that name, and there may be none.
        let no_such_setup = super::setups::understand(text).is_some_and(|(name, wish)| {
            matches!(wish, super::setups::Wish::Open { sure: false })
                && !self.parts.setups.all().contains_key(&name)
        });
        let reading = super::reading::of(text).filter(|_| !no_such_setup);
        bash || reading.is_some_and(|r| super::reading::left_anywhere(text, &r).is_empty())
    }

    pub(super) fn wants_a_shortcut(&self, text: &str) -> Option<Wish> {
        understand(text, &|rest| self.could_be_said(rest))
    }

    /// What was typed is one of theirs. While an answer is waited for, it is
    /// that answer instead.
    pub(super) fn by_shortcut(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.in_a_shortcut || session.pending.is_some() || session.asked_to_pick {
            return None;
        }
        let said = key(text);
        let row = self.shortcuts().into_iter().find(|todo| {
            // "Open tunes", when tunes opens Spotify.
            let does = key(&todo.text);
            let verb = does.split(' ').next().unwrap_or_default();
            let words = key(words_of(todo));
            let after = |verb: &str| said.strip_prefix(verb).map(str::trim_start);
            said == words
                || after(verb) == Some(words.as_str())
                || after("open ") == Some(words.as_str())
        })?;
        session.choices.clear();
        self.in_a_shortcut = true;
        let steps: Vec<&str> = row.text.split('\n').collect();
        let mut whole: Option<Reply> = None;
        let several = steps.len() > 1;
        for step in steps {
            let mut one = match words_to_say(step, &|text| self.knows(text)) {
                Some(words) => Reply::say(words),
                None => self.answer(session, step, progress),
            };
            // How it is now. What each one does besides is for whoever asks
            // for that one alone, and may be over by the last step.
            if several && one.ok && !one.asks && one.word.is_some() {
                if let Some(first) = claims::sentences(&one.text).first() {
                    one.text = first.trim().to_string();
                }
            }
            whole = Some(match whole {
                None => one,
                Some(before) => before.and_then(one),
            });
            // What it asks comes first.
            if session.pending.is_some() {
                break;
            }
        }
        self.in_a_shortcut = false;
        self.was_about_these(words_of(&row));
        whole
    }

    pub(super) fn do_with_shortcuts(&mut self, session: &mut Session, wish: Wish) -> Reply {
        // "Undo that" is about this now.
        session.just_planned = None;
        match wish {
            Wish::Make(words, does) if does.is_empty() => {
                let ask = t!("shortcuts.what_should_it_do", words = words);
                session.pending = Some(Pending::Shortcut(words));
                Reply::ask_back(ask)
            }
            Wish::Make(words, does) => {
                let (words, does) = self.with_what_it_did(words, does);
                self.make_a_shortcut(&words, &does)
            }
            Wish::List => self.list_shortcuts(),
            Wish::Remove(name) => {
                let all = self.shortcuts();
                let which: Vec<Todo> = all
                    .into_iter()
                    .filter(|todo| key(words_of(todo)) == name)
                    .collect();
                match which.is_empty() {
                    true => Reply::sorry(t!("shortcuts.none_like_that", name = name)),
                    false => self.drop_shortcuts(which),
                }
            }
            Wish::RemoveAll => {
                let all = self.shortcuts();
                match all.is_empty() {
                    true => Reply::say(t!("shortcuts.none")),
                    false => self.drop_shortcuts(all),
                }
            }
        }
    }

    pub(super) fn make_a_shortcut(&mut self, words: &str, does: &str) -> Reply {
        let when = When::Said {
            words: words.to_string(),
        };
        let old = self
            .shortcuts()
            .into_iter()
            .find(|todo| key(words_of(todo)) == key(words));
        // Only what did something in those very words is covered up.
        let covers = old.is_none() && self.does_that_in_so_many_words(words);
        let mut back = Back::default();
        let kept = match &old {
            Some(old) => {
                back.rows.push(old.clone());
                let mut new = old.clone();
                new.text = does.to_string();
                self.parts.todos.keep(&new)
            }
            None => {
                let mut new = Todo::new(Kind::Do, does);
                new.repeat = Some(when);
                let added = self.parts.todos.add(new);
                added.map(|new| back.added.push(new.id))
            }
        };
        if let Err(e) = kept {
            return Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e));
        }
        self.was_about_these(words);
        let mut says = t!("shortcuts.made", words = words, does = in_words(does));
        if let Some(old) = &old {
            says += &t!("shortcuts.was", before = in_words(&old.text));
        } else if covers {
            says += &t!("shortcuts.covers", words = words);
        }
        let about = t!("shortcuts.the_shortcuts");
        self.with_a_way_back(&says, about, &back)
            .choice(t!("shortcuts.try_it"), words.to_string())
    }

    pub(super) fn drop_shortcuts(&mut self, which: Vec<Todo>) -> Reply {
        for todo in &which {
            if let Err(e) = self.parts.todos.change(todo.clone(), State::Dropped, "") {
                return Reply::sorry(t!("schedule.i_couldnt_cancel_it", e = e));
            }
        }
        let names: Vec<String> = which
            .iter()
            .map(|todo| format!("\"{}\"", words_of(todo)))
            .collect();
        let says = t!("shortcuts.gone", names = names.join(", "));
        let back = Back {
            rows: which,
            ..Back::default()
        };
        self.with_a_way_back(&says, t!("shortcuts.the_shortcuts"), &back)
    }

    /// With the setups, which are opened by a sentence of their own too.
    fn list_shortcuts(&mut self) -> Reply {
        let mut lines: Vec<String> = self.shortcuts_in_words();
        let own = lines.len();
        for (name, items) in self.parts.setups.all() {
            let what: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
            lines.push(t!("shortcuts.setup", name = name, what = what.join(", ")));
        }
        if lines.is_empty() {
            return Reply::say(t!("shortcuts.none"));
        }
        let reply = Reply::say(t!("shortcuts.these", count = lines.len()));
        let all = self.shortcuts();
        all.iter()
            .take(own.min(6))
            .fold(reply.details(lines.join("\n")), |reply, todo| {
                let words = words_of(todo);
                reply.choice(
                    t!("shortcuts.remove", words = shorten(words, 24)),
                    format!("remove the shortcut {words}"),
                )
            })
    }

    /// The same for the page about how they talk.
    pub(super) fn shortcut_rows(&self) -> Vec<Row> {
        let row = |todo: &Todo| {
            let words = words_of(todo);
            let forget = format!("remove the shortcut {words}");
            let button = [(t!("how_you_talk.forget"), forget.as_str())];
            let mut row = menu::row(&format!("\"{words}\""), menu::Kind::Acts, &button, None);
            row.about = Some(t!("how_you_talk.means", meant = in_words(&todo.text)));
            row
        };
        self.shortcuts().iter().map(row).collect()
    }

    pub(super) fn shortcuts_in_words(&self) -> Vec<String> {
        self.shortcuts()
            .iter()
            .map(|todo| {
                t!(
                    "shortcuts.line",
                    words = words_of(todo),
                    does = in_words(&todo.text)
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(text: &str) -> Option<Wish> {
        let verbs = [
            "open", "list", "show", "play", "close", "print", "sort", "lock", "ls", "mute", "tidy",
            "turn", "start", "tell", "empty", "what's", "take",
        ];
        let makes_sense = |rest: &str| {
            verbs.contains(&rest.split(' ').next().unwrap_or("").to_lowercase().as_str())
        };
        understand(text, &makes_sense)
    }

    fn count(all: &str) -> (usize, Vec<String>) {
        let (mut right, mut wrong) = (0, Vec::new());
        for line in all.lines().filter(|l| !l.starts_with('#')) {
            let [said, words, does] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let got = match u(said) {
                Some(Wish::Make(words, does)) => (words, does.to_lowercase()),
                Some(Wish::List) => ("LIST".into(), String::new()),
                Some(Wish::Remove(name)) => ("REMOVE".into(), name),
                Some(Wish::RemoveAll) => ("REMOVE".into(), "ALL".into()),
                None => ("NONE".into(), String::new()),
            };
            match got == (words.to_string(), does.to_string()) {
                true => right += 1,
                false => wrong.push(format!("{said:?} -> {got:?}")),
            }
        }
        (right, wrong)
    }

    #[test]
    fn words_that_are_the_point_are_said_word_for_word() {
        let knows = |text: &str| text == "say good night to the computer";
        for (step, words) in [
            ("print good morning Ostrava", Some("good morning Ostrava")),
            ("say \"the kettle is on\"", Some("the kettle is on")),
            ("answer with Yes, chef!", Some("Yes, chef!")),
            ("reply: on my way", Some("on my way")),
            ("print the invoice", None),
            ("print ticket.pdf", None),
            ("tell me a joke", None),
            ("tell me when the oven is hot", None),
            ("say good night to the computer", None),
            ("saying hello", None),
            ("open the mail", None),
        ] {
            assert_eq!(words_to_say(step, &knows).as_deref(), words, "{step}");
        }
    }

    #[test]
    fn a_shortcut_is_read_in_any_order() {
        let (_, wrong) = count(include_str!("../../../tests/people/shortcuts.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Only the number, so that nobody writes code for these.
    #[test]
    fn others_make_them_too() {
        let (right, wrong) = count(include_str!("../../../tests/people/shortcuts_unseen.tsv"));
        println!("{right} of {}", right + wrong.len());
        assert!(right >= 18, "{right} of {}", right + wrong.len());
    }
}
