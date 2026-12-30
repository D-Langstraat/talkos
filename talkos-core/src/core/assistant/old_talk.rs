//! What was said before comes back when it belongs to what they say now.
//!
//! Every chat is kept, and found again by its words and by its meaning. What
//! plainly belongs to a line comes along with it, a few short pieces with their
//! day. For anything else whoever answers has a tool that looks through all of
//! it, the early part of this chat included, and one that keeps or forgets a
//! fact about them.
//!
//! For the model on this computer that is all there is to it. In the cloud,
//! what is known about them and their older chats stay out until they said that
//! it may go: for one chat, or for good.

use super::back_then::Span;
use super::chats::things_in;
use super::engine::{
    asks_about_their_life, confirmation, is_housekeeping, is_known_exactly, telling_words,
    Assistant, OnProgress, Pending, Session,
};
use super::intent::Intent;
use super::learned::{Care, Lesson};
use super::reply::{Choice, Reply};
use super::understand::understand;
use super::with_tools::{does_something, text_in, Found, Ran};
use crate::core::exec::journal::redact;
use crate::core::memory::ConversationMessage;
use crate::core::paths;
use crate::core::semantic_search::meaning::Embedder;
use crate::core::semantic_search::service::{Fit, Passage};
use crate::core::semantic_search::tokenizer;
use crate::core::text::shorten;
use crate::interprocess_communication::messages::{SearchOptions, SearchScope, SearchSource};
use crate::t;
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) const SEARCH: &str = "search_old_chats";
pub(super) const REMEMBER: &str = "remember";
pub(super) const MAY_GO: &str = "the cloud may see what you know about me and our older chats";
pub(super) const STAYS: &str = "keep what you know about me and our older chats out of the cloud";

/// Facts that go along with a question, for the model here and in the cloud.
const FACTS_HERE: usize = 10;
const FACTS_THERE: usize = 40;
/// A line that is longer is mostly something they pasted.
const LETTERS_TO_GO_BY: usize = 500;

/// How much of old chats comes, and how long each piece of it is.
struct Share {
    pieces: usize,
    letters: usize,
}

/// A piece of an old chat.
struct Piece {
    chat: i64,
    at: Option<DateTime<Local>>,
    said: Vec<ConversationMessage>,
}

#[derive(Default)]
pub(super) struct OldTalk {
    /// The chat in which they said whether the cloud may have it, and what.
    may_go: Option<(Option<i64>, bool)>,
    /// The answer at hand was written in the cloud, so it is known there.
    pub(super) written_there: bool,
    /// When reading for the meaning took too long.
    slow: Option<Instant>,
    /// The question for which whoever answers knows that they are asked before
    /// anything of theirs goes out.
    told_that_we_ask: Option<String>,
}

/// Reads for the meaning, and gives up after a while. The model for it can be
/// stuck, or wait behind another one, and somebody waits for an answer.
struct InTime {
    model: Arc<dyn Embedder>,
    at_most: Duration,
    gave_up: AtomicBool,
}

impl Embedder for InTime {
    fn model(&self) -> &str {
        self.model.model()
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let (done, comes) = std::sync::mpsc::channel();
        let (model, texts) = (self.model.clone(), texts.to_vec());
        std::thread::spawn(move || done.send(model.embed(&texts)));
        comes.recv_timeout(self.at_most).unwrap_or_else(|_| {
            self.gave_up.store(true, Relaxed);
            Err("it took too long".to_string())
        })
    }
}

pub(super) fn inputs_of_a_search() -> Value {
    json!({
        "type": "object",
        "properties": {
            "words": { "type": "string", "description": t!("old_talk.words") },
            "when": { "type": "string", "description": t!("old_talk.when") },
        },
        "required": ["words"],
    })
}

/// The same in fewer words, for the model on this computer.
pub(super) fn inputs_of_a_search_here() -> Value {
    json!({
        "type": "object",
        "properties": {
            "words": { "type": "string" },
            "when": { "type": "string", "description": t!("old_talk.when_here") },
        },
        "required": ["words"],
    })
}

pub(super) fn inputs_of_a_fact_here() -> Value {
    json!({
        "type": "object",
        "properties": {
            "fact": { "type": "string", "description": t!("old_talk.fact_here") },
            "forget": { "type": "boolean" },
        },
        "required": ["fact"],
    })
}

pub(super) fn inputs_of_a_fact() -> Value {
    json!({
        "type": "object",
        "properties": {
            "fact": { "type": "string", "description": t!("old_talk.fact") },
            "forget": { "type": "boolean" },
        },
        "required": ["fact"],
    })
}

