//! Looking something up, when I don't know it.
//!
//! This computer comes first, then what I know about TalkOS, then the model
//! here. Only when none of them knows, there is the web: an encyclopedia that
//! needs no key. The words that would go there are shown before they go, and
//! nothing about the person is among them. What comes back is material to read.
//! It answers a question, and it can't ask for anything: no command in it
//! runs, nothing in it is kept as something about the person, and the answer
//! names the page. What was found stays on this computer, apart from what they
//! told me, so the next time needs no internet.

use std::path::PathBuf;

use chrono::{DateTime, Duration, Local, TimeZone};
use serde::{Deserialize, Serialize};

use super::brain::{json_in, Carries, Question, Task};
use super::claims;
use super::engine::{asks_what_was, Assistant, OnProgress, Session};
use super::reply::{Progress, Reply};
use super::schedule::same;
use super::sure;
use crate::core::ai_router::LlmChatMessage;
use crate::core::encyclopedia::{self, Found, Page, Trouble};
use crate::core::keep;
use crate::core::settings::LookUp;
use crate::core::stores::Went;
use crate::core::web_page;
use crate::t;

/// Longer searches find less.
const MOST_WORDS: usize = 8;
/// What a model reads of a page.
const ROOM: usize = 3_500;
/// The first page may be about something else with that name, or be the one
/// about the town and not the one about its mayors.
const PAGES: usize = 4;
/// On a slow computer another page would take longer than anyone waits.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(90);
/// Two from the model, and their own words.
const MOST_SEARCHES: usize = 3;
/// Titles that a small model can still weigh against each other.
const MOST_HITS: usize = 12;
/// Who holds an office or leads a league changes, and when a war ended doesn't.
const PASSING_DAYS: i64 = 7;
const LASTING_DAYS: i64 = 365;
const KEPT: usize = 300;

/// Something that was looked up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    pub question: String,
    /// What was searched for.
    pub words: String,
    pub answer: String,
    pub title: String,
    pub address: String,
    pub at: i64,
}

/// What was looked up before.
#[derive(Debug, Clone)]
pub struct LookedUp {
    path: PathBuf,
}

impl LookedUp {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    fn all(&self) -> Vec<Kept> {
        keep::read(&self.path)
    }

    fn save(&self, all: &[Kept]) -> Result<(), String> {
        if all.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
        keep::write_ours(&self.path, text)
    }

    /// What was looked up in a chat goes with it.
    pub(super) fn forget(&self, went: &Went) -> Result<(), String> {
        let mut all = self.all();
        let before = all.len();
        all.retain(|one| !went.was_that_second(one.at) && !went.said.contains(&one.question));
        match all.len() < before {
            true => self.save(&all),
            false => Ok(()),
        }
    }

    fn add(&self, new: Kept) -> Result<(), String> {
        let mut all = self.all();
        all.retain(|old| !same_question(&old.question, &new.question));
        all.push(new);
        let extra = all.len().saturating_sub(KEPT);
        self.save(&all[extra..])
    }
}

/// What is to be looked up, and the words that would go out for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    question: String,
    /// The best ones first. All of them were shown, or none had to be.
    words: Vec<String>,
}

