//! What they said about looking things up, what may go out for it, and what
//! was read before.
//!
//! The looking itself is in `from_pages`. What was found stays on this
//! computer, apart from what they told me, so the next time needs no internet.

use super::claims;
use super::engine::{Assistant, OnProgress, Session};
use super::from_pages::{stays_here, OnAPage};
use super::reply::Reply;
use super::schedule::same;
use crate::core::encyclopedia::{self, Found, Trouble};
use crate::core::keep;
use crate::core::settings::LookUp;
use crate::core::stores::Went;
use crate::t;
use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Longer searches find less.
const MOST_WORDS: usize = 8;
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

/// A question that waits for a yes before anything goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    question: String,
}

impl Wanted {
    pub(super) fn just(question: &str) -> Self {
        Self {
            question: question.to_string(),
        }
    }

    pub(super) fn question(&self) -> &str {
        &self.question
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

/// The words that carry a question, to know it again.
pub(super) fn carrying(question: &str) -> Vec<String> {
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

/// How many of the names and figures in an answer that nobody asked with stand
/// in a text, and how many there are.
pub(super) fn how_much_of_it(answer: &str, text: &str, question: &str) -> (usize, usize) {
    let split = |text: &str| -> std::collections::BTreeSet<String> {
        let low = text.to_lowercase();
        let words = low.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (there, asked) = (split(text), split(question));
    let mut told: Vec<String> = Vec::new();
    for sentence in claims::sentences(answer) {
        let words = sentence.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|w| w.len() > 1).skip(1);
        let names =
            words.filter(|w| w.starts_with(|c: char| c.is_ascii_digit() || c.is_uppercase()));
        told.extend(names.map(str::to_lowercase).filter(|w| !asked.contains(w)));
    }
    told.sort_unstable();
    told.dedup();
    (
        told.iter().filter(|w| there.contains(*w)).count(),
        told.len(),
    )
}

/// What the page itself says first, when no model could say it better.
pub(super) fn in_its_own_words(text: &str, words: &[String]) -> String {
    let has =
        |line: &&str| line.len() > 40 && words.iter().any(|w| line.to_lowercase().contains(w));
    let first = text.lines().find(has).or_else(|| text.lines().next());
    let first = first.unwrap_or_default();
    let said: Vec<&str> = claims::sentences(first).into_iter().take(2).collect();
    said.join(" ")
}

/// The site knows best which page is about it, so its order counts. A title
/// with more of the question in it goes before one with only the name.
pub(super) fn likeliest(hits: &[Found], words: &str) -> Vec<Found> {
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

impl Assistant {
    /// Names that say something about them: never a word to search for.
    pub(super) fn their_words(&self) -> Vec<String> {
        let user = self.learned.name().unwrap_or_default();
        user.split_whitespace().map(str::to_string).collect()
    }

    pub(super) fn site(&self) -> String {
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
    pub(super) fn source(&self) -> String {
        encyclopedia::name_of(&self.site())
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
                        if stays_here(&last, &last, &self.their_words()) {
                            return Some(Reply::sorry(t!("looked_up.that_stays_here")));
                        }
                        Wanted::just(&last)
                    }
                };
                self.look_it_up(&wanted, progress)
            }
            Ask::For(what) => {
                let offered = waiting.or_else(|| self.offered_to_look_up.take());
                let was_shown = offered.is_some_and(|wanted| wanted.question == what);
                if !was_shown && stays_here(&what, &what, &self.their_words()) {
                    return Some(Reply::sorry(t!("looked_up.that_stays_here")));
                }
                self.look_it_up(&Wanted::just(&what), progress)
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
                        let found = self.look_it_up(&wanted, progress);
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

    /// What was looked up, for the list of it.
    pub(super) fn keep_a_look(&mut self, kept: Kept) {
        if let Err(e) = self.parts.looked_up.add(kept) {
            self.log("WARN", &format!("what was looked up isn't kept: {e}"));
        }
    }

    /// What was read about it before, with its date.
    pub(super) fn read_before(&self, question: &str) -> Option<OnAPage> {
        let all = self.parts.looked_up.all().into_iter().rev();
        let mut all = all.filter(|one| !one.answer.is_empty());
        let kept = all.find(|one| same_question(&one.question, question))?;
        Some(OnAPage {
            title: kept.title,
            address: kept.address,
            text: t!(
                "looked_up.from_before",
                day = day(kept.at),
                answer = kept.answer
            ),
        })
    }

    pub(super) fn no_encyclopedia(&self, trouble: &Trouble) -> Reply {
        self.log("WARN", &format!("nothing looked up: {trouble}"));
        let reply = Reply::sorry(match trouble {
            Trouble::Unreachable(_) => t!("looked_up.cant_reach", source = self.source()),
            Trouble::Busy(_) => t!("get_picture.too_busy", source = self.source()),
            Trouble::Refused(_) | Trouble::Missing => {
                t!("looked_up.no_answer", source = self.source())
            }
        });
        reply.choice(t!("cloud_voice.try_again"), self.asked_for.clone())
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
}