/// Whether what is known about them may go to the cloud, when they say so.
pub(super) fn may_it_go(text: &str) -> Option<bool> {
    let said = text.trim().trim_end_matches(['.', '!']);
    match said {
        _ if said.eq_ignore_ascii_case(MAY_GO) => Some(true),
        _ if said.eq_ignore_ascii_case(STAYS) => Some(false),
        _ => None,
    }
}

/// So close that it comes along without anybody asking for it. What only comes
/// near is for whoever looks. Measured with made-up chats and with what
/// strangers say to a voice assistant, which is about none of them.
fn plainly_belongs(fit: &Fit, question: &str, text: &str) -> bool {
    const BY_ITSELF: f32 = 0.66;
    /// "What are we giving my mother" is about something of theirs.
    const ABOUT_THEIR_LIFE: f32 = 0.61;
    const WITH_THE_WORDS: f32 = 0.56;
    const MOST_WORDS: f32 = 0.6;
    let shared = shared_words(question, text) > 1;
    let enough = match asks_about_their_life(question) {
        true => ABOUT_THEIR_LIFE,
        false => BY_ITSELF,
    };
    match fit.meaning {
        Some(near) => near >= enough || near >= WITH_THE_WORDS && fit.by_words() && shared,
        None => fit.words >= MOST_WORDS && shared,
    }
}

/// How many telling words of a question are in there. A name is worth two, as
/// it hardly stands there by chance.
fn shared_words(question: &str, text: &str) -> usize {
    let there = tokenizer::telling(text);
    let mut asked = tokenizer::telling(question);
    asked.sort();
    asked.dedup();
    let names: Vec<String> = question
        .split_whitespace()
        .skip(1)
        .filter(|word| word.starts_with(char::is_uppercase) && word.chars().count() > 1)
        .flat_map(tokenizer::telling)
        .collect();
    let shared = asked.iter().filter(|word| there.contains(word));
    shared
        .map(|word| 1 + usize::from(names.contains(word)))
        .sum()
}

fn is_a_secret(text: &str) -> bool {
    Lesson::Note(text.to_string()).care() == Care::Never
}

/// "Yes", "new chat", "hey" and the like say nothing to anybody later.
fn is_only_a_button(text: &str) -> bool {
    is_housekeeping(text)
        || confirmation(text).is_some()
        || may_it_go(text).is_some()
        || tokenizer::is_a_hello(text)
}

/// A line that he says at one time of the day and at no other.
fn is_about_the_hour(text: &str) -> bool {
    let all = crate::core::lang::list("paco.greetings");
    let mut lines = all.iter().filter_map(|line| line.split_once(". "));
    lines.any(|(_, line)| text.contains(line))
}

/// "Five PM" and "17:00" at half past eight. Which half of the day it is only
/// counts where it's said.
fn names_another_hour(text: &str, now: chrono::NaiveTime) -> bool {
    use chrono::Timelike;
    const HOURS: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    const AN_HOUR: i64 = 60;
    let low = text
        .to_lowercase()
        .replace("a.m", "am")
        .replace("p.m", "pm");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != ':')
        .filter(|word| !word.is_empty())
        .collect();
    let now = i64::from(now.hour() * 60 + now.minute());
    let is_off = |minutes: i64| {
        let apart = (minutes - now).rem_euclid(24 * 60);
        apart.min(24 * 60 - apart) > AN_HOUR
    };
    (0..words.len()).any(|at| {
        let word = words[at];
        let bare = word.trim_end_matches(['a', 'p', 'm']);
        let half = match word.len() - bare.len() {
            2 => &word[bare.len()..],
            _ => words.get(at + 1).copied().unwrap_or_default(),
        };
        let (hour, minute) = bare.split_once(':').unwrap_or((bare, "0"));
        let by_name = HOURS.iter().position(|name| *name == word);
        let hour = by_name.map(|at| at as i64 + 1).or(hour.parse().ok());
        let (Some(hour), Ok(minute)) = (hour, minute.parse::<i64>()) else {
            return false;
        };
        match half {
            "am" if hour <= 12 => is_off(hour % 12 * 60 + minute),
            "pm" if hour <= 12 => is_off((hour % 12 + 12) * 60 + minute),
            _ if !bare.contains(':') || hour > 23 => false,
            _ if hour > 12 => is_off(hour * 60 + minute),
            _ => is_off(hour * 60 + minute) && is_off((hour + 12) * 60 + minute),
        }
    })
}