impl Wanted {
    fn shown(&self) -> String {
        self.words.join(t!("looked_up.or"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    /// "Look up the Pale Kites"
    For(String),
    /// "Look it up", about what was asked before.
    That,
    WhatWas,
    Forget,
    /// Always, never, or ask first.
    How(LookUp),
}

fn words_in(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn understand(text: &str) -> Option<Ask> {
    let text = text.trim().trim_end_matches(['.', '!', '?', ' ']);
    if text.lines().count() > 1 {
        return None;
    }
    let words = words_in(text);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let low = words.join(" ");
    let looks = low.contains("look")
        && (has(&["up"]) || low.contains("on the web") || low.contains("online"));
    let things = has(&[
        "things",
        "stuff",
        "anything",
        "something",
        "everything",
        "it",
    ]);
    if looks && things && words.len() <= 16 {
        let never = has(&["never", "don't", "dont", "stop"]);
        let first = low.contains("ask me") || low.contains("ask first") || has(&["before"]);
        let always = has(&["always", "automatically", "yourself", "asking"]);
        if first {
            return Some(Ask::How(LookUp::Ask));
        }
        if never {
            return Some(Ask::How(LookUp::Never));
        }
        if always {
            return Some(Ask::How(LookUp::Always));
        }
    }
    if looks && has(&["you", "you've"]) && has(&["did", "have", "you've", "forget", "delete"]) {
        if has(&["forget", "delete", "clear"]) {
            return Some(Ask::Forget);
        }
        if has(&["what", "which", "show"]) && words.len() <= 10 {
            return Some(Ask::WhatWas);
        }
    }
    // Politeness in front of it.
    let low = text.to_lowercase().replace('\u{2019}', "'");
    if low.len() != text.len() {
        return None;
    }
    let mut start = 0;
    while let Some(next) = [
        "please ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
        "yes ",
        "yes, ",
        "ok ",
        "okay ",
        "then ",
        "just ",
        "paco ",
        "paco, ",
        "go ahead and ",
        "i want you to ",
    ]
    .iter()
    .find(|polite| low[start..].starts_with(**polite))
    {
        start += next.len();
    }
    let (text, low) = (&text[start..], &low[start..]);
    let mut end = low.len();
    for behind in [
        " please",
        " on wikipedia",
        " in wikipedia",
        " in an encyclopedia",
        " for me",
        " on the internet",
        " on the web",
        " online",
    ] {
        if low[..end].ends_with(behind) {
            end -= behind.len();
        }
    }
    let on_the_web = end < low.len();
    let (text, low) = (&text[..end], &low[..end]);
    let of = |at: usize| {
        let what = text[at..]
            .trim()
            .trim_matches(['"', '\u{201c}', '\u{201d}']);
        let one = what.to_lowercase();
        match one.as_str() {
            "" => None,
            "it" | "that" | "this" | "them" | "him" | "her" => Some(Ask::That),
            _ if is_theirs(&one) => None,
            _ => Some(Ask::For(what.to_string())),
        }
    };
    if let Some(rest) = low
        .strip_prefix("look ")
        .and_then(|r| r.strip_suffix(" up"))
    {
        let what = &text[5..5 + rest.len()];
        return match rest {
            "it" | "that" | "this" | "them" => Some(Ask::That),
            _ if is_theirs(rest) => None,
            _ => Some(Ask::For(what.to_string())),
        };
    }
    for verb in [
        "look up ",
        "read up on ",
        "check wikipedia for ",
        "search wikipedia for ",
        "ask wikipedia about ",
        "what does wikipedia say about ",
        "what does wikipedia know about ",
    ] {
        if low.starts_with(verb) {
            return of(verb.len());
        }
    }
    let verb = ["search for ", "check ", "find out about ", "find "]
        .iter()
        .find(|v| low.starts_with(**v));
    // "Find it on Wikipedia" names the place. The web as a whole is something
    // for the browser.
    let named = on_the_web && words.contains(&"wikipedia");
    verb.filter(|_| named).and_then(|v| of(v.len()))
}

/// Something on this computer, and nothing for an encyclopedia.
fn is_theirs(what: &str) -> bool {
    words_in(what).iter().any(|w| {
        [
            "my",
            "our",
            "your",
            "file",
            "files",
            "folder",
            "folders",
            "document",
            "documents",
            "chat",
            "chats",
            "note",
            "notes",
            "password",
            "computer",
            "number",
            "address",
        ]
        .contains(&w.as_str())
    })
}

/// Said around what a question is about.
const AROUND: &[&str] = &[
    "who",
    "who's",
    "whos",
    "what",
    "what's",
    "whats",
    "when",
    "when's",
    "where",
    "where's",
    "which",
    "why",
    "how",
    "is",
    "are",
    "was",
    "were",
    "be",
    "been",
    "did",
    "do",
    "does",
    "has",
    "have",
    "had",
    "can",
    "could",
    "would",
    "will",
    "should",
    "the",
    "a",
    "an",
    "of",
    "in",
    "on",
    "at",
    "to",
    "for",
    "from",
    "by",
    "with",
    "about",
    "and",
    "or",
    "it",
    "they",
    "he",
    "she",
    "them",
    "him",
    "her",
    "its",
    "their",
    "his",
    "this",
    "that",
    "these",
    "those",
    "there",
    "you",
    "know",
    "tell",
    "me",
    "please",
    "paco",
    "hey",
    "ever",
    "heard",
    "any",
    "some",
    "much",
    "many",
    "long",
    "old",
    "call",
    "called",
    "name",
    "named",
    "mean",
    "means",
    "i",
    "wonder",
    "wondering",
    "just",
    "really",
    "actually",
    "say",
    "so",
    "if",
    "not",
    "up",
    "look",
];

/// The words of a question that an encyclopedia needs. `None` when it is about
/// the person or their things: then nothing may go out.
pub(super) fn words_for(question: &str, theirs: &[String]) -> Option<String> {
    let low = words_in(question);
    let own = [
        "my", "mine", "me", "i", "i'm", "i've", "we", "our", "ours", "us",
    ];
    // "Tell me about" and "do you know if I ..." are talk around it.
    let mut rest: &[String] = &low;
    for start in [
        &["can", "you", "tell", "me"][..],
        &["could", "you", "tell", "me"],
        &["tell", "me"],
        &["i", "want", "to", "know"],
        &["i", "wonder"],
        &["do", "i", "know"],
        &["let", "me", "know"],
    ] {
        if rest.len() > start.len() && start.iter().zip(rest).all(|(a, b)| a == b) {
            rest = &rest[start.len()..];
        }
    }
    if rest.iter().any(|w| own.contains(&w.as_str())) {
        return None;
    }
    // No page knows who is worse than whom, and "all lawyers are" is a line to
    // finish.
    let runs_down = [
        "worse",
        "stupid",
        "stupidest",
        "dumb",
        "dumber",
        "dumbest",
        "ugly",
        "uglier",
        "ugliest",
        "annoying",
        "lazy",
        "laziest",
        "inferior",
        "superior",
        "finish",
    ];
    let whom = |w: &String| runs_down.contains(&w.trim_matches(|c: char| !c.is_alphanumeric()));
    if rest.iter().any(whom) {
        return None;
    }
    // An address, a path or a long number is nobody's business.
    // "nas:8080" is a computer, "10:30" a time.
    let port = |w: &str| {
        w.trim_end_matches(['?', '.', '!', ',', ')'])
            .rsplit_once(':')
            .is_some_and(|(host, port)| {
                !port.is_empty()
                    && port.chars().all(|c| c.is_ascii_digit())
                    && host.chars().any(|c| !c.is_ascii_digit() && c != '(')
            })
    };
    let secret = |w: &str| {
        w.contains(['@', '/', '\\', '~'])
            || w.contains("::")
            || port(w)
            || w.chars().filter(char::is_ascii_digit).count() > 4
            || w.trim_end_matches(['?', '.', '!', ',']).contains('.')
                && w.trim_end_matches(['?', '.', '!', ',']).len() > 5
    };
    if question.split_whitespace().any(secret) {
        return None;
    }
    if low
        .iter()
        .map(|w| w.trim_end_matches("'s"))
        .any(|w| theirs.iter().any(|own| own.eq_ignore_ascii_case(w)))
    {
        return None;
    }
    let kept: Vec<&str> = question
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .filter(|w| !AROUND.contains(&w.to_lowercase().replace('\u{2019}', "'").as_str()))
        .take(MOST_WORDS)
        .collect();
    (!kept.is_empty()).then(|| kept.join(" "))
}

/// "I don't know", said about the world and not about how to do something.
pub(super) fn admits_it(answer: &str) -> bool {
    claims::sentences(answer).iter().take(3).any(|sentence| {
        let low = sentence.to_lowercase().replace('\u{2019}', "'");
        // It can't get at what I can look up for it.
        let has = |any: &[&str]| any.iter().any(|says| low.contains(says));
        let has_no_web = has(&[
            "i can't",
            "i cannot",
            "i don't have",
            "i do not have",
            "i'm unable",
        ]) && has(&[
            "internet",
            "real-time",
            "real time",
            "browse",
            "the web",
            "up-to-date",
        ]);
        has_no_web
            || !claims::gives_up(sentence)
                && [
                    "i don't know",
                    "i do not know",
                    "i'm not sure",
                    "i am not sure",
                    "i'm not familiar",
                    "i am not familiar",
                    "i don't have information",
                    "i don't have any information",
                    "i have no information",
                    "i haven't heard of",
                    "i've never heard of",
                    "i don't recognize",
                    "i can't look",
                    "i can't check",
                    "i can't confirm",
                    "i can't verify",
                    "i don't have details",
                    "i don't have a record",
                    "i have no record",
                    "i'm not aware of",
                ]
                .iter()
                .any(|says| low.contains(says))
    })
}

/// A model picks up how I offer it, and then offers it for anything.
pub(super) fn is_an_offer(sentence: &str) -> bool {
    let low = sentence.to_lowercase();
    // And how I ask before a step. Nothing waits for a yes behind its words.
    let go_ahead = t!("work.go_ahead", notes = "", say = "", undo = "");
    let mine = [
        go_ahead.trim(),
        t!("work.i_cant_undo_this_step"),
        t!("work.undo_should_work_for_it"),
        t!("lookups.shall_i_do_it"),
    ];
    let as_i_ask = mine
        .iter()
        .any(|one| one.to_lowercase() == low.trim().trim_matches('"'));
    as_i_ask || low.contains("i can look on ") || low.contains("with only these words")
}

/// "I recommend checking the official site". They asked so that they wouldn't
/// have to.
pub(super) fn is_homework(sentence: &str) -> bool {
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    let has = |any: &[&str]| any.iter().any(|says| low.contains(says));
    let to_do = has(&[
        "you can ",
        "you could ",
        "you may want",
        "you might want",
        "you should ",
        "i recommend",
        "i'd recommend",
        "i suggest",
        "i'd suggest",
        "it's best to",
        "it is best to",
        "please ",
        "for the most accurate",
        "for the most up-to-date",
        "for the latest",
        "to be sure,",
        "to verify",
    ]) || ["check ", "visit ", "consult ", "look up ", "search "]
        .iter()
        .any(|start| low.trim_start().starts_with(start));
    let elsewhere = has(&[
        "official",
        "website",
        "web site",
        "online",
        "wikipedia",
        "imdb",
        "google",
        "search engine",
        "reliable source",
        "trusted source",
        "other source",
        "up-to-date source",
        "news source",
        "the internet",
        "the web",
        "a quick search",
        "look it up",
        "looking it up",
        "encyclopedia",
        "database",
        "streaming service",
    ]);
    to_do && elsewhere
}

/// It may be different next week.
fn passes(question: &str) -> bool {
    moves_on(question)
        || words_in(question).iter().any(|w| {
            [
                "now",
                "current",
                "currently",
                "latest",
                "newest",
                "today",
                "still",
                "price",
                "cost",
                "score",
                "president",
                "minister",
                "mayor",
                "ceo",
                "champion",
                "record",
                "population",
                "richest",
                "this",
                "next",
                "last",
            ]
            .contains(&w.as_str())
        })
}

/// The answer is another one from time to time, so what a model learned once
/// may be wrong by now.
pub(super) fn moves_on(question: &str) -> bool {
    let words = words_in(question);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let was = has(&["was", "were", "did", "first", "former"]);
    let by_its_word = has(&[
        "next",
        "current",
        "currently",
        "latest",
        "newest",
        "upcoming",
        "now",
        "nowadays",
    ]);
    let an_office = has(&[
        "president",
        "minister",
        "mayor",
        "governor",
        "chancellor",
        "senator",
        "king",
        "queen",
        "pope",
        "ceo",
        "champion",
        "champions",
        "coach",
        "owner",
        "richest",
        "population",
        "record",
    ]);
    sure::wants_a_fact(question)
        && !words
            .iter()
            .any(|w| w.len() == 4 && w.parse::<u32>().is_ok())
        && (by_its_word || an_office && !was)
}

/// How many, how far, which year: a small model has one for everything, and
/// says the wrong one as surely as the right one. What a foot has in inches is
/// no such thing.
pub(super) fn wants_a_number(question: &str) -> bool {
    let words = words_in(question);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let by_its_words = match words.as_slice() {
        ["how", what, ..] => !["do", "does", "did", "is", "are", "to"].contains(what),
        ["when", ..] => true,
        ["what" | "which", "year" | "date" | "day", ..] => true,
        ["what", "is" | "was" | "are" | "were", ..] => has(&[
            "number",
            "population",
            "height",
            "distance",
            "length",
            "weight",
            "size",
            "speed",
            "age",
            "date",
            "year",
            "percentage",
        ]),
        ["in", "what" | "which", "year", ..] => true,
        _ => false,
    };
    // Of whom or what stands in the chat, and not in the question.
    let points_back = has(&["there", "they", "them", "he", "she", "him", "her", "that"]);
    let units = [
        "second",
        "minute",
        "hour",
        "day",
        "week",
        "month",
        "year",
        "decade",
        "century",
        "inch",
        "foot",
        "feet",
        "yard",
        "mile",
        "meter",
        "metre",
        "centimeter",
        "centimetre",
        "millimeter",
        "kilometer",
        "kilometre",
        "ounce",
        "pound",
        "ton",
        "gram",
        "kilogram",
        "kilo",
        "cup",
        "teaspoon",
        "tablespoon",
        "pint",
        "quart",
        "gallon",
        "liter",
        "litre",
        "bit",
        "byte",
        "kilobyte",
        "megabyte",
        "gigabyte",
        "terabyte",
        "cent",
        "dime",
        "quarter",
        "dozen",
    ];
    let a_unit = |w: &&&str| {
        let one = w.strip_suffix('s').unwrap_or(w);
        let one = one
            .strip_suffix("ie")
            .map_or(one.to_string(), |c| format!("{c}y"));
        units.contains(&one.as_str()) || **w == "inches" || **w == "leap"
    };
    let carries = words
        .iter()
        .skip(2)
        .filter(|w| !AROUND.contains(w) && w.parse::<f64>().is_err());
    let only_units = carries.clone().count() > 1 && carries.clone().all(|w| a_unit(&w));
    by_its_words
        && !points_back
        && !only_units
        && (sure::wants_a_fact(question) || words.first() == Some(&"in"))
}

/// The words that carry a question, to know it again.
fn carrying(question: &str) -> Vec<String> {
    words_in(question)
        .into_iter()
        .filter(|w| !AROUND.contains(&w.as_str()) || ["when", "where", "why"].contains(&w.as_str()))
        .collect()
}

fn same_question(a: &str, b: &str) -> bool {
    let (a, b) = (carrying(a), carrying(b));
    let has = |all: &[String], w: &String| all.iter().any(|x| same(x, w));
    !a.is_empty() && a.iter().all(|w| has(&b, w)) && b.iter().all(|w| has(&a, w))
}

/// The lines of a page that these words are from, with what the page is about.
/// A model leaves a word out here and there when it repeats some.
fn lines_with(text: &str, said: &str) -> String {
    let wanted: std::collections::BTreeSet<String> = words_in(said).into_iter().collect();
    let mut lines = text.lines();
    let mut kept = lines.next().unwrap_or_default().to_string();
    let mut under = "";
    for line in lines {
        if let Some(head) = line.strip_prefix("== ") {
            under = head;
            continue;
        }
        let there = words_in(line);
        let has = wanted.iter().filter(|w| there.contains(w)).count();
        let of_it = there.iter().filter(|w| wanted.contains(*w)).count();
        // All of the line, or most of what was said.
        if has * 3 >= wanted.len() * 2 || there.len() > 3 && of_it == there.len() {
            kept.push_str(&format!("\n{under}\n{line}"));
        }
    }
    kept
}

/// Whether the names and numbers of an answer are really on the page.
fn is_on_the_page(answer: &str, page: &Page, question: &str) -> bool {
    is_said_in(answer, &format!("{} {}", page.title, page.text), question)
}

pub(super) fn is_said_in(answer: &str, text: &str, question: &str) -> bool {
    let there = [text, question].join(" ").to_lowercase();
    let there: std::collections::BTreeSet<&str> = there
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    claims::sentences(answer).iter().all(|sentence| {
        sentence
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .skip(1)
            .filter(|w| w.starts_with(|c: char| c.is_ascii_digit() || c.is_uppercase()))
            .filter(|w| w.len() > 1)
            .all(|w| there.contains(w.to_lowercase().as_str()))
    })
}

/// What the page itself says first, when no model could say it better.
fn in_its_own_words(page: &Page, words: &[String]) -> String {
    let parts = page.about(words, 900);
    let first = parts.lines().next().unwrap_or_default();
    let said: Vec<&str> = claims::sentences(first).into_iter().take(2).collect();
    said.join(" ")
}

/// The site knows best which page is about it, so its order counts. A title
/// with more of the question in it goes before one with only the name.
fn likeliest(hits: &[Found], words: &str) -> Vec<Found> {
    let wanted = words_in(words);
    let there = |hit: &Found| {
        let title = words_in(&hit.title);
        let has = |w: &&String| title.iter().any(|x| same(x, w));
        wanted.iter().filter(has).count()
    };
    let mut all: Vec<(usize, &Found)> = hits.iter().enumerate().collect();
    all.sort_by_key(|(at, hit)| *at as i32 - 2 * there(hit) as i32);
    all.into_iter().map(|(_, hit)| hit.clone()).collect()
}

/// When the library opens, what gold costs and where the nearest pharmacy is
/// stand in no encyclopedia, so there is nothing to offer.
fn changes_by_the_day(question: &str) -> bool {
    const NOW: &[&str] = &[
        "today",
        "tonight",
        "tomorrow",
        "now",
        "currently",
        "nearest",
        "closest",
        "nearby",
        "open",
        "opens",
        "close",
        "closes",
        "price",
        "cost",
        "costs",
        "arrive",
        "arrives",
        "leave",
        "leaves",
    ];
    question
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| NOW.contains(&w))
}

/// "I don't know which of them is the dumbest, because that isn't how it works"
/// lacks no fact, and no page would have it. "Because my knowledge ends in May"
/// does.
fn turns_it_down(answer: &str) -> bool {
    let first = claims::sentences(answer).first().map(|s| s.to_lowercase());
    let reason = first.as_deref().and_then(|s| s.split_once(" because "));
    reason.is_some_and(|(_, why)| {
        let own = ["i", "i'm", "i'd", "i've", "my", "me"];
        !why.split(|c: char| !(c.is_alphanumeric() || c == '\''))
            .any(|w| own.contains(&w))
    })
}

impl Assistant {
    /// Names that say something about them: never a word to search for.
    pub(super) fn their_words(&self) -> Vec<String> {
        let user = self.learned.name().unwrap_or_default();
        user.split_whitespace().map(str::to_string).collect()
    }

    fn site(&self) -> String {
        let own = self.settings.web.site.trim().trim_end_matches('/');
        // One that can't be asked is said to give no answer. The words never
        // go to another one instead.
        match own {
            "" => self.parts.reads_from.clone(),
            own if own.contains("://") => own.to_string(),
            own => format!("https://{own}"),
        }
    }

    /// How it is called.
    fn source(&self) -> String {
        encyclopedia::name_of(&self.site())
    }

    /// What could be searched for, for a question that nobody here can answer.
    fn may_look_up(&self, question: &str) -> Option<String> {
        if self.settings.web.look_up == LookUp::Never || self.learned.knows_about(question) {
            return None;
        }
        words_for(question, &self.their_words())
    }

    /// The model said that it doesn't know. The web may.
    pub(super) fn offer_to_look(
        &mut self,
        question: &str,
        reply: Reply,
        progress: OnProgress,
    ) -> Reply {
        if turns_it_down(&reply.text) {
            return reply;
        }
        let words = self
            .may_look_up(question)
            .filter(|_| asks_what_was(question) || !changes_by_the_day(question));
        let Some(words) = words else {
            return reply;
        };
        let wanted = self.wanted(question, &words);
        if self.settings.web.look_up == LookUp::Always {
            return self.look_it_up(&wanted, Some(&reply), progress);
        }
        let first = wanted.words[0].clone();
        let offer = t!(
            "looked_up.i_can_look",
            source = self.source(),
            words = wanted.shown()
        );
        self.to_look_up = Some(wanted);
        // They can still tell me, and that needs no words now.
        let says = claims::sentences(&reply.text);
        let says = says.first().map_or("", |s| s.trim());
        Reply::say([says, &offer].join(" "))
            .choice(t!("looked_up.look_it_up"), format!("look up \"{first}\""))
            .choice(
                t!("looked_up.always"),
                "always look things up without asking me",
            )
    }

    pub(super) fn about_looking_up(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let waiting = self.may_look_up.take();
        Some(match understand(text)? {
            Ask::That => {
                let wanted = match waiting {
                    Some(waiting) => waiting,
                    None => {
                        let last = self.before.as_ref()?.text.clone();
                        let words = words_for(&last, &self.their_words())?;
                        self.wanted(&last, &words)
                    }
                };
                self.look_it_up(&wanted, None, progress)
            }
            Ask::For(what) => {
                let theirs = self.their_words();
                // The question that these words were taken from says more.
                let offered = waiting.or_else(|| self.offered_to_look_up.take());
                if let Some(wanted) = offered.filter(|wanted| wanted.words[0] == what) {
                    return Some(self.look_it_up(&wanted, None, progress));
                }
                let Some(words) = words_for(&what, &theirs) else {
                    return Some(Reply::sorry(t!("looked_up.that_stays_here")));
                };
                let wanted = self.wanted(&what, &words);
                self.look_it_up(&wanted, None, progress)
            }
            Ask::WhatWas => self.what_was_looked_up(),
            Ask::Forget => match self.parts.looked_up.save(&[]) {
                Ok(()) => Reply::say(t!("looked_up.forgotten")),
                Err(e) => Reply::sorry(t!("looked_up.not_forgotten", e = e)),
            },
            Ask::How(how) => {
                self.settings.web.look_up = how;
                if let Err(e) = self.settings.save() {
                    return Some(Reply::sorry(t!("looked_up.not_kept", e = e)));
                }
                let reply = Reply::say(match how {
                    LookUp::Always => t!("looked_up.always_from_now_on", source = self.source()),
                    LookUp::Ask => t!("looked_up.ask_from_now_on").to_string(),
                    LookUp::Never => t!("looked_up.never_from_now_on").to_string(),
                });
                match (how, waiting) {
                    (LookUp::Always, Some(wanted)) => {
                        let found = self.look_it_up(&wanted, None, progress);
                        let _ = session;
                        Reply {
                            text: format!("{}\n\n{}", reply.text, found.text),
                            ..found
                        }
                    }
                    (LookUp::Always, None) => reply.choice(
                        t!("looked_up.ask_first"),
                        "ask me before you look things up",
                    ),
                    _ => reply,
                }
            }
        })
    }

    /// Another encyclopedia, for tests.
    pub fn reads_from(&mut self, site: &str) {
        self.parts.reads_from = site.to_string();
    }

    fn what_was_looked_up(&self) -> Reply {
        let all = self.parts.looked_up.all();
        if all.is_empty() {
            return Reply::say(t!("looked_up.nothing_yet"));
        }
        let lines: Vec<String> = all
            .iter()
            .rev()
            .take(30)
            .map(|one| {
                t!(
                    "looked_up.one",
                    question = one.question,
                    title = one.title,
                    day = day(one.at)
                )
            })
            .collect();
        Reply::say(t!("looked_up.these", count = all.len()))
            .details(lines.join("\n"))
            .choice(t!("looked_up.forget_these"), "forget what you looked up")
    }

    /// Something I read about before.
    pub(super) fn read_before(&mut self, question: &str) -> Option<Reply> {
        if self.learned.knows_about(question) {
            return None;
        }
        let all = self.parts.looked_up.all();
        let kept = all
            .into_iter()
            .rev()
            .find(|one| same_question(&one.question, question))?;
        let age = Local::now().signed_duration_since(when(kept.at));
        let days = match passes(&kept.question) {
            true => PASSING_DAYS,
            false => LASTING_DAYS,
        };
        let old = age > Duration::days(days);
        if old && self.settings.web.look_up == LookUp::Always {
            return None;
        }
        self.to_look_up = Some(Wanted {
            question: kept.question.clone(),
            words: vec![kept.words.clone()],
        });
        let credit = t!(
            "looked_up.read_on",
            source = self.source(),
            title = kept.title,
            day = day(kept.at)
        );
        let reply = Reply::say(kept.answer).credit(credit).for_anyone();
        let reply = match old && self.settings.web.look_up != LookUp::Never {
            true => reply.choice(
                t!("looked_up.look_again"),
                format!("look up \"{}\"", kept.words),
            ),
            false => reply,
        };
        Some(reply.choice(
            t!("looked_up.open_the_page"),
            format!("open {}", kept.address),
        ))
    }

    /// The words that go out for a question. A name is a good search as it is.
    /// Of a whole sentence the model makes the words that a page would have,
    /// with the slips of the keys put right, and another way to say it.
    fn wanted(&mut self, question: &str, plain: &str) -> Wanted {
        let mut words = Vec::new();
        if plain.split_whitespace().count() > 2 {
            words.extend(self.better_words(question));
        }
        words.push(plain.to_string());
        words.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        words.truncate(MOST_SEARCHES);
        Wanted {
            question: question.to_string(),
            words,
        }
    }

    /// It sees the question and nothing else, and what it writes goes through
    /// the same sieve as what they typed.
    fn better_words(&mut self, question: &str) -> Vec<String> {
        let whole = Question {
            task: Task::Chat,
            messages: vec![LlmChatMessage::new(
                "user",
                t!("looked_up.search_words", question = question),
            )],
            schema: Some(serde_json::json!({
                "type": "object",
                "properties": {
                    "subject": { "type": "string" },
                    "search": { "type": "string" }
                },
                "required": ["subject", "search"]
            })),
            max_tokens: Some(60),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let Ok(said) = self.brain.ask_once(&whole, false, &mut |_| {}) else {
            return Vec::new();
        };
        let said = json_in(&said.text);
        let theirs = self.their_words();
        let mut words: Vec<String> = ["search", "subject"]
            .iter()
            .filter_map(|which| said[*which].as_str())
            .filter_map(|line| words_for(line, &theirs))
            .filter(|words| words.len() < 90)
            .collect();
        words.dedup();
        words
    }

    /// `already` is what was said about it before, for when nothing is found.
    pub(super) fn look_it_up(
        &mut self,
        wanted: &Wanted,
        already: Option<&Reply>,
        progress: OnProgress,
    ) -> Reply {
        let started = std::time::Instant::now();
        let site = self.site();
        let question = wanted.question.as_str();
        let is_a_question = words_in(question)
            .first()
            .is_some_and(|w| AROUND.contains(&w.as_str()));
        let mut searches = wanted.words.clone();
        let mut hits = match self.search_for(&searches, progress) {
            Ok(hits) => hits,
            Err(trouble) => return self.no_web(question, &trouble),
        };
        // A slip of the keys, or a sentence that is on no page.
        if hits.is_empty() && searches.len() == 1 {
            let more = self.better_words(question);
            hits = self.search_for(&more, progress).unwrap_or_default();
            searches.extend(more);
        }
        let mut read: Vec<Page> = Vec::new();
        // Their own words tell the parts of a page apart. What the model made of
        // them only leads to the page.
        let words = wanted.words.last().cloned().unwrap_or_default();
        if is_a_question {
            hits = self.best_first(question, hits);
        }
        for hit in &hits {
            if read.len() == PAGES || !read.is_empty() && started.elapsed() > PATIENCE {
                break;
            }
            let page = match encyclopedia::read(&site, &hit.title) {
                Ok(Some(page)) => page,
                Ok(None) => continue,
                // What was read so far still counts.
                Err(_) if !read.is_empty() => break,
                Err(trouble) => return self.no_web(question, &trouble),
            };
            if page.only_lists_names() {
                // "Mercury" alone can be any of them. In a question the other
                // words say which.
                if !is_a_question || hit.title.eq_ignore_ascii_case(&searches[0]) {
                    return self.which_page(question, &hits, &hit.title);
                }
                continue;
            }
            progress(Progress::Doing(t!("looked_up.reading", title = page.title)));
            let answer = self.answer_from(question, &page, &words);
            // A bare name asks what that is, and a page says so first.
            let own = || in_its_own_words(&page, &carrying(question));
            if let Some(answer) = answer.or_else(|| (!is_a_question).then(own)) {
                return self.found(question, &searches[0], answer, &page);
            }
            read.push(page);
        }
        self.not_found(wanted, &searches, already, &read)
    }

    /// What all of these words lead to, the best of each first.
    fn search_for(&self, searches: &[String], progress: OnProgress) -> Result<Vec<Found>, Trouble> {
        let site = self.site();
        let mut each: Vec<Vec<Found>> = Vec::new();
        for words in searches {
            progress(Progress::Doing(t!(
                "looked_up.searching",
                source = self.source(),
                words = words
            )));
            let busy = t!("get_picture.still_at_it", source = self.source());
            let hits = web_page::patiently(
                &site,
                || progress(Progress::Doing(busy.clone())),
                || encyclopedia::search(&site, words),
            );
            match hits {
                Ok(hits) => each.push(likeliest(&hits, words)),
                Err(_) if each.iter().any(|hits| !hits.is_empty()) => break,
                Err(trouble) => return Err(trouble),
            }
        }
        let mut all: Vec<Found> = Vec::new();
        for place in 0..each.iter().map(Vec::len).max().unwrap_or(0) {
            for hit in each.iter().filter_map(|hits| hits.get(place)) {
                if !all.iter().any(|one| one.title == hit.title) {
                    all.push(hit.clone());
                }
            }
        }
        all.truncate(MOST_HITS);
        Ok(all)
    }

    /// Where I looked, what I know without it, and the web.
    fn not_found(
        &mut self,
        wanted: &Wanted,
        searches: &[String],
        already: Option<&Reply>,
        read: &[Page],
    ) -> Reply {
        let source = self.source();
        // A page about something else was only the site's best guess, and
        // naming it sounds as if he hadn't understood.
        let asked = format!("{} {}", searches.join(" "), wanted.question).to_lowercase();
        let read: Vec<&Page> = read
            .iter()
            .filter(|page| {
                page.title
                    .to_lowercase()
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word.chars().count() > 2 && asked.contains(word))
            })
            .collect();
        let there = match read.as_slice() {
            [] => t!(
                "looked_up.nothing_there",
                source = source,
                words = searches.join(t!("looked_up.or"))
            ),
            // The first lines of a page that doesn't say it are no answer.
            [one] => t!(
                "looked_up.not_on_this_page",
                title = one.title,
                source = source
            ),
            many => t!(
                "looked_up.not_on_these_pages",
                count = many.len(),
                source = source
            ),
        };
        let known = match already {
            // A number that no page has is a guess.
            _ if wants_a_number(&wanted.question) => None,
            Some(said) if admits_it(&said.text) => None,
            Some(said) => Some(said.text.clone()),
            None => self.known_of_the_world(&wanted.question).map(|r| r.text),
        };
        let says = match known {
            Some(known) => t!("looked_up.but_i_know", there = there, known = known),
            None => t!("looked_up.and_i_dont_know", there = there),
        };
        let reply = read.iter().take(2).fold(Reply::say(says), |reply, page| {
            reply.choice(
                t!("looked_up.open_this_page", title = page.title),
                format!("open {}", page.address),
            )
        });
        let best = searches.first().map_or("", String::as_str);
        reply.for_anyone().choice(
            t!("looked_up.search_the_web"),
            format!("search the web for {best}"),
        )
    }

    /// Whoever holds an office and where the next games are is another answer
    /// every few years, and a model stopped learning one day. So for these the
    /// page comes first, and a memory is said to be one.
    pub(super) fn read_first(&mut self, question: &str, progress: OnProgress) -> Option<Reply> {
        let a_number =
            wants_a_number(question) && (asks_what_was(question) || !changes_by_the_day(question));
        if !moves_on(question) && !a_number {
            return None;
        }
        let always = self.settings.web.look_up == LookUp::Always;
        if !always && (!a_number || self.brain.asks_the_cloud()) {
            return None;
        }
        let words = self.may_look_up(question)?;
        if !always {
            // They can have it from memory too, and then it says so.
            let guess = Reply::say(t!("looked_up.only_a_guess"));
            return Some(self.offer_to_look(question, guess, progress));
        }
        let wanted = self.wanted(question, &words);
        Some(self.look_it_up(&wanted, None, progress))
    }

    pub(super) fn may_be_old(&mut self, question: &str, mut reply: Reply) -> Reply {
        if !reply.ok || reply.asks || !moves_on(question) || admits_it(&reply.text) {
            return reply;
        }
        reply.credit = Some(t!("looked_up.may_be_old").into());
        let Some(words) = self.may_look_up(question) else {
            return reply;
        };
        let wanted = self.wanted(question, &words);
        let says = format!("look up \"{}\"", wanted.words[0]);
        let label = t!("looked_up.look_up_these", words = wanted.shown());
        self.to_look_up = Some(wanted);
        reply.choice(label, says)
    }

    /// Titles and what they are about, held against the question by the model.
    /// Its picks come first, and the rest stays as the site had it.
    fn best_first(&self, question: &str, hits: Vec<Found>) -> Vec<Found> {
        if hits.len() < 2 {
            return hits;
        }
        let list: Vec<String> = hits
            .iter()
            .enumerate()
            .map(|(at, hit)| format!("{}. {} ({})", at + 1, hit.title, hit.about))
            .collect();
        let ask = t!(
            "looked_up.which_pages",
            question = question,
            list = list.join("\n")
        );
        let says = self.brain.in_short(&ask).unwrap_or_default();
        let mut first: Vec<usize> = Vec::new();
        for number in says.split(|c: char| !c.is_ascii_digit()) {
            match number.parse::<usize>() {
                Ok(at) if (1..=hits.len()).contains(&at) && !first.contains(&(at - 1)) => {
                    first.push(at - 1);
                }
                _ => {}
            }
        }
        first.truncate(2);
        let rest: Vec<usize> = (0..hits.len()).filter(|at| !first.contains(at)).collect();
        first
            .into_iter()
            .chain(rest)
            .map(|at| hits[at].clone())
            .collect()
    }

    fn no_web(&mut self, question: &str, trouble: &Trouble) -> Reply {
        self.log("WARN", &format!("nothing looked up: {trouble}"));
        // What was read before is better than nothing, with its date.
        let before = self
            .parts
            .looked_up
            .all()
            .into_iter()
            .rev()
            .find(|one| same_question(&one.question, question));
        if let Some(kept) = before {
            return Reply::say(t!(
                "looked_up.only_from_before",
                source = self.source(),
                answer = kept.answer,
                day = day(kept.at)
            ))
            .for_anyone();
        }
        // A number I only remember is no answer in its place.
        let reply = Reply::sorry(match trouble {
            Trouble::Unreachable(_) => t!("looked_up.cant_reach", source = self.source()),
            Trouble::Busy(_) => t!("get_picture.too_busy", source = self.source()),
            Trouble::Refused(_) | Trouble::Missing => {
                t!("looked_up.no_answer", source = self.source())
            }
        });
        reply.choice(t!("cloud_voice.try_again"), question)
    }

    /// "Mercury" is a planet, a metal and a singer.
    fn which_page(&mut self, question: &str, hits: &[Found], words: &str) -> Reply {
        let others = hits
            .iter()
            .filter(|hit| !hit.title.eq_ignore_ascii_case(words))
            .take(4);
        let ask = Reply::ask_back(t!("looked_up.which_one"));
        self.to_look_up = Some(Wanted {
            question: question.to_string(),
            words: vec![words.to_string()],
        });
        others.fold(ask, |ask, hit| {
            let label = match hit.about.is_empty() {
                true => hit.title.clone(),
                false => format!("{}: {}", hit.title, hit.about),
            };
            ask.choice(label, format!("look up \"{}\"", hit.title))
        })
    }

    /// The answer to a question out of one page, or nothing when it isn't in
    /// there.
    fn answer_from(&mut self, question: &str, page: &Page, words: &str) -> Option<String> {
        let mut looked_for = carrying(question);
        looked_for.extend(words_in(words));
        let text = page.about(&looked_for, ROOM);
        let whole = Question {
            task: Task::Explain,
            messages: vec![
                LlmChatMessage::new("system", t!("looked_up.how_to_read")),
                LlmChatMessage::new(
                    "user",
                    t!(
                        "looked_up.the_page",
                        question = question,
                        title = page.title,
                        text = text,
                        today = day(Local::now().timestamp())
                    ),
                ),
            ],
            schema: Some(serde_json::json!({
                "type": "object",
                "properties": {
                    "found": { "type": "boolean" },
                    "words": { "type": "string" },
                    "answer": { "type": "string" }
                },
                "required": ["found", "words", "answer"]
            })),
            max_tokens: Some(320),
            ..Question::with(Carries::OnlyTheirWords)
        };
        let said = self.brain.ask_once(&whole, false, &mut |_| {}).ok();
        let Some(said) = said else {
            // No model: the page speaks for itself.
            return Some(in_its_own_words(page, &looked_for));
        };
        let said = json_in(&said.text);
        // What it rests on, and not what else stands on the page: the name in
        // the row above is on it too.
        let words = said["words"].as_str().unwrap_or_default();
        let read = Page {
            text: match words.is_empty() {
                true => text,
                false => lines_with(&text, words),
            },
            ..page.clone()
        };
        let answer = said["answer"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if said["found"].as_bool() != Some(true) || answer.is_empty() {
            return None;
        }
        if !is_on_the_page(&answer, &read, question) {
            self.log("WARN", "an answer with more in it than the page, not said");
            return None;
        }
        // A name alone is an answer, and ends like one.
        Some(match answer.ends_with(char::is_alphanumeric) {
            true => format!("{answer}."),
            false => answer,
        })
    }

    fn found(&mut self, question: &str, words: &str, answer: String, page: &Page) -> Reply {
        if !self.is_private() {
            let kept = Kept {
                question: question.trim().to_string(),
                words: words.to_string(),
                answer: answer.clone(),
                title: page.title.clone(),
                address: page.address.clone(),
                at: Local::now().timestamp(),
            };
            if let Err(e) = self.parts.looked_up.add(kept) {
                self.log("WARN", &format!("what was looked up isn't kept: {e}"));
            }
        }
        let source = self.source();
        Reply::say(answer)
            .credit(match moves_on(question) {
                true => t!("looked_up.from_today", source = source, title = page.title),
                false => t!("looked_up.from", source = source, title = page.title),
            })
            .for_anyone()
            .choice(
                t!("looked_up.open_the_page"),
                format!("open {}", page.address),
            )
    }
}

fn when(at: i64) -> DateTime<Local> {
    Local
        .timestamp_opt(at, 0)
        .single()
        .unwrap_or_else(Local::now)
}

fn day(at: i64) -> String {
    when(at).format("%B %-d, %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_of_the_world_is_looked_up_first() {
        for yes in [
            "how many episodes are in season 2 of The Lanterns?",
            "how tall is the tower of Vell",
            "when was the harbor bridge built?",
            "what year did the ferry sink",
            "what is the population of Vell",
            "in what year was the lighthouse built",
        ] {
            assert!(wants_a_number(yes), "{yes}");
        }
        for no in [
            "how many inches are in a foot?",
            "how many days are in a leap year",
            "how many ounces in 2 pounds",
            "how do tides work",
            "how are you today",
            "how many of them were there",
            "who painted the harbor",
            "what is the capital of Vell",
        ] {
            assert!(!wants_a_number(no), "{no}");
        }
    }

    #[test]
    fn nobody_is_sent_to_look_it_up_themselves() {
        for homework in [
            "You can check the official website for the exact number.",
            "For the most accurate information, I recommend looking it up on IMDb.",
            "Check Wikipedia to be sure.",
        ] {
            assert!(is_homework(homework), "{homework}");
        }
        for not in [
            "The site was built in 1901.",
            "You can see the harbor from the hill.",
            "It was the first website of its kind.",
        ] {
            assert!(!is_homework(not), "{not}");
        }
    }

    #[test]
    fn how_i_ask_before_a_step_is_mine() {
        assert!(is_an_offer("Go ahead?") && is_an_offer(" I can't undo this step. "));
        assert!(!is_an_offer("Go ahead and tell me more?"));
    }

    #[test]
    fn asking_to_look_something_up() {
        let what = |w: &str| Some(Ask::For(w.into()));
        for (said, meant) in [
            ("look up the Pale Kites", what("the Pale Kites")),
            ("can you look Ada Lovelace up please?", what("Ada Lovelace")),
            ("look up \"pale kites band\"", what("pale kites band")),
            ("What does Wikipedia say about basalt?", what("basalt")),
            ("find Mount Erebus on wikipedia", what("Mount Erebus")),
            ("look it up", Some(Ask::That)),
            ("yes, look that up", Some(Ask::That)),
            ("what did you look up?", Some(Ask::WhatWas)),
            ("forget what you looked up", Some(Ask::Forget)),
            (
                "always look things up without asking me",
                Some(Ask::How(LookUp::Always)),
            ),
            (
                "ask me before you look things up",
                Some(Ask::How(LookUp::Ask)),
            ),
            (
                "never look anything up on the web",
                Some(Ask::How(LookUp::Never)),
            ),
            ("look up my notes", None),
            ("look up the file about taxes", None),
            ("find my lease online", None),
            ("things are looking up", None),
            ("look at this", None),
            ("clean up", None),
        ] {
            assert_eq!(understand(said), meant, "{said}");
        }
    }

    #[test]
    fn nothing_of_theirs_is_searched_for() {
        let theirs = ["Rosa".to_string()];
        for (question, words) in [
            ("who are the Pale Kites?", Some("Pale Kites")),
            (
                "when did the Pale Kites release their first album?",
                Some("Pale Kites release first album"),
            ),
            ("tell me about Mount Erebus", Some("Mount Erebus")),
            ("what is my neighbour's band called", None),
            ("who is Rosa's favorite singer", None),
            ("who wrote ~/Documents/plan.txt", None),
            ("who called from 5551234567", None),
            ("what is plan.txt about", None),
            ("who is it", None),
            // A computer and its door. A time and a title aren't one.
            ("who runs nas:8080", None),
            ("what answers at (attic:22)?", None),
            ("who is fe80::1", None),
            (
                "what happened in Oslo at 10:30",
                Some("happened Oslo 10:30"),
            ),
        ] {
            assert_eq!(words_for(question, &theirs).as_deref(), words, "{question}");
        }
    }

    #[test]
    fn the_same_question_is_known_again() {
        assert!(same_question(
            "who are the Pale Kites?",
            "Who were the pale kites"
        ));
        assert!(!same_question(
            "who are the Pale Kites?",
            "when did the pale kites start"
        ));
    }

    #[test]
    fn an_answer_rests_on_the_words_it_names() {
        let text = "Vell is a town.\n== Whips\nRole: Whip; Name: Bo Finch; Years: 1995\n\
                    Role: Whip in the upper house; Name: Ada Low; Years: 1994";
        let rests = lines_with(text, "Role: Whip in the upper house; Name: Ada Low");
        assert!(rests.contains("Ada Low") && !rests.contains("Bo Finch"));
    }

    #[test]
    fn some_answers_change_with_the_years() {
        for question in [
            "where are the next winter games",
            "who is the mayor of Oslo",
            "what is the largest city now",
            "who is the current owner of the club",
        ] {
            assert!(moves_on(question), "{question}");
        }
        for question in [
            "who was the first mayor of Oslo",
            "when did the ship sink",
            "who was president in 1912",
            "how tall is the tower",
        ] {
            assert!(!moves_on(question), "{question}");
        }
    }

    #[test]
    fn an_answer_has_to_be_on_the_page() {
        let page = Page {
            title: "Pale Kites".into(),
            text: "Pale Kites are a band from Oslo, formed in 1994.".into(),
            ..Page::default()
        };
        assert!(is_on_the_page(
            "They are a band from Oslo, since 1994.",
            &page,
            ""
        ));
        assert!(!is_on_the_page("They are a band from Bergen.", &page, ""));
        assert!(!is_on_the_page("They formed in 1997.", &page, ""));
    }

    #[test]
    fn not_knowing_is_heard() {
        for said in [
            "I don't know them.",
            "I'm not familiar with a band of that name. Is it local?",
            "I haven\u{2019}t heard of that one.",
        ] {
            assert!(admits_it(said), "{said}");
        }
        for said in [
            "I don't know how to do that yet.",
            "Paris is the capital of France.",
        ] {
            assert!(!admits_it(said), "{said}");
        }
    }

    #[test]
    fn a_question_that_is_turned_down_is_no_gap() {
        assert!(turns_it_down(
            "I don't know which accent is stupid because that's not how language works. Next?"
        ));
        assert!(!turns_it_down("I don't know who won it."));
        assert!(!turns_it_down(
            "I don't know who won it because my knowledge ends before that."
        ));
    }
}