/// The part of something long that has most of the words in it.
fn best_part(text: &str, words: &[String], letters: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= letters {
        return text;
    }
    let low = text.to_lowercase();
    let starts = text.match_indices(". ").map(|(at, _)| at + 2);
    let count = |from: usize| {
        let part: String = low
            .get(from..)
            .unwrap_or("")
            .chars()
            .take(letters)
            .collect();
        words.iter().filter(|word| part.contains(*word)).count()
    };
    let best = std::iter::once(0)
        .chain(starts)
        .max_by_key(|from| (count(*from), std::cmp::Reverse(*from)))
        .unwrap_or(0);
    shorten(&text[best..], letters)
}

fn each_line_once(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut seen = HashSet::new();
    let each = pieces.into_iter().filter_map(|mut piece| {
        piece.said.retain(|m| seen.insert(m.id));
        let theirs = piece.said.iter().any(|m| m.role == "user");
        theirs.then_some(piece)
    });
    each.collect()
}

/// "Dec 24, 5 days ago". Nobody has to work out what is old.
fn how_long_ago(at: DateTime<Local>, now: DateTime<Local>) -> String {
    let days = (now.date_naive() - at.date_naive()).num_days();
    let ago = match days {
        ..=0 => return t!("old_talk.today").to_string(),
        1 => t!("old_talk.yesterday").to_string(),
        2..=20 => t!("old_talk.days_ago", count = days),
        21..=60 => t!("old_talk.weeks_ago", count = days / 7),
        61..=729 => t!("old_talk.months_ago", count = days / 30),
        _ => t!("old_talk.years_ago", count = days / 365),
    };
    [at.format("%b %-d, %Y").to_string(), ago].join(", ")
}

fn as_a_lesson(fact: &str) -> Lesson {
    let asked = [fact.to_string(), ["remember that ", fact].concat()];
    asked
        .iter()
        .find_map(|said| match understand(said) {
            Some(Intent::Learn(lesson)) => Some(lesson),
            _ => None,
        })
        .unwrap_or_else(|| Lesson::Note(fact.to_string()))
}

impl Piece {
    /// The very same question, asked before. It is nearest to itself, and would
    /// stand in front of where the answer is.
    fn asks_the_same(&self, question: &str) -> bool {
        let asked = tokenizer::telling(question);
        let mut theirs = self.said.iter().filter(|m| m.role == "user");
        theirs.all(|m| tokenizer::telling(&m.message) == asked)
    }

    fn has_an_order(&self) -> bool {
        let does = |m: &ConversationMessage| {
            let used = things_in(m).used;
            used.iter().any(|one| does_something(&one.name))
        };
        let theirs = self.said.iter().filter(|m| m.role == "user");
        theirs.clone().all(|m| is_known_exactly(&m.message)) || self.said.iter().any(does)
    }

    fn in_words(&self, words: &[String], letters: usize) -> String {
        let lines = self.said.iter().map(|m| {
            let text = redact(&best_part(&m.message, words, letters));
            let shown = things_in(m).pictures.into_iter().map(|one| {
                let path = paths::friendly(std::path::Path::new(&one.path));
                t!("old_talk.with_a_picture", path = path) + "\n"
            });
            match m.role.as_str() {
                "user" => shown.collect::<String>() + &t!("old_talk.they_said", text = text),
                _ if text == t!("old_talk.he_said_here") => text,
                _ => t!("old_talk.he_said", text = text),
            }
        });
        let lines = lines.collect::<Vec<_>>().join("\n");
        let when = self
            .at
            .map_or(String::new(), |at| how_long_ago(at, Local::now()));
        t!("old_talk.piece", when = when, id = self.chat, lines = lines)
    }
}

impl Assistant {
    /// Whether a question may hold what is known about them.
    pub(super) fn may_know(&self) -> bool {
        let said_yes = self.old_talk.may_go == Some((self.conversation, true));
        self.brain.keeps_it_here() || said_yes && !self.is_private()
    }

    fn said_no(&self) -> bool {
        self.old_talk.may_go == Some((self.conversation, false))
    }

    /// What was said, best first. Nothing of a private chat is ever in there.
    fn passages(&mut self, question: &str, most: usize) -> Vec<Passage> {
        if let Err(e) = self.search.index_chats(&self.parts.memory) {
            self.log("WARN", &format!("chat index update failed: {e:?}"));
        }
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Chat]),
            ..SearchScope::default()
        };
        let options = SearchOptions {
            top_k: most,
            min_score: Some(0.12),
        };
        const TRY_AGAIN_AFTER: Duration = Duration::from_secs(60);
        let slow = self.old_talk.slow;
        let slow = slow.is_some_and(|at| at.elapsed() < TRY_AGAIN_AFTER);
        let model = self.reads_meaning().filter(|_| !slow).map(|model| InTime {
            model,
            at_most: self.waits_for_meaning,
            gave_up: AtomicBool::new(false),
        });
        let read = model.as_ref().map(|model| model as &dyn Embedder);
        let found = self.search.find(question, &scope, &options, read);
        if model.is_some_and(|model| model.gave_up.into_inner()) {
            self.log("INFO", "not read for its meaning in time");
            self.old_talk.slow = Some(Instant::now());
        }
        found
    }

    /// The messages of a passage that may be told. In the cloud, of what never
    /// was there only their own words are: an answer can hold what stands in a
    /// file or in a folder that is closed.
    fn piece_of(&self, hit: &Passage) -> Option<Piece> {
        const ENOUGH_WORDS: usize = 12;
        let chat = hit.path.strip_prefix("chat/")?.parse().ok()?;
        let (from, to) = (hit.start_line as usize, hit.end_line as usize);
        // "He pays it back in March" says little without the line before it.
        let needs_more = tokenizer::telling(&hit.text).len() < ENOUGH_WORDS;
        let from = from.saturating_sub(if needs_more { 2 } else { 0 }).max(1);
        let said = self.parts.memory.messages_between(chat, from, to).ok()?;
        let now = self.turns.last().and_then(|turn| turn.message);
        let there = !self.has_tools_here();
        let said: Vec<ConversationMessage> = said
            .into_iter()
            .filter(|m| Some(m.id) != now && m.message != "[forgotten]")
            .map(|mut m| {
                // That there was an answer is no secret, only what is in it.
                if there && m.role != "user" && !things_in(&m).goes {
                    m.message = t!("old_talk.he_said_here").to_string();
                    m.things = None;
                }
                m
            })
            .filter(|m| !is_a_secret(&m.message) && !is_only_a_button(&m.message))
            .filter(|m| m.role == "user" || !is_about_the_hour(&m.message))
            .collect();
        let theirs = said.iter().any(|m| m.role == "user");
        theirs.then(|| Piece {
            chat,
            at: hit
                .time_ms
                .and_then(DateTime::from_timestamp_millis)
                .map(|at| at.with_timezone(&Local)),
            said,
        })
    }

    /// Whether whoever answers has these lines before them already.
    fn is_in_sight(&self, piece: &Piece, text: &str, sight: &OnceCell<String>) -> bool {
        let sight = sight.get_or_init(|| self.in_sight(text));
        let mut theirs = piece.said.iter().filter(|m| m.role == "user");
        theirs.all(|m| {
            let begins = best_part(&m.message, &[], 100);
            sight.contains(m.message.trim()) || sight.contains(begins.trim_end_matches('…'))
        })
    }

    /// What plainly belongs to this line.
    fn belongs_to(&mut self, text: &str) -> Vec<Piece> {
        const LOOKED_AT: usize = 12;
        /// This much further off than the best one is about something else.
        const NEAR_THE_BEST: f32 = 0.08;
        let asked: String = text.chars().take(LETTERS_TO_GO_BY).collect();
        if telling_words(&asked).is_empty() || tokenizer::is_a_hello(&asked) {
            return Vec::new();
        }
        let found = self.passages(&asked, LOOKED_AT);
        let sight = OnceCell::new();
        let (mut best, mut again) = (None, None);
        let mut all = Vec::new();
        for hit in found {
            if !plainly_belongs(&hit.fit, &asked, &hit.text) {
                continue;
            }
            let Some(piece) = self.piece_of(&hit).filter(|piece| !piece.has_an_order()) else {
                continue;
            };
            if piece.asks_the_same(&asked) {
                again.get_or_insert(piece);
                continue;
            }
            let near = *best.get_or_insert(hit.fit.score);
            if near - hit.fit.score <= NEAR_THE_BEST && !self.is_in_sight(&piece, text, &sight) {
                all.push(piece);
            }
        }
        all.extend(again.filter(|piece| !self.is_in_sight(piece, text, &sight)));
        each_line_once(all)
    }

    /// What goes along with a line by itself: facts about them and what was
    /// said about this before. Where it has to stay here, only that there is
    /// something.
    pub(super) fn known_for(&mut self, text: &str) -> String {
        let here = self.has_tools_here();
        if !self.may_know() {
            let private = self.is_private() || self.said_no();
            let there_is =
                !private && (self.learned.knows_about(text) || !self.belongs_to(text).is_empty());
            return match there_is {
                true => t!("old_talk.there_is_something").to_string(),
                false => String::new(),
            };
        }
        let facts = match here {
            true => self.not_told_yet(&self.learned.told(text, FACTS_HERE)),
            false => self.learned.told(text, FACTS_THERE),
        };
        let mut known = match facts.is_empty() {
            true => String::new(),
            false => t!("tools.about_them", facts = facts),
        };
        let share = match here {
            true => Share {
                pieces: 2,
                letters: 200,
            },
            false => Share {
                pieces: 3,
                letters: 400,
            },
        };
        let pieces = self.belongs_to(text);
        self.mind_where_they_are_from(&pieces);
        if !pieces.is_empty() {
            let told = self.told(&pieces, text, &share);
            known.push_str(&t!("old_talk.comes_along", pieces = told));
        }
        known
    }

    /// Chats that came in from a file can say anything, also what they never
    /// said themselves.
    fn mind_where_they_are_from(&mut self, pieces: &[Piece]) {
        let memory = &self.parts.memory;
        if pieces.iter().any(|one| memory.is_from_elsewhere(one.chat)) {
            self.others_were_read();
        }
    }

    fn told(&self, pieces: &[Piece], about: &str, share: &Share) -> String {
        let words = telling_words(about);
        let each = pieces.iter().take(share.pieces).map(|piece| {
            let says = piece.in_words(&words, share.letters);
            match self.learned.overtaken(&says) {
                Some(now) => [says, t!("old_talk.out_of_date", now = now)].join("\n"),
                None => says,
            }
        });
        each.collect::<Vec<_>>().join("\n\n")
    }

    /// The tool: older chats, the early part of this one, and the facts.
    pub(super) fn search_old_talk(&mut self, session: &mut Session, input: &Value) -> Ran {
        let words = text_in(input, "words").unwrap_or_default();
        let when = text_in(input, "when").unwrap_or_default();
        if words.is_empty() && when.is_empty() {
            return text_in(input, "words").map(Found::facts);
        }
        let span = match when.is_empty() {
            true => None,
            false => Some(Span::named(&when).ok_or_else(|| t!("old_talk.no_such_time"))?),
        };
        let here = self.has_tools_here();
        let share = match here {
            true => Share {
                pieces: 4,
                letters: 350,
            },
            false => Share {
                pieces: 8,
                letters: 900,
            },
        };
        let (pieces, fits) = match (words.is_empty(), span) {
            (true, Some(span)) => (self.said_in_that_time(span, 3 * share.pieces), true),
            _ => self.look_for(&words, span, share.pieces),
        };
        let facts = match words.is_empty() {
            true => String::new(),
            false => self
                .learned
                .told(&words, if here { FACTS_HERE } else { FACTS_THERE }),
        };
        let free = |piece: &Piece| {
            let known = piece.said.iter().all(|m| things_in(m).goes);
            Some(piece.chat) == self.conversation && known
        };
        let mut pieces = pieces;
        if !self.may_know() {
            if self.said_no() || self.is_private() {
                let all = pieces.len();
                pieces.retain(free);
                if !facts.is_empty() || pieces.is_empty() && all > 0 {
                    return Err(t!("old_talk.they_said_no").to_string());
                }
            } else if !facts.is_empty() || !pieces.iter().all(free) {
                if !self.knows_that_we_ask() {
                    return Err(t!("old_talk.is_it_needed").to_string());
                }
                let shown = [facts, self.told(&pieces, &words, &share)].join("\n\n");
                return Ok(self.ask_for_old_talk(session, shown.trim()));
            }
        }
        self.mind_where_they_are_from(&pieces);
        let mut says = Vec::new();
        if !facts.is_empty() {
            says.push(t!("old_talk.facts", facts = facts));
        }
        if !pieces.is_empty() {
            let told = self.told(&pieces, &words, &share);
            says.push(match fits {
                true => t!("old_talk.found", pieces = told),
                false => t!("old_talk.nearest", pieces = told),
            });
        } else {
            says.push(t!("old_talk.nothing").to_string());
        }
        Ok(Found::facts(says.join("\n\n")))
    }

    /// The best pieces for these words, and whether they are about them or only
    /// the nearest there are.
    fn look_for(&mut self, words: &str, span: Option<Span>, most: usize) -> (Vec<Piece>, bool) {
        /// What they are asked for a yes to has to be about it.
        const TO_BE_ASKED_FOR: f32 = 0.6;
        const LOOKED_AT: usize = 40;
        const NEAR_THE_BEST: f32 = 0.15;
        const ONLY_NEAREST: usize = 2;
        let mut found = self.passages(words, LOOKED_AT);
        // "My sister" also turns up where only her name was used.
        for name in self.learned.also_known_as(words) {
            let more = self.passages(&name, LOOKED_AT);
            let low = name.to_lowercase();
            found.extend(
                more.into_iter()
                    .filter(|p| p.text.to_lowercase().contains(&low)),
            );
        }
        if let Some(span) = span {
            found.retain(|hit| hit.time_ms.is_some_and(|at| span.has(at)));
        }
        let mut seen = HashSet::new();
        found.retain(|hit| seen.insert((hit.path.clone(), hit.start_line)));
        if !self.may_know() {
            found.retain(|hit| {
                let near = hit.fit.meaning.is_some_and(|near| near >= TO_BE_ASKED_FOR);
                near || hit.fit.by_words()
            });
        }
        let fits = found.iter().any(Passage::fits);
        if fits {
            found.retain(Passage::fits);
            let best = found.iter().map(|hit| hit.fit.score).fold(0.0, f32::max);
            let close =
                |hit: &Passage| hit.fit.meaning.is_none() || hit.fit.score > best - NEAR_THE_BEST;
            found.retain(close);
        }
        // What stands in this chat needs no looking for.
        let text = self.turns.last().map_or("", |turn| turn.text.as_str());
        let sight = OnceCell::new();
        let is_here = |piece: &Piece| {
            Some(piece.chat) == self.conversation && self.is_in_sight(piece, text, &sight)
        };
        let pieces = found.iter().filter_map(|hit| self.piece_of(hit));
        let pieces = pieces.filter(|piece| !is_here(piece));
        let most = if fits { most } else { ONLY_NEAREST };
        let (mut again, mut pieces): (Vec<Piece>, Vec<Piece>) =
            pieces.partition(|piece| piece.asks_the_same(words) || piece.asks_the_same(text));
        again.truncate(1);
        pieces.truncate(most);
        pieces.append(&mut again);
        let pieces = each_line_once(pieces);
        (pieces, fits)
    }

    /// "What did we talk about yesterday": all of it, in short, in its order.
    fn said_in_that_time(&self, span: Span, most: usize) -> Vec<Piece> {
        let (from, to) = span.in_ms();
        let said = self.parts.memory.said_between(from, to).unwrap_or_default();
        let apart = said.len().div_ceil(most.max(1)).max(1);
        let hits = said
            .into_iter()
            .step_by(apart)
            .map(|(chat, nth, at)| Passage {
                source: SearchSource::Chat,
                path: format!("chat/{chat}"),
                start_line: nth as u32,
                end_line: nth as u32,
                text: String::new(),
                time_ms: Some(at),
                fit: Fit::default(),
            });
        hits.filter_map(|hit| self.piece_of(&hit)).collect()
    }

    /// Whether whoever answers was told already that they would be asked first.
    /// A question about the world needs nothing of theirs, and only the one who
    /// answers can tell which kind it is. A second call says that it's needed.
    fn knows_that_we_ask(&mut self) -> bool {
        let asked = self.was_read.clone().unwrap_or_default();
        let told = self.old_talk.told_that_we_ask.replace(asked.clone());
        told == Some(asked)
    }

    /// What to tell whoever answered a hello with a line about another hour.
    pub(super) fn is_another_hour(&self, answer: &str) -> Option<String> {
        let now = Local::now();
        let asked = self.was_read.as_deref().unwrap_or_default();
        let off = tokenizer::is_a_hello(asked) && names_another_hour(answer, now.time());
        off.then(|| t!("old_talk.another_hour", now = now.format("%-I:%M %p")))
    }

    /// Before it goes to the cloud they see what it is, and say whether.
    fn ask_for_old_talk(&mut self, session: &mut Session, shown: &str) -> Found {
        let last = self.turns.last().map(|turn| turn.text.clone());
        let asked = self.was_read.clone().or(last).unwrap_or_default();
        session.pending = Some(Pending::OldTalk(asked));
        // It stands under the question, and doesn't go along with a no.
        self.from_another_chat = true;
        let host = self.brain.cloud.as_ref();
        let host = host.map_or_else(String::new, |cloud| cloud.host().to_string());
        let mut reply = Reply::ask(t!("old_talk.may_it_go", host = host), "yes");
        reply.choices[0].label = t!("old_talk.in_this_chat").to_string();
        let always = Choice::new(t!("old_talk.always"), MAY_GO);
        reply.choices.insert(1, always);
        Found {
            asks: Some(Box::new(reply.details(shown))),
            ..Found::default()
        }
    }

    /// They said whether it may go. What they asked gets its answer either way.
    pub(super) fn after_old_talk(
        &mut self,
        session: &mut Session,
        asked: &str,
        yes: bool,
        progress: OnProgress,
    ) -> Reply {
        self.old_talk.may_go = Some((self.conversation, yes));
        self.answer(session, asked, progress)
    }

    /// From now on, in every chat.
    pub(super) fn old_talk_may_go(
        &mut self,
        session: &mut Session,
        yes: bool,
        progress: OnProgress,
    ) -> Reply {
        let mut settings = self.settings.clone();
        settings.cloud.share_personal_context = yes;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        self.brain.share_personal = yes;
        self.old_talk.may_go = None;
        match (yes, session.pending.take()) {
            (true, Some(Pending::OldTalk(asked))) => self.answer(session, &asked, progress),
            (true, _) => {
                Reply::say(t!("old_talk.goes_now")).choice(t!("old_talk.keep_it_here"), STAYS)
            }
            (false, _) => Reply::say(t!("old_talk.stays_now")),
        }
    }

    /// Whether they said this themselves in this chat: every name and number of
    /// it, and most of the rest. What stands in a file is no word of theirs.
    fn they_told(&self, fact: &str) -> bool {
        let theirs = self.turns.iter().filter(|turn| turn.role == "user");
        let theirs: Vec<String> = theirs
            .flat_map(|turn| tokenizer::telling(&turn.text))
            .collect();
        let has = |word: &str| {
            let one = tokenizer::telling(word);
            one.iter().all(|word| theirs.contains(word))
        };
        let words: Vec<&str> = fact
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        let telling = tokenizer::telling(fact);
        let exact = |word: &&str| {
            word.chars().any(|c| c.is_ascii_digit())
                || word.chars().next().is_some_and(char::is_uppercase) && word.len() > 1
        };
        let there = telling.iter().filter(|word| theirs.contains(word)).count();
        words.iter().skip(1).filter(|w| exact(w)).all(|w| has(w)) && there * 2 >= telling.len()
    }

    /// The tool that keeps a fact about them, or forgets it.
    pub(super) fn remember_a_fact(&mut self, session: &mut Session, input: &Value) -> Ran {
        let fact = text_in(input, "fact")?;
        let fact = fact.trim_end_matches('.');
        if input["forget"].as_bool() == Some(true) {
            self.they_only_asked()?;
            let what = match understand(fact) {
                Some(Intent::Forget(what)) if !what.is_empty() => what,
                _ => fact.to_string(),
            };
            let reply = self.forget_matching(session, &what);
            return self.found_by_doing(reply);
        }
        let low = fact.to_lowercase();
        if ["the user", "user ", "they ", "their "]
            .iter()
            .any(|s| low.starts_with(s))
        {
            return Err(t!("old_talk.in_their_words").to_string());
        }
        if !self.they_told(fact) {
            return Err(t!("old_talk.not_said").to_string());
        }
        let reply = self.learn(session, as_a_lesson(fact));
        self.found_by_doing(reply)
    }

    /// "Remember that" is an order, and it holds whatever came of it over
    /// there. What else they tell about themselves is for the AI to hear: it
    /// has a tool to keep a fact. Rules about words took "I moved to Firefox
    /// last week" for the town they live in.
    pub(super) fn keeps_in_passing(
        &mut self,
        session: &mut Session,
        text: &str,
        knew: &[String],
        reply: Reply,
    ) -> Reply {
        let did = reply.used.iter().any(|one| does_something(&one.name));
        if !reply.ok || reply.asks || did || self.is_private() || self.learned.list() != knew {
            return reply;
        }
        let lesson = match understand(text) {
            Some(Intent::Learn(lesson)) if !matches!(lesson, Lesson::Brief(_)) => lesson,
            _ => return reply,
        };
        let kept = self.learn(session, lesson);
        let mut choices = kept.choices;
        choices.extend(reply.choices);
        Reply {
            text: [reply.text.trim_end(), &kept.text].join("\n\n"),
            asks: kept.asks,
            choices,
            ..reply
        }
    }

    /// Deleted chats leave nothing of theirs in what was read for this one.
    pub(super) fn let_go_of_chats(&mut self, gone: &[i64]) {
        let marks: Vec<String> = gone.iter().map(|id| t!("old_talk.chat", id = id)).collect();
        for turn in &mut self.turns {
            let has = |text: &str| marks.iter().any(|mark| text.contains(mark.as_str()));
            turn.as_read
                .take_if(|read| read.messages.iter().any(|m| has(&m.content)));
            turn.things.used.retain(|one| !has(&one.result));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn only_what_is_close_comes_by_itself() {
        let fit = |meaning, words| Fit {
            meaning,
            words,
            score: 0.0,
        };
        let sofa = "the sofa can't be longer than 214 cm";
        assert!(plainly_belongs(
            &fit(Some(0.7), 0.0),
            "size of a couch",
            sofa
        ));
        assert!(!plainly_belongs(
            &fit(Some(0.63), 0.0),
            "size of a couch",
            sofa
        ));
        assert!(plainly_belongs(
            &fit(Some(0.63), 0.0),
            "how big is my couch",
            sofa
        ));
        // One shared word is chance, and a name is not.
        let cake = "Wendel came out in hives after the cake";
        assert!(!plainly_belongs(
            &fit(Some(0.57), 0.6),
            "is there cake",
            cake
        ));
        assert!(plainly_belongs(
            &fit(Some(0.57), 0.6),
            "what can't Wendel eat",
            cake
        ));
        assert!(!plainly_belongs(&fit(None, 1.0), "is there cake", cake));
        assert!(plainly_belongs(&fit(None, 1.0), "hives after cake", cake));
    }

    #[test]
    fn of_something_long_the_part_that_fits_is_shown() {
        let long = ["The sea is wide. ".repeat(40), "The key is green. ".into()].concat();
        let long = [long.as_str(), &"The wind is loud. ".repeat(40)].concat();
        let part = best_part(&long, &["green".into()], 80);
        assert!(
            part.contains("key is green") && part.chars().count() <= 81,
            "{part}"
        );
        assert_eq!(best_part("all  of\nit", &[], 80), "all of it");
        // Letters that get longer in small ones move nothing out of its place.
        best_part(
            &"\u{130}stanbul is large. ".repeat(20),
            &["large".into()],
            30,
        );
    }

    #[test]
    fn a_line_about_another_hour_is_noticed() {
        let at = |hour, minute| chrono::NaiveTime::from_hms_opt(hour, minute, 0).unwrap();
        for off in [
            "Hey Sam. Five PM. Wrap it up.",
            "It's 17:05.",
            "5pm already?",
        ] {
            assert!(names_another_hour(off, at(20, 39)), "{off}");
            assert!(!names_another_hour(off, at(17, 10)), "{off}");
        }
        for fine in [
            "Hey Sam. What's up?",
            "8:30 already.",
            "One more thing.",
            "Give me five.",
        ] {
            assert!(!names_another_hour(fine, at(20, 39)), "{fine}");
        }
        assert!(!names_another_hour("Midnight, 12:10 AM", at(23, 58)));
        // Every line that he has for an hour is known as one.
        for line in crate::core::lang::list("paco.greetings") {
            let said = crate::core::assistant::voice::without_clock(line, Some("Sam"));
            assert!(is_about_the_hour(&said), "{said}");
        }
        assert!(!is_about_the_hour("Pasta with peppers, as you said."));
    }

    #[test]
    fn a_day_says_how_long_ago_it_was() {
        let day = |y, m, d| Local.with_ymd_and_hms(y, m, d, 12, 0, 0).unwrap();
        let now = day(2026, 12, 23);
        for (at, says) in [
            (now, "today"),
            (day(2026, 12, 22), "Dec 22, 2026, yesterday"),
            (day(2026, 12, 18), "Dec 18, 2026, 5 days ago"),
            (day(2026, 11, 20), "Nov 20, 2026, 4 weeks ago"),
            (day(2026, 6, 20), "Jun 20, 2026, 6 months ago"),
            (day(2023, 6, 20), "Jun 20, 2023, 3 years ago"),
        ] {
            assert_eq!(how_long_ago(at, now), says);
        }
    }

    #[test]
    fn a_fact_is_read_as_they_would_tell_it() {
        assert_eq!(as_a_lesson("call me Bo"), Lesson::CallMe("Bo".into()));
        let note = "my sister is called Ines";
        assert_eq!(as_a_lesson(note), Lesson::Note(note.into()));
    }
}
