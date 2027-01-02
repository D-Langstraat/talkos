//! What a friend would remember.
//!
//! Lasting facts, such as a name, a birthday or how someone likes their
//! answers, are kept on this computer in words the user can read, correct and
//! delete. Facts are noticed in ordinary talk as well as after "remember that",
//! and noticing one is always said out loud. Recall needs no model.

use super::facts::{self, Fact, Statement, Tense};
use super::manner;
use super::order_about;
use super::speaking_up::Topic;
use super::told;
use crate::core::boxes::Kind;
use crate::core::memory::MemoryCache;
pub(super) use crate::core::ways::Way;
use crate::core::ways::{tidy, How, New, Ways};
use crate::t;
use chrono::{Datelike, NaiveDate};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const KEY: &str = "assistant.learned";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lesson {
    CallMe(String),
    /// Short answers when true, fuller ones when false.
    Brief(bool),
    /// "When I say music, open Spotify."
    Means {
        word: String,
        app: String,
    },
    /// "I meant the folder": from now on, these words are that request.
    Wants {
        said: String,
        meant: String,
    },
    /// They took it back: these words were no wish for that request.
    NotThat {
        said: String,
        took_for: String,
    },
    /// Something I don't bring up by myself any more.
    Hush(Topic),
    /// Anything else, in the user's words: "my sister's name is Ana".
    Note(String),
}

/// A lesson, the day it was learned and, if it is over, the day it ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    lesson: Lesson,
    since: String,
    #[serde(default)]
    learned_ms: i64,
    /// What the note says, when it is of a kind that can change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fact: Option<Fact>,
    /// True once and not any more. Kept, because "where did I work before?"
    /// is a fair question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<String>,
    /// The conversation it was said in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chat: Option<i64>,
    /// Picked up from how a request turned out, and not told.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    picked_up: bool,
    /// Mistakes it replaced, so that forgetting reaches them too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    before: Vec<Lesson>,
}

/// The box that a lesson is in: how somebody says things, or who they are.
fn its_box(lesson: &Lesson) -> Kind {
    match lesson {
        Lesson::Means { .. }
        | Lesson::Wants { .. }
        | Lesson::NotThat { .. }
        | Lesson::Brief(_)
        | Lesson::Hush(_) => Kind::HowTheyTalk,
        Lesson::CallMe(_) | Lesson::Note(_) => Kind::AboutThem,
    }
}

fn all_kept(db: &Connection) -> Vec<Kept> {
    let ask = "SELECT value FROM kv_memory WHERE key = ?1";
    let text: Option<String> = db.query_row(ask, [KEY], |row| row.get(0)).ok();
    text.and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn lessons_in(db: &Connection, kind: Kind) -> usize {
    let all = all_kept(db);
    all.iter().filter(|k| its_box(&k.lesson) == kind).count()
}

/// All of them as they are kept, for a file that goes along.
pub fn lessons_as_text(db: &Connection, kind: Kind) -> Option<String> {
    let mut all = all_kept(db);
    all.retain(|k| its_box(&k.lesson) == kind);
    let text = serde_json::to_string_pretty(&all).ok()?;
    (!all.is_empty()).then_some(text)
}

pub fn drop_lessons_in(db: &Connection, kind: Kind) -> rusqlite::Result<()> {
    let all = all_kept(db);
    let stay: Vec<&Kept> = all.iter().filter(|k| its_box(&k.lesson) != kind).collect();
    if stay.len() == all.len() {
        return Ok(());
    }
    let text = serde_json::to_string(&stay).unwrap_or_else(|_| "[]".into());
    let change = "UPDATE kv_memory SET value = ?1 WHERE key = ?2";
    db.execute(change, [text.as_str(), KEY]).map(|_| ())
}

/// What came of keeping a lesson.
#[derive(Debug, Clone, PartialEq)]
pub enum KeptAs {
    New,
    /// Known already.
    Same,
    /// The world changed; the old version is history now.
    Changed(String),
    /// The old version was wrong.
    Corrected(String),
    /// Something is over, and nothing took its place.
    Over(String),
}

/// How a fact may be kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Care {
    /// Keep it and say so.
    Keep,
    /// Health, money and the like: ask first.
    Ask,
    /// Passwords and card numbers are never kept.
    Never,
}

impl Lesson {
    /// How it reads back to the user.
    pub fn describe(&self) -> String {
        match self {
            Lesson::CallMe(name) => t!("learned.you_go_by", name = name),
            Lesson::Brief(true) => t!("learned.you_like_short_answers").to_string(),
            Lesson::Brief(false) => t!("learned.you_like_fuller_answers").to_string(),
            Lesson::Means { word, app } => {
                t!("learned.when_you_say_you_mean", word = word, app = app)
            }
            Lesson::Wants { said, meant } => {
                t!("learned.when_you_say_you_want", said = said, meant = meant)
            }
            Lesson::NotThat { said, took_for } => {
                t!(
                    "learned.these_words_dont_mean",
                    said = said,
                    took_for = took_for
                )
            }
            Lesson::Hush(topic) => t!(
                "learned.you_dont_want_to_hear_about",
                in_words = topic.in_words()
            ),
            Lesson::Note(text) => match self.statement() {
                Some(s) if s.fact.kind.is_empty() => sentence(&to_second_person(text)),
                Some(s) => s.fact.in_words(s.tense).map_or_else(
                    || sentence(&to_second_person(without_marker(text))),
                    |t| sentence(&t),
                ),
                None => sentence(&to_second_person(text)),
            },
        }
    }

    fn statement(&self) -> Option<Statement> {
        match self {
            Lesson::Note(text) => facts::read_kept(text),
            _ => None,
        }
    }

    /// What a note is about: "my sister's name" in "my sister's name is Ana".
    /// A new note about the same thing takes the old one's place.
    fn subject(text: &str) -> Option<String> {
        let lower = text.to_lowercase();
        ["is", "are", "was", "will be", "changed to", "moved to"]
            .iter()
            .filter_map(|verb| lower.find(&format!(" {verb} ")))
            .min()
            .map(|at| {
                lower[..at]
                    .trim_start_matches("my ")
                    .trim_start_matches("the ")
                    .to_string()
            })
    }

    /// "The key is under the mat" and "the key is in the shed", or a size of 42
    /// and one of 43. "My dog is called Rex" and "my dog is afraid of thunder"
    /// go together, so both stay. Where that isn't plain, both stay as well:
    /// one fact too many does less harm than one that is lost.
    fn cant_both_be_true(a: &str, b: &str) -> bool {
        let about = (Self::subject(a), Self::subject(b));
        if !matches!(&about, (Some(a), Some(b)) if a == b) {
            return false;
        }
        let value = |text: &str| {
            let said = text.to_lowercase();
            let after = ["is", "are", "was", "will be", "changed to", "moved to"]
                .iter()
                .filter_map(|verb| {
                    let verb = format!(" {verb} ");
                    said.find(&verb).map(|at| (at, at + verb.len()))
                })
                .min()
                .map(|(_, after)| after)?;
            Some(facts::sort_of(&said[after..]))
        };
        match (value(a), value(b)) {
            (Some(a), Some(b)) => a != facts::Sort::Other && a == b,
            _ => false,
        }
    }

    fn replaced_by(&self, new: &Lesson) -> bool {
        match (self, new) {
            (Lesson::CallMe(_), Lesson::CallMe(_)) | (Lesson::Brief(_), Lesson::Brief(_)) => true,
            (Lesson::Means { word: a, .. }, Lesson::Means { word: b, .. }) => a == b,
            (Lesson::Wants { said: a, .. }, Lesson::Wants { said: b, .. }) => key(a) == key(b),
            (Lesson::NotThat { .. }, Lesson::NotThat { .. }) => self == new,
            (Lesson::Hush(a), Lesson::Hush(b)) => a == b,
            (Lesson::Note(a), Lesson::Note(b)) => {
                a.eq_ignore_ascii_case(b) || Self::cant_both_be_true(a, b)
            }
            _ => false,
        }
    }

    pub fn care(&self) -> Care {
        let Lesson::Note(text) = self else {
            return Care::Keep;
        };
        let lower = format!(" {} ", text.to_lowercase());
        let any = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        let long_number = text
            .split(|c: char| !c.is_ascii_digit() && c != ' ' && c != '-')
            .any(|run| run.chars().filter(char::is_ascii_digit).count() >= 12);
        if long_number
            || any(&[
                "password",
                "passcode",
                " pin ",
                " pin is",
                "card number",
                "security code",
                "cvv",
                "social security",
                " ssn",
                "api key",
                "private key",
                "recovery phrase",
                "secret key",
            ])
        {
            return Care::Never;
        }
        if any(&[
            "allerg",
            "diagnos",
            "medication",
            "medicine",
            "pills",
            "disease",
            "cancer",
            "therap",
            "depress",
            "anxiety",
            "pregnan",
            "doctor",
            "illness",
            "disab",
            "salary",
            " debt",
            " owe ",
            "bank balance",
            "savings",
            "mortgage",
            "religio",
            "arrest",
            "divorc",
        ]) {
            return Care::Ask;
        }
        Care::Keep
    }
}

const DAYS_AND_MONTHS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Spot a lasting fact in something said in passing.
pub fn notice(text: &str) -> Option<Lesson> {
    const LASTING: &[&str] = &[
        "name",
        "birthday",
        "anniversary",
        "sister",
        "brother",
        "mom",
        "mum",
        "mother",
        "dad",
        "father",
        "wife",
        "husband",
        "partner",
        "girlfriend",
        "boyfriend",
        "son",
        "daughter",
        "kid",
        "dog",
        "cat",
        "boss",
        "roommate",
        "favorite",
        "favourite",
        "hometown",
        "deadline",
        "appointment",
        "flight",
        "interview",
        "wedding",
        "exam",
        "address",
        "nickname",
        "grandma",
        "grandpa",
        "teacher",
    ];
    // States pass; facts last.
    const PASSING: &[&str] = &[
        "not", "too", "so", "very", "really", "slow", "broken", "tired", "late", "here", "coming",
        "on", "off", "full", "stuck", "mad", "angry", "home", "back", "gone", "calling", "asking",
        "being", "going", "ok", "okay", "fine", "awesome", "great", "crazy", "annoying", "funny",
        "a",
    ];
    let text = text.trim().trim_end_matches(['.', '!']);
    if text.ends_with('?') || text.contains('\n') {
        return None;
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.len() < 3 || words.len() > 16 {
        return None;
    }
    let note = || Some(Lesson::Note(text.to_string()));
    let known_kind = facts::read(text).is_some_and(|s| {
        let kind = s.fact.kind.as_str();
        // Someone called only by name is for `Learned::notice` to judge.
        let mine = s.fact.whose == "you"
            || facts::RELATIONS
                .iter()
                .any(|r| s.fact.whose.split(' ').any(|w| w == *r));
        mine && (["home", "work", "occupation"].contains(&kind) || kind.starts_with("plan for "))
    });
    if known_kind {
        return note();
    }
    let rest = ["no, ", "no ", "actually, ", "actually ", "i meant "]
        .iter()
        .find_map(|m| lower.strip_prefix(m))
        .unwrap_or(&lower);
    if let Some(rest) = rest.strip_prefix("my ") {
        let (subject, value) = [" is ", " are "]
            .iter()
            .filter_map(|verb| rest.split_once(verb))
            .min_by_key(|(subject, _)| subject.len())?;
        let subject_words: Vec<&str> = subject.split(|c: char| !c.is_alphanumeric()).collect();
        let lasting = subject_words
            .iter()
            .any(|w| LASTING.contains(w) || LASTING.contains(&w.trim_end_matches('s')));
        let first = value.split_whitespace().next()?;
        let named =
            value.starts_with("a ") || value.starts_with("called ") || value.starts_with("named ");
        // "The flight is on Friday" lasts, "the light is on" passes.
        let dated = first == "on"
            && value.split_whitespace().nth(1).is_some_and(|day| {
                let day = day.trim_end_matches(',');
                day.starts_with(|c: char| c.is_ascii_digit())
                    || (day == "the" && value.contains(|c: char| c.is_ascii_digit()))
                    || DAYS_AND_MONTHS
                        .iter()
                        .any(|d| day == *d || (day.len() >= 3 && day == &d[..3]))
            });
        return (lasting
            && subject.split_whitespace().count() <= 4
            && (named || dated || !PASSING.contains(&first)))
        .then(note)?;
    }
    let starts = [
        "i'm from ",
        "i am from ",
        "i was born ",
        "i'm allergic to ",
        "i am allergic to ",
        "i'm a vegetarian",
        "i'm vegetarian",
        "i'm vegan",
        "i prefer ",
        "i'm learning ",
        "i have a sister",
        "i have a brother",
        "i have a dog",
        "i have a cat",
        "i have two ",
        "i have three ",
    ];
    starts.iter().any(|s| lower.starts_with(s)).then(note)?
}

/// A request without what makes no difference to it.
fn key(text: &str) -> String {
    text.to_lowercase()
        .replace(['\u{2019}', '\''], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["please", "the", "my", "paco"].contains(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// As many of their phrases are put on one page, or gone through at once.
const MOST_IN_A_LIST: usize = 300;

impl Lesson {
    /// What the words of such a lesson stand for.
    pub(super) fn is_a_way(&self) -> Option<&str> {
        match self {
            Lesson::Wants { meant, .. } => Some(meant),
            Lesson::NotThat { took_for, .. } => Some(took_for),
            _ => None,
        }
    }

    pub(super) fn said(&self) -> &str {
        match self {
            Lesson::Wants { said, .. } | Lesson::NotThat { said, .. } => said,
            _ => "",
        }
    }
}

impl Way {
    fn lesson(&self) -> Lesson {
        let (said, meant) = (self.said.clone(), self.meant.clone());
        match self.works {
            true => Lesson::Wants { said, meant },
            false => Lesson::NotThat {
                said,
                took_for: meant,
            },
        }
    }

    pub fn in_words(&self) -> String {
        self.lesson().describe()
    }

    /// Or else they said it the way I'd put it.
    pub fn is_their_own(&self) -> bool {
        tidy(&self.said) != tidy(&self.meant)
    }
}

fn keep_way(
    ways: &Ways,
    lesson: &Lesson,
    how: How,
    chat: Option<i64>,
) -> Result<Option<String>, String> {
    let Some(meant) = lesson.is_a_way() else {
        return Ok(None);
    };
    let new = New {
        said: lesson.said(),
        meant,
        words: manner::telling_words(lesson.said()),
        about: order_about::things(meant),
        only_here: order_about::only_here(meant),
        chat,
    };
    ways.learn(&new, how, matches!(lesson, Lesson::Wants { .. }))
}

#[derive(Debug, Clone, Default)]
pub struct Learned {
    kept: Vec<Kept>,
    /// What their words stand for, in tables of its own. `None` when only
    /// what was told in a talk is looked at.
    ways: Option<Ways>,
    /// Lines that another version wrote and this one can't read. They stay.
    others: Vec<serde_json::Value>,
    /// The list couldn't be read at all, so nothing is written over it.
    is_closed: bool,
}

/// Each line for itself, so that one that can't be read costs no other.
fn read_lines(text: &str) -> Option<(Vec<Kept>, Vec<serde_json::Value>)> {
    let all: Vec<serde_json::Value> = serde_json::from_str(text).ok()?;
    let (mut kept, mut others) = (Vec::new(), Vec::new());
    for one in all {
        match serde_json::from_value(one.clone()) {
            Ok(line) => kept.push(line),
            Err(_) => others.push(one),
        }
    }
    Some((kept, others))
}

impl Learned {
    pub fn load(memory: &MemoryCache) -> Self {
        let read = match memory.get_value(KEY) {
            Ok(text) => text.map_or(Some(Default::default()), |text| read_lines(&text)),
            Err(_) => None,
        };
        let is_closed = read.is_none();
        let (kept, others) = read.unwrap_or_default();
        let ways = match Ways::at(memory.path()) {
            Ok(ways) => Some(ways),
            Err(e) => {
                eprintln!("their ways of saying things can't be read: {e}");
                None
            }
        };
        let mut learned = Self {
            kept,
            ways,
            others,
            is_closed,
        };
        learned.move_the_ways(memory);
        // Notes from before facts were read, or by older rules.
        for kept in learned.kept.iter_mut().filter(|k| k.fact.is_none()) {
            let read = kept.lesson.statement();
            kept.fact = read.filter(|s| s.tense == Tense::Now).map(|s| s.fact);
        }
        learned
    }

    /// Until 0.5.18 they were lines among the facts, 300 at most.
    fn move_the_ways(&mut self, memory: &MemoryCache) {
        let Some(ways) = &self.ways else { return };
        let is_one = |k: &Kept| matches!(k.lesson, Lesson::Wants { .. } | Lesson::NotThat { .. });
        if !self.kept.iter().any(is_one) {
            return;
        }
        let moved = self.kept.iter().filter(|k| is_one(k)).all(|kept| {
            let how = match kept.picked_up {
                true => How::Done,
                false => How::Corrected,
            };
            keep_way(ways, &kept.lesson, how, kept.chat).is_ok()
        });
        // Only when all of them arrived. Twice does no harm.
        if moved {
            self.kept.retain(|k| !is_one(k));
            let _ = self.save(memory);
        }
    }

    fn current(&self) -> impl Iterator<Item = &Kept> {
        self.kept.iter().filter(|k| k.ended.is_none())
    }

    fn history(&self) -> impl Iterator<Item = &Kept> {
        self.kept.iter().filter(|k| k.ended.is_some())
    }

    /// Spot a lasting fact, including one about someone the user has named
    /// before, or the end of something known.
    pub fn notice(&self, text: &str) -> Option<Lesson> {
        if let Some(lesson) = notice(text) {
            return Some(lesson);
        }
        let Statement { fact, tense, .. } = facts::read(text)?;
        let known = if fact.kind.is_empty() {
            tense == Tense::Over && self.current().any(|k| ends(&fact, k))
        } else {
            fact.whose != "you"
                && self.current().any(|k| {
                    k.fact.as_ref().is_some_and(|f| {
                        f.whose == fact.whose
                            || (f.kind == "name" && f.value.eq_ignore_ascii_case(&fact.whose))
                    })
                })
        };
        known.then(|| Lesson::Note(text.trim().to_string()))
    }

    /// A second value for something people can have several of. The user knows
    /// which it is: a second dog, or the right name of the first one.
    pub fn unclear(&self, lesson: &Lesson) -> Option<(String, String)> {
        let new = lesson.statement()?;
        if new.correction || new.tense == Tense::Over || !new.fact.may_be_another() {
            return None;
        }
        let known = self
            .current()
            .filter_map(|k| k.fact.as_ref())
            .filter(|f| f.same_question(&new.fact))
            .collect::<Vec<_>>();
        match known.as_slice() {
            [] => None,
            several if several.iter().any(|f| f.same_value(&new.fact)) => None,
            _ => Some((new.fact.value.clone(), new.fact.whose.clone())),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.ways.as_ref().is_none_or(|ways| ways.count() == 0)
    }

    fn lessons(&self) -> impl Iterator<Item = &Lesson> {
        self.current().map(|k| &k.lesson)
    }

    /// Everything, one line each, with the day it was learned.
    pub fn list(&self) -> Vec<String> {
        let now = self
            .current()
            .map(|k| format!("{}  ({})", k.lesson.describe(), k.since));
        let before = self
            .history()
            .map(|k| t!("learned.before", in_the_past = k.in_the_past()));
        let mut all: Vec<String> = now.chain(before).collect();
        // Words that mean what they say are no news to them.
        let ways = self.ways_from(0, MOST_IN_A_LIST);
        all.extend(ways.iter().filter(|w| w.is_their_own()).map(Way::in_words));
        all
    }

    /// Keep a lesson, closing or replacing what it makes untrue. `another`
    /// says that a second value joins the first instead.
    pub fn add(
        &mut self,
        lesson: Lesson,
        another: bool,
        memory: &MemoryCache,
    ) -> Result<KeptAs, String> {
        self.add_at(lesson, another, chrono::Local::now(), memory)
    }

    fn add_at(
        &mut self,
        lesson: Lesson,
        another: bool,
        now: chrono::DateTime<chrono::Local>,
        memory: &MemoryCache,
    ) -> Result<KeptAs, String> {
        if let Some(meant) = lesson.is_a_way() {
            let Some(ways) = &self.ways else {
                return Ok(KeptAs::New);
            };
            let was = ways.exactly(lesson.said()).map(|way| way.meant);
            if was.as_deref() == Some(meant) {
                return Ok(KeptAs::Same);
            }
            let chat = memory.get_or_create_active_conversation().ok();
            let before = keep_way(ways, &lesson, How::Corrected, chat)?;
            return Ok(before.map_or(KeptAs::New, |before| {
                let said = lesson.said().to_string();
                KeptAs::Corrected(
                    Lesson::Wants {
                        said,
                        meant: before,
                    }
                    .describe(),
                )
            }));
        }
        let today = now.format("%b %-d, %Y").to_string();
        let said = lesson.statement();
        let mut kept = Kept {
            lesson,
            since: today.clone(),
            learned_ms: now.timestamp_millis(),
            fact: said.as_ref().map(|s| s.fact.clone()),
            ended: None,
            chat: memory.get_or_create_active_conversation().ok(),
            picked_up: false,
            before: Vec::new(),
        };

        if let Some(Statement {
            fact,
            tense: Tense::Over,
            ..
        }) = &said
        {
            let over = self
                .kept
                .iter()
                .position(|k| k.ended.is_none() && ends(fact, k));
            let result = match over {
                Some(i) => {
                    self.kept[i].ended = Some(today);
                    KeptAs::Over(self.kept[i].in_the_past())
                }
                None if fact.kind.is_empty() => KeptAs::Same,
                None => {
                    // History that was never news: "I used to live in Oslo".
                    kept.ended = Some(String::new());
                    let text = kept.in_the_past();
                    if self.history().any(|k| k.fact == kept.fact) {
                        return Ok(KeptAs::Same);
                    }
                    self.kept.push(kept);
                    KeptAs::Over(text)
                }
            };
            self.save(memory)?;
            return Ok(result);
        }

        let clash = |k: &Kept| {
            k.ended.is_none()
                && match (&k.fact, &kept.fact) {
                    (Some(old), Some(new)) => old.rules_out(new),
                    _ => k.lesson.replaced_by(&kept.lesson),
                }
        };
        let same = self.kept.iter().any(|k| {
            clash(k)
                && match (&k.fact, &kept.fact) {
                    (Some(old), Some(new)) => old.same_value(new),
                    _ => k.lesson == kept.lesson,
                }
        });
        if same {
            // Hearing it again makes it fresh.
            if let Some(k) = self.kept.iter_mut().find(|k| {
                k.ended.is_none()
                    && (k.fact.is_some() && k.fact == kept.fact || k.lesson == kept.lesson)
            }) {
                k.learned_ms = kept.learned_ms;
                k.since = kept.since;
            }
            self.save(memory)?;
            return Ok(KeptAs::Same);
        }
        let old = (!another)
            .then(|| self.kept.iter().position(clash))
            .flatten();
        let result = match old {
            None => KeptAs::New,
            Some(i) => {
                let text = self.kept[i].lesson.describe();
                let mistake = match (&said, &kept.fact) {
                    (Some(said), Some(fact)) => {
                        said.correction || fact.is_fixed() || fact.may_be_another()
                    }
                    _ => true,
                };
                if mistake {
                    let old = self.kept.remove(i);
                    kept.before = old.before;
                    kept.before.push(old.lesson);
                    KeptAs::Corrected(text)
                } else {
                    self.kept[i].ended = Some(today);
                    KeptAs::Changed(self.kept[i].in_the_past())
                }
            }
        };
        self.kept.push(kept);
        self.save(memory)?;
        Ok(result)
    }

    /// Which of the facts that count now go with these words, and which ways of
    /// saying things. What is about just that comes before what only has the
    /// words in it: "my name" is theirs, and not that of their sister.
    fn picked(&self, words: &str) -> (Vec<usize>, Vec<Way>) {
        let wanted = key_words(words);
        // Nothing to go by is never everything.
        if wanted.is_empty() {
            return (Vec::new(), Vec::new());
        }
        // Just that phrase, or just that fact as he says it himself. "Forget 1"
        // is about "1", and not about each line with a 1 in it.
        let exact = tidy(words);
        let as_it_stands = |way: &Way| tidy(&way.said) == exact || tidy(&way.in_words()) == exact;
        let ways = self.ways.iter().flat_map(|ways| {
            let near = ways.all(&wanted[0], 0, usize::MAX >> 1).into_iter();
            let word = ways.exactly(words).into_iter();
            word.chain(near)
        });
        let mut ways: Vec<Way> = ways.filter(as_it_stands).collect();
        ways.dedup_by_key(|way| way.id);
        ways.sort_by_key(|way| way.id);
        ways.dedup_by_key(|way| way.id);
        let mut facts = self.kept.iter();
        let fact =
            facts.position(|kept| kept.ended.is_none() && tidy(&kept.lesson.describe()) == exact);
        if !ways.is_empty() || fact.is_some() {
            return (fact.into_iter().collect(), ways);
        }
        let own = |kept: &Kept| match &kept.lesson {
            Lesson::CallMe(_) => vec!["name".to_string()],
            Lesson::Brief(_) => vec!["answers".to_string(), "length".to_string()],
            Lesson::Note(text) => {
                Lesson::subject(text).map_or_else(Vec::new, |about| key_words(&about))
            }
            _ => Vec::new(),
        };
        let has = |kept: &Kept| {
            let text = [kept.lesson.describe(), own(kept).join(" ")].join(" ");
            fits(&wanted, &key_words(&text))
        };
        let is_just_that = |kept: &Kept| {
            let own = own(kept);
            !own.is_empty() && fits(&wanted, &own) && fits(&own, &wanted)
        };
        let now = |test: &dyn Fn(&Kept) -> bool| -> Vec<usize> {
            let all = self.kept.iter().enumerate();
            let all = all.filter(|(_, kept)| kept.ended.is_none() && test(kept));
            all.map(|(at, _)| at).collect()
        };
        let exact = now(&is_just_that);
        if !exact.is_empty() {
            return (exact, Vec::new());
        }
        let ways = self.ways.iter().flat_map(|ways| {
            let found = ways.all(&wanted[0], 0, usize::MAX >> 1).into_iter();
            found.filter(|way| fits(&wanted, &key_words(&way.in_words())))
        });
        (now(&has), ways.collect())
    }

    /// What `forget` would take: each as one line, and as the words that are
    /// about nothing else.
    pub fn would_go(&self, words: &str) -> Vec<(String, String)> {
        let (facts, ways) = self.picked(words);
        self.in_two_ways(facts, ways)
    }

    /// What has any of these words in it, the most of them first, for when
    /// nothing has them all.
    pub fn comes_near(&self, words: &str, most: usize) -> Vec<(String, String)> {
        let wanted = key_words(words);
        let shares = |text: &str| {
            let has = key_words(text);
            wanted.iter().filter(|word| has.contains(word)).count()
        };
        let facts = self.kept.iter().enumerate();
        let facts = facts.filter(|(_, kept)| kept.ended.is_none());
        let facts = facts.map(|(at, kept)| (shares(&kept.lesson.describe()), at));
        let mut facts: Vec<_> = facts.filter(|(shared, _)| *shared > 0).collect();
        facts.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
        let ways = self
            .ways
            .iter()
            .flat_map(|ways| ways.all("", 0, usize::MAX >> 1));
        let ways = ways.map(|way| (shares(&way.in_words()), way));
        let mut ways: Vec<_> = ways.filter(|(shared, _)| *shared > 0).collect();
        ways.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
        // "The phrase reboot" names one that is only its last word.
        if let Some(named) = self.at_the_end_of(words) {
            ways.retain(|(_, way)| way.id != named.id);
            ways.insert(0, (1, named));
        }
        let facts = facts.into_iter().take(most).map(|(_, at)| at).collect();
        let ways = ways.into_iter().take(most).map(|(_, way)| way).collect();
        let mut all = self.in_two_ways(facts, ways);
        all.truncate(most);
        all
    }

    /// The longest phrase of theirs that these words end with.
    fn at_the_end_of(&self, words: &str) -> Option<Way> {
        let ways = self.ways.as_ref()?;
        let words: Vec<&str> = words.split_whitespace().collect();
        (1..words.len()).find_map(|from| ways.exactly(&words[from..].join(" ")))
    }

    fn in_two_ways(&self, facts: Vec<usize>, ways: Vec<Way>) -> Vec<(String, String)> {
        let facts = facts.into_iter().map(|at| {
            let line = self.kept[at].lesson.describe();
            (line.clone(), line)
        });
        let ways = ways.into_iter().map(|way| (way.in_words(), way.said));
        facts.chain(ways).collect()
    }

    /// Whether one of them is just that, and not only something with the same
    /// words in it.
    pub fn has_just_that(&self, words: &str) -> bool {
        let exact = tidy(words);
        self.ways
            .as_ref()
            .and_then(|ways| ways.exactly(words))
            .is_some()
            || self
                .current()
                .any(|kept| tidy(&kept.lesson.describe()) == exact)
    }

    /// Whether every telling word is in this line too.
    pub fn has_all(words: &str, line: &str) -> bool {
        fits(&key_words(words), &key_words(line))
    }

    /// Whether the words say anything that could be looked for.
    pub fn says_what(words: &str) -> bool {
        !key_words(words).is_empty()
    }

    /// Forget what goes with the words. Returns what was forgotten, with the
    /// versions it had replaced.
    pub fn forget(&mut self, words: &str, memory: &MemoryCache) -> Result<Vec<Lesson>, String> {
        let (facts, ways) = self.picked(words);
        let wanted = key_words(words);
        // Forgetting where someone lives means where they lived before too.
        let closed: Vec<Fact> = facts
            .iter()
            .filter_map(|at| self.kept[*at].fact.clone())
            .collect();
        let mut at = 0;
        let (gone, stay): (Vec<Kept>, Vec<Kept>) = self.kept.drain(..).partition(|kept| {
            at += 1;
            let is_past = kept.ended.is_some() && !wanted.is_empty();
            facts.contains(&(at - 1))
                || is_past
                    && (fits(&wanted, &key_words(&kept.lesson.describe()))
                        || kept
                            .fact
                            .as_ref()
                            .is_some_and(|fact| closed.iter().any(|one| one.same_question(fact))))
        });
        self.kept = stay;
        let mut forgotten = Vec::new();
        if let Some(all) = &self.ways {
            let (ids, lessons): (Vec<i64>, Vec<Lesson>) =
                ways.into_iter().map(|way| (way.id, way.lesson())).unzip();
            for id in &ids {
                let before = all.history(*id).into_iter().map(|event| event.meant);
                forgotten.extend(before.map(|meant| Lesson::Wants {
                    said: String::new(),
                    meant,
                }));
            }
            all.forget(&ids)?;
            // The meanings before it are only wanted where they still stand.
            forgotten.retain(|before| !lessons.iter().any(|l| l.is_a_way() == before.is_a_way()));
            forgotten.splice(0..0, lessons);
        }
        self.save(memory)?;
        let gone = gone.into_iter();
        let gone = gone.flat_map(|k| std::iter::once(k.lesson).chain(k.before));
        Ok(gone.chain(forgotten).collect())
    }

    /// All that they told, and all their ways of saying things. Only for whoever
    /// asked for just that, and said yes to it.
    pub fn forget_everything(&mut self, memory: &MemoryCache) -> Result<Vec<Lesson>, String> {
        let mut gone: Vec<Lesson> = Vec::new();
        for kept in self.kept.drain(..) {
            gone.push(kept.lesson);
            gone.extend(kept.before);
        }
        if let Some(ways) = &self.ways {
            for way in ways.all("", 0, usize::MAX >> 1) {
                let before = ways.history(way.id).into_iter().map(|event| event.meant);
                gone.push(way.lesson());
                gone.extend(before.map(|meant| Lesson::Wants {
                    said: String::new(),
                    meant,
                }));
            }
            ways.forget_all()?;
        }
        self.save(memory)?;
        Ok(gone)
    }

    /// What was learned in these conversations, in words.
    pub fn from_chats(&self, chats: &[i64]) -> Vec<String> {
        self.kept
            .iter()
            .filter(|k| k.chat.is_some_and(|chat| chats.contains(&chat)))
            .map(|k| k.lesson.describe())
            .chain(self.ways.iter().flat_map(|ways| {
                let from = ways.from_chats(chats).into_iter();
                from.map(|way| way.in_words())
            }))
            .collect()
    }

    /// Forget what was learned in a conversation that is being deleted.
    pub fn forget_chat(&mut self, chat: i64, memory: &MemoryCache) -> Result<(), String> {
        if let Some(ways) = &self.ways {
            let from = ways.from_chats(&[chat]);
            ways.forget(&from.iter().map(|way| way.id).collect::<Vec<_>>())?;
        }
        self.kept.retain(|k| k.chat != Some(chat));
        self.save(memory)
    }

    /// Other names for whoever a question mentions: "my sister" is also
    /// "Ingrid". Following these connects chats that never use the same word.
    pub fn also_known_as(&self, question: &str) -> Vec<String> {
        let words = key_words(question);
        let mut names = Vec::new();
        for fact in self.kept.iter().filter_map(|k| k.fact.as_ref()) {
            if fact.kind != "name" {
                continue;
            }
            let (role, name) = (&fact.whose, &fact.value);
            if words.contains(&name.to_lowercase()) {
                names.push(role.clone());
            } else if key_words(role).iter().all(|w| words.contains(w)) {
                names.push(name.clone());
            }
        }
        names
    }

    fn save(&self, memory: &MemoryCache) -> Result<(), String> {
        if self.is_closed {
            return Err(t!("learned.cant_be_read").to_string());
        }
        let mut all = Vec::new();
        for kept in &self.kept {
            all.push(serde_json::to_value(kept).map_err(|e| e.to_string())?);
        }
        // With all of it forgotten, these are as well.
        if !all.is_empty() {
            all.extend(self.others.iter().cloned());
        }
        let text = serde_json::to_string(&all).map_err(|e| e.to_string())?;
        memory.set(KEY, &text).map_err(|e| e.to_string())
    }

    pub fn name(&self) -> Option<&str> {
        self.lessons().find_map(|l| match l {
            Lesson::CallMe(name) => Some(name.as_str()),
            _ => None,
        })
    }

    pub fn brief(&self) -> Option<bool> {
        self.lessons().find_map(|l| match l {
            Lesson::Brief(brief) => Some(*brief),
            _ => None,
        })
    }

    /// The application a word stands for, if the user has said.
    pub fn app_for(&self, said: &str) -> Option<&str> {
        self.lessons().find_map(|l| match l {
            Lesson::Means { word, app } if word.eq_ignore_ascii_case(said) => Some(app.as_str()),
            _ => None,
        })
    }

    /// Phrases of theirs that share a word with this, by what matters in them.
    fn akin(&self, text: &str) -> Vec<Way> {
        const LOOKED_AT: usize = 40;
        let words = manner::telling_words(text);
        let ways = self.ways.as_ref();
        ways.map_or_else(Vec::new, |ways| ways.with_words(&words, LOOKED_AT))
    }

    /// The request that these words stand for, if the user has said.
    pub fn wants(&self, text: &str) -> Option<String> {
        // "Kill the lights" is still that without the "fam" of last time.
        self.wants_word_for_word(text).or_else(|| {
            let akin = self.akin(text).into_iter().filter(|way| way.works);
            akin.map(|way| (way.said, way.meant))
                .find(|(said, _)| manner::same(said, text))
                .map(|(_, meant)| meant)
        })
    }

    /// The same, and only for these very words.
    pub fn wants_word_for_word(&self, text: &str) -> Option<String> {
        Some(self.ways.as_ref()?.exactly(text)?.meant)
    }

    /// "When I say tunes I mean Spotify", and now they say "tunes".
    pub fn told_to_mean(&self, text: &str) -> Option<&str> {
        self.app_for(text.trim().trim_end_matches(['.', '!', '?']))
    }

    /// These very words did it again.
    pub fn was_used(&self, text: &str) {
        if let Some((ways, way)) = self.ways.as_ref().and_then(|w| Some((w, w.exactly(text)?))) {
            let _ = ways.used(way.id);
        }
    }

    /// Keep what a request in their own words turned out to mean.
    pub fn pick_up(
        &mut self,
        said: &str,
        meant: &str,
        how: How,
        memory: &MemoryCache,
    ) -> Result<(), String> {
        // What they told me themselves stays as it is.
        if self.wants_word_for_word(said).is_some() {
            return Ok(());
        }
        let lesson = Lesson::Wants {
            said: said.to_string(),
            meant: meant.to_string(),
        };
        self.keep_the_way(&lesson, how, memory)
    }

    /// Keep that these words, or others said the same way, are no wish for
    /// that. The same guess isn't made again.
    pub fn was_wrong(
        &mut self,
        said: &str,
        took_for: &str,
        how: How,
        memory: &MemoryCache,
    ) -> Result<(), String> {
        if self.is_known_wrong(said, took_for) {
            return Ok(());
        }
        let (said, took_for) = (said.to_string(), took_for.to_string());
        self.keep_the_way(&Lesson::NotThat { said, took_for }, how, memory)
    }

    pub fn is_known_wrong(&self, text: &str, request: &str) -> bool {
        let akin = self.akin(text);
        akin.iter()
            .filter(|way| !way.works)
            .any(|way| manner::same(&way.said, text) && way.meant.eq_ignore_ascii_case(request))
    }

    fn keep_the_way(&self, lesson: &Lesson, how: How, memory: &MemoryCache) -> Result<(), String> {
        let Some(ways) = &self.ways else {
            return Ok(());
        };
        let chat = memory.get_or_create_active_conversation().ok();
        keep_way(ways, lesson, how, chat).map(|_| ())
    }

    /// What I keep quiet about, the newest last.
    pub fn hushed(&self) -> impl Iterator<Item = &Topic> {
        self.lessons().filter_map(|lesson| match lesson {
            Lesson::Hush(topic) => Some(topic),
            _ => None,
        })
    }

    pub fn unhush(&mut self, topic: &Topic, memory: &MemoryCache) -> Result<(), String> {
        self.kept
            .retain(|k| !matches!(&k.lesson, Lesson::Hush(quiet) if quiet == topic));
        self.save(memory)
    }

    /// Their ways of saying things, the ones used last first.
    pub fn ways_from(&self, from: usize, most: usize) -> Vec<Way> {
        let ways = self.ways.as_ref();
        ways.map_or_else(Vec::new, |ways| ways.all("", from, most))
    }

    pub fn how_many_ways(&self) -> usize {
        self.ways.as_ref().map_or(0, Ways::count)
    }

    pub fn ways(&self) -> Vec<String> {
        let all = self.ways_from(0, MOST_IN_A_LIST);
        all.iter().map(Way::in_words).collect()
    }

    /// The same in two parts: what they say, and what it stands for. The
    /// newest last.
    pub fn said_and_meant(&self) -> Vec<(String, String)> {
        let mut all = self.ways_from(0, MOST_IN_A_LIST);
        all.reverse();
        let all = all.into_iter().filter(|way| way.works);
        all.map(|way| (way.said, way.meant)).collect()
    }

    pub fn forget_ways(&mut self) -> Result<usize, String> {
        self.ways.as_ref().map_or(Ok(0), Ways::forget_all)
    }

    /// The phrases that everybody starts with, as they are now, and whether some
    /// of them are gone or changed.
    pub fn from_the_start(&self) -> (Vec<Way>, bool) {
        self.ways.as_ref().map_or((Vec::new(), false), |ways| {
            let (there, all) = ways.from_the_start();
            (ways.all_from_the_start(), there < all)
        })
    }

    pub fn back_to_the_start(&mut self) -> Result<(), String> {
        self.ways.as_ref().map_or(Ok(()), Ways::back_to_the_start)
    }

    /// Forget one of them.
    pub fn forget_way(&mut self, id: i64) -> Result<(), String> {
        self.ways.as_ref().map_or(Ok(()), |ways| ways.forget(&[id]))
    }

    /// Answer a question from what the user has told, word for word. Only for
    /// questions about the user's own life, so general ones go elsewhere.
    pub fn recall(&self, question: &str) -> Option<String> {
        if let Some(answer) = self.about_name(question) {
            return Some(answer);
        }
        let lower = question.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let first = words.first()?.trim_end_matches("'s");
        let asks = [
            "what", "whats", "when", "whens", "where", "wheres", "who", "whos", "which", "how",
            "do", "does", "tell", "remind",
        ]
        .contains(&first);
        let own = words
            .iter()
            .any(|w| ["my", "i", "me", "mine", "our"].contains(w));
        // Or about someone the user has told about by name.
        let known = self.kept.iter().filter_map(|k| k.fact.as_ref()).any(|f| {
            words
                .iter()
                .map(|w| w.trim_end_matches(['?', ',']).trim_end_matches("'s"))
                .any(|w| f.whose == w || (f.kind == "name" && f.value.eq_ignore_ascii_case(w)))
        });
        // "When does the choir meet?" shares enough words with what was told.
        let shares =
            ["when", "where", "who", "which"].contains(&first) && key_words(question).len() >= 2;
        if !asks || !(own || known || shares || first.starts_with("who")) {
            return None;
        }
        if own && (lower.contains("my name") || lower.contains("who am i")) {
            if let Some(name) = self.name() {
                return Some(t!("learned.youre", name = name));
            }
        }
        let wanted = key_words(question);
        if wanted.is_empty() {
            return None;
        }
        let find = |past: bool| {
            self.kept
                .iter()
                .filter(|k| k.ended.is_some() == past && k.answers(&wanted))
                // The note that says the least else is the closest one, and
                // of those the newest.
                .min_by_key(|k| (k.words().len(), std::cmp::Reverse(k.learned_ms)))
        };
        let once = [
            " before",
            "used to",
            "previous",
            "former",
            " old ",
            "did i live",
            "did i work",
            " last job",
        ]
        .iter()
        .any(|sign| lower.contains(sign));
        if once {
            let wanted: Vec<String> = wanted
                .iter()
                .filter(|w| {
                    ![
                        "before",
                        "used",
                        "previous",
                        "previously",
                        "former",
                        "old",
                        "last",
                    ]
                    .contains(&w.as_str())
                })
                .cloned()
                .collect();
            let mut past: Vec<&Kept> = self.history().filter(|k| k.answers(&wanted)).collect();
            past.sort_by_key(|k| std::cmp::Reverse(k.learned_ms));
            if past.is_empty() || wanted.is_empty() {
                return None;
            }
            let said: Vec<String> = past
                .iter()
                .take(3)
                .map(|k| k.in_the_past_with_date())
                .collect();
            return Some(said.join(" "));
        }
        if let Some(kept) = find(false) {
            let mut answer = kept.on_the_day(chrono::Local::now().date_naive());
            if let Some(age) = kept.stale() {
                answer.push_str(&t!("learned.thats_from_still_true", age = age));
            }
            return Some(answer);
        }
        // "Do I still live in Oslo?"
        let past = find(true)?;
        let fact = past.fact.as_ref()?;
        let now = self
            .current()
            .find(|k| k.fact.as_ref().is_some_and(|f| f.same_question(fact)))
            .map(|k| format!(" {}", k.lesson.describe()))
            .unwrap_or_default();
        Some(t!(
            "learned.not_any_more",
            in_the_past_with_date = past.in_the_past_with_date(),
            now = now
        ))
    }

    /// Everything kept about someone or something with a name, or the part of
    /// it that was asked for.
    fn about_name(&self, question: &str) -> Option<String> {
        let name = told::name_asked(question)?.to_lowercase();
        let name = name.trim_start_matches("the ").to_string();
        let whole = |text: &str| {
            let text: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
            let name: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
            text.windows(name.len()).any(|w| w == name)
        };
        let notes: Vec<(&Kept, String)> = self
            .current()
            .filter_map(|k| match &k.lesson {
                Lesson::Note(text) => Some((k, text.to_lowercase())),
                _ => None,
            })
            .filter(|(_, text)| whole(text))
            .collect();
        if notes.is_empty() {
            return None;
        }
        let low = question.to_lowercase();
        let first = low.split_whitespace().next()?.to_string();
        let has = |text: &str, any: &[&str]| any.iter().any(|w| text.contains(w));
        let digits = |text: &str| text.contains(|c: char| c.is_ascii_digit());
        // "Tin Sparrow's album" asks for one thing about them.
        let wanted: Vec<String> = key_words(&low)
            .into_iter()
            .filter(|w| !whole(w) && !name.contains(w.as_str()))
            .collect();
        let mut fitting: Vec<&(&Kept, String)> = notes
            .iter()
            .filter(|(_, text)| match first.trim_end_matches("'s") {
                "where" | "wheres" => has(
                    text,
                    &[" from ", " in ", " at ", " on ", " near ", " behind "],
                ),
                "when" => digits(text) || has(text, &["day", "week"]) || has(text, DAYS_AND_MONTHS),
                _ => true,
            })
            .filter(|(kept, _)| fits(&wanted, &kept.words()))
            .collect();
        if fitting.is_empty() {
            return None;
        }
        // Those about it come before those that only name it.
        fitting
            .sort_by_key(|(_, text)| !text.trim_start_matches("the ").starts_with(name.as_str()));
        let most = if ["where", "when"].contains(&first.as_str()) {
            1
        } else {
            3
        };
        let said: Vec<String> = fitting
            .iter()
            .take(most)
            .map(|(kept, _)| kept.on_the_day(chrono::Local::now().date_naive()))
            .collect();
        Some(said.join(" "))
    }

    /// Whether something said earlier has been overtaken by what is known now.
    /// A search finds what sounds alike; this is what keeps it honest.
    pub fn overtaken(&self, passage: &str) -> Option<String> {
        let words = |text: &str| {
            text.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        let passage = words(passage);
        let says = |value: &str| {
            let value = words(value);
            !value.is_empty() && passage.windows(value.len()).any(|w| w == value)
        };
        let newer = |fact: &Fact| {
            self.current()
                .filter(|k| k.fact.as_ref().is_some_and(|f| f.same_question(fact)))
                .map(|k| k.lesson.describe())
                .next()
        };
        let closed = self.history().filter_map(|k| {
            let fact = k.fact.as_ref().filter(|f| says(&f.value))?;
            Some(newer(fact).unwrap_or_else(|| k.in_the_past()))
        });
        let corrected = self
            .current()
            .filter(|k| {
                k.before
                    .iter()
                    .filter_map(Lesson::statement)
                    .any(|old| says(&old.fact.value))
            })
            .map(|k| k.lesson.describe());
        let mut now: Vec<String> = Vec::new();
        for line in closed.chain(corrected) {
            if !now.contains(&line) {
                now.push(line);
            }
        }
        (!now.is_empty()).then(|| now.join(" "))
    }

    /// Something known that is today or tomorrow, or was yesterday and is worth
    /// asking about.
    pub fn coming_up(&self, today: NaiveDate) -> Option<String> {
        const ASK_AFTER: &[&str] = &["interview", "exam", "presentation", "wedding", "flight"];
        let on = |day: Option<NaiveDate>| {
            self.current().find_map(|k| {
                let fact = k.fact.as_ref()?;
                (k.date(today)? == day?).then(|| match fact.whose.as_str() {
                    "you" => (t!("learned.your", kind = fact.kind), fact),
                    whose => (t!("learned.your_s", whose = whose, kind = fact.kind), fact),
                })
            })
        };
        if let Some((what, _)) = on(Some(today)) {
            return Some(t!("learned.is_today", what = what));
        }
        if let Some((what, _)) = on(today.succ_opt()) {
            return Some(t!("learned.is_tomorrow", what = what));
        }
        let (what, fact) = on(today.pred_opt())?;
        ASK_AFTER
            .iter()
            .any(|kind| fact.kind.ends_with(kind))
            .then(|| t!("learned.was_yesterday_how_did_it_go", what = what))
    }

    /// Whether something they told me is about what this question is about.
    pub fn knows_about(&self, question: &str) -> bool {
        let wanted = key_words(question);
        self.kept.iter().any(|kept| {
            matches!(kept.lesson, Lesson::Note(_))
                && kept.words().iter().any(|w| wanted.contains(w))
        })
    }

    /// Whether something they told me is said in this.
    pub fn is_said_in(&self, text: &str) -> bool {
        let said = key_words(text);
        let has = |words: &[String]| {
            let there = words.iter().filter(|word| said.contains(word)).count();
            there > 0 && there * 2 >= words.len()
        };
        self.kept
            .iter()
            .any(|kept| match (&kept.lesson, &kept.fact) {
                (Lesson::Note(_), Some(fact)) => has(&key_words(&fact.value)),
                (Lesson::Note(note), None) => has(&key_words(note)),
                (Lesson::CallMe(name), _) => has(&key_words(name)),
                _ => false,
            })
    }

    /// The few lines worth telling a model for this question.
    pub fn for_prompt(&self, question: &str) -> String {
        const ENOUGH: usize = 5;
        self.told(question, ENOUGH)
    }

    /// The same, as many as `most`: those that share words with the question
    /// first, and then the newest.
    pub fn told(&self, question: &str, most: usize) -> String {
        let wanted = key_words(question);
        let mut notes: Vec<(usize, &Kept)> = self
            .kept
            .iter()
            .filter(|k| matches!(k.lesson, Lesson::Note(_)))
            .map(|kept| {
                let words = kept.words();
                let shared = wanted.iter().filter(|w| words.contains(w)).count();
                (shared, kept)
            })
            // The past only matters when it is what the question is about.
            .filter(|(shared, kept)| kept.ended.is_none() || *shared > 0)
            .collect();
        // Newest first among equals.
        notes.reverse();
        notes.sort_by_key(|(shared, _)| std::cmp::Reverse(*shared));
        let mut lines: Vec<String> = Vec::new();
        if let Some(name) = self.name() {
            lines.push(format!("- The user goes by {name}."));
        }
        lines.extend(
            notes
                .iter()
                .take(most)
                .map(|(_, kept)| match (&kept.lesson, &kept.ended) {
                    (_, Some(_)) => format!("- No longer true: {}", kept.in_the_past_with_date()),
                    (Lesson::Note(note), None) => {
                        format!("- The user said: {note} ({})", kept.since)
                    }
                    (other, None) => format!("- {}", other.describe()),
                }),
        );
        lines.join("\n")
    }
}

/// Whether a statement that something is over is about this. "I left Acme"
/// doesn't say what Acme was, so the value alone decides.
fn ends(over: &Fact, kept: &Kept) -> bool {
    kept.fact.as_ref().is_some_and(|f| {
        f.same_value(over) && f.whose == over.whose && (over.kind.is_empty() || f.kind == over.kind)
    })
}

impl Kept {
    fn words(&self) -> Vec<String> {
        let also = self
            .fact
            .as_ref()
            .map_or(String::new(), |f| format!("{} {}", f.kind, f.also_called()));
        let text = match &self.lesson {
            Lesson::Note(text) => text.as_str(),
            _ => "",
        };
        key_words(&format!("{text} {also}"))
    }

    fn answers(&self, wanted: &[String]) -> bool {
        // "Where do I work?" is not about where Ana works.
        let about_them = self.fact.as_ref().is_none_or(|f| {
            f.whose == "you"
                || key_words(&format!("{} {}", f.whose, f.value))
                    .iter()
                    .any(|w| wanted.contains(w))
        });
        matches!(self.lesson, Lesson::Note(_)) && about_them && fits(wanted, &self.words())
    }

    fn in_the_past(&self) -> String {
        let text = self.fact.as_ref().and_then(|f| f.in_words(Tense::Over));
        text.map_or_else(|| self.lesson.describe(), |t| sentence(&t))
    }

    fn in_the_past_with_date(&self) -> String {
        match &self.ended {
            Some(day) if !day.is_empty() => {
                t!(
                    "learned.until",
                    trim_end_matches = self.in_the_past().trim_end_matches('.'),
                    day = day
                )
            }
            _ => self.in_the_past(),
        }
    }

    /// The day this is about. "Friday" and "tomorrow" count from the day it was
    /// said; a birthday comes round every year.
    fn date(&self, today: NaiveDate) -> Option<NaiveDate> {
        const MONTHS: [&str; 12] = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let fact = self.fact.as_ref()?;
        let value = fact.value.to_lowercase();
        let mut words = value
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !["on", "the", "next", "this", "of"].contains(w));
        let first = words.next()?;
        let said = chrono::DateTime::from_timestamp_millis(self.learned_ms)?
            .with_timezone(&chrono::Local)
            .date_naive();
        let is = |names: &[&str]| {
            names.iter().position(|n| {
                first.starts_with(n) && first.len() >= 3 && first.chars().all(char::is_alphabetic)
            })
        };
        if first == "today" {
            return Some(said);
        }
        if first == "tomorrow" {
            return said.succ_opt();
        }
        if first.len() > 3 && first.ends_with("day") || first.len() == 3 {
            if let Some(day) = is(&DAYS) {
                let ahead =
                    (day as i64 - i64::from(said.weekday().num_days_from_monday())).rem_euclid(7);
                return said.checked_add_signed(chrono::Duration::days(if ahead == 0 {
                    7
                } else {
                    ahead
                }));
            }
        }
        let month = is(&MONTHS)? as u32 + 1;
        let digits: String = words
            .next()?
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        let day: u32 = digits.parse().ok()?;
        let year = words
            .next()
            .and_then(|y| y.parse::<i32>().ok())
            .filter(|y| *y > 1900);
        let every_year = ["birthday", "anniversary"]
            .iter()
            .any(|k| fact.kind.ends_with(k));
        if every_year {
            // Around new year the nearest one may be in the next or last year.
            return [today.year(), today.year() + 1, today.year() - 1]
                .into_iter()
                .filter_map(|y| NaiveDate::from_ymd_opt(y, month, day))
                .min_by_key(|d| (*d - today).num_days().abs());
        }
        let date = NaiveDate::from_ymd_opt(year.unwrap_or(said.year()), month, day)?;
        if year.is_none() && date < said {
            return NaiveDate::from_ymd_opt(said.year() + 1, month, day);
        }
        Some(date)
    }

    /// The fact as it stands on a day. "My interview is tomorrow" stops being
    /// true at midnight.
    fn on_the_day(&self, today: NaiveDate) -> String {
        let relative = self.fact.as_ref().is_some_and(|f| {
            let value = f.value.to_lowercase();
            ["today", "tomorrow"].iter().any(|w| value.starts_with(w))
                || value
                    .trim_start_matches("on ")
                    .trim_start_matches("next ")
                    .split(' ')
                    .next()
                    .is_some_and(|w| w.ends_with("day"))
        });
        let text = self.lesson.describe();
        let (true, Some(date)) = (relative, self.date(today)) else {
            return text;
        };
        let day = date.format("%A, %B %-d");
        let subject = text.split(" is ").next().unwrap_or(&text);
        match (date - today).num_days() {
            0 => t!("learned.is_today_2", subject = subject),
            1 => t!("learned.is_tomorrow_2", subject = subject, day = day),
            2.. => t!("learned.is_on", subject = subject, day = day),
            _ => t!("learned.was_on", subject = subject, day = day),
        }
    }

    /// The month it was learned, once that is long enough ago to ask again.
    fn stale(&self) -> Option<String> {
        const A_YEAR: i64 = 365 * 24 * 60 * 60 * 1000;
        let old =
            self.learned_ms > 0 && chrono::Utc::now().timestamp_millis() - self.learned_ms > A_YEAR;
        let changes = self.fact.as_ref().is_some_and(Fact::goes_stale);
        (old && changes).then(|| {
            chrono::DateTime::from_timestamp_millis(self.learned_ms)
                .map(|t| t.format("%B %Y").to_string())
                .unwrap_or_default()
        })
    }
}

/// Every wanted word has to be there; a longer list may say more.
fn fits(wanted: &[String], words: &[String]) -> bool {
    wanted.iter().all(|w| words.contains(w))
}

/// The words that carry meaning, in a form that ignores endings.
fn key_words(text: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "the",
        "a",
        "an",
        "my",
        "your",
        "our",
        "i",
        "you",
        "me",
        "we",
        "it",
        "is",
        "are",
        "was",
        "were",
        "be",
        "do",
        "does",
        "did",
        "of",
        "in",
        "on",
        "at",
        "to",
        "for",
        "and",
        "or",
        "what",
        "whats",
        "when",
        "whens",
        "where",
        "wheres",
        "who",
        "whos",
        "which",
        "how",
        "that",
        "this",
        "s",
        "m",
        "re",
        "tell",
        "remind",
        "about",
        "again",
        "know",
        "remember",
        "with",
        "from",
        "there",
        "again",
        "please",
        "go",
        "said",
        "am",
        "will",
        "have",
        "has",
        "had",
        "can",
        "by",
        "so",
        "as",
        "day",
        "date",
        "time",
        "say",
        "tells",
        "told",
        "put",
        "keep",
        "kept",
        "find",
        "get",
        "got",
        "ever",
        "think",
        "need",
        "still",
        "now",
        "currently",
    ];
    // Different words for the same question.
    const SAME: &[(&str, &str)] = &[
        ("called", "name"),
        ("named", "name"),
        ("names", "name"),
        ("born", "birthday"),
        ("bday", "birthday"),
        ("mum", "mom"),
        ("mother", "mom"),
        ("father", "dad"),
        ("favourite", "favorite"),
        ("job", "work"),
        ("spouse", "partner"),
        ("living", "live"),
    ];
    let mut words = Vec::new();
    for word in text.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() || SMALL.contains(&word) {
            continue;
        }
        let word = SAME
            .iter()
            .find(|(a, _)| *a == word)
            .map_or(word, |(_, b)| b);
        let stem = match word.strip_suffix('s') {
            Some(stem) if stem.len() >= 3 && !stem.ends_with('s') => stem,
            _ => word,
        };
        if !words.iter().any(|w| w == stem) {
            words.push(stem.to_string());
        }
    }
    words
}

/// "no, my flight is on Sunday" without the "no".
fn without_marker(text: &str) -> &str {
    let lower = text.to_ascii_lowercase();
    ["no, ", "no ", "actually, ", "actually ", "i meant "]
        .iter()
        .find(|m| lower.starts_with(**m))
        .map_or(text, |m| &text[m.len()..])
}

/// "my sister is Ana" said back: "your sister is Ana".
fn to_second_person(text: &str) -> String {
    text.split(' ')
        .map(|word| match word.to_lowercase().as_str() {
            "my" => "your",
            "mine" => "yours",
            "i" => "you",
            "i'm" => "you're",
            "i've" => "you've",
            "i'll" => "you'll",
            "me" => "you",
            "am" => "are",
            "our" => "your",
            "we" => "you",
            _ => word,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sentence(text: &str) -> String {
    let mut letters = text.trim().chars();
    let first: String = letters
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default();
    let text = first + letters.as_str();
    if text.ends_with(['.', '!', '?']) {
        text
    } else {
        text + "."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn memory() -> (tempfile::TempDir, MemoryCache) {
        let dir = tempfile::tempdir().unwrap();
        let memory = MemoryCache::at(dir.path().join("m.db")).unwrap();
        (dir, memory)
    }

    fn note(text: &str) -> Lesson {
        Lesson::Note(text.to_string())
    }

    /// One line of another version, or a list that is broken, costs nothing of
    /// what was there.
    #[test]
    fn what_cant_be_read_isnt_written_over() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned.add(note("my cat is Milo"), false, &memory).unwrap();
        let text = memory.get_value(KEY).unwrap().unwrap();
        let other = r#"{"lesson":{"FromLater":1},"since":"today"}"#;
        let both = [&text[..text.len() - 1], ",", other, "]"].concat();
        memory.set(KEY, &both).unwrap();
        let mut learned = Learned::load(&memory);
        learned.add(note("my dog is Bo"), false, &memory).unwrap();
        let now = memory.get_value(KEY).unwrap().unwrap();
        for word in ["Milo", "Bo", "FromLater"] {
            assert!(now.contains(word), "{now}");
        }
        memory.set(KEY, "[{\"lesson\": half").unwrap();
        let mut learned = Learned::load(&memory);
        assert!(learned.add(note("my fish is Al"), false, &memory).is_err());
        assert!(memory.get_value(KEY).unwrap().unwrap().contains("half"));
    }

    #[test]
    fn remembers_across_restarts_and_different_wording() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my sister's name is Ana"), false, &memory)
            .unwrap();
        learned
            .add(note("my sister's birthday is May 4"), false, &memory)
            .unwrap();
        learned
            .add(Lesson::CallMe("Sam".into()), false, &memory)
            .unwrap();

        let again = Learned::load(&memory);
        let recall = |q: &str| again.recall(q);
        assert_eq!(
            recall("when is my sister's birthday?").unwrap(),
            "Your sister's birthday is May 4."
        );
        assert_eq!(
            recall("what is my sister called").unwrap(),
            "Your sister's name is Ana."
        );
        assert_eq!(recall("who is Ana?").unwrap(), "Your sister's name is Ana.");
        assert_eq!(recall("what's my name").unwrap(), "You're Sam.");
        assert_eq!(recall("when is my brother's birthday"), None);
        assert_eq!(recall("what is a birthday"), None);
    }

    #[test]
    fn a_correction_takes_the_old_facts_place() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my flight is on Friday"), false, &memory)
            .unwrap();
        let old = learned
            .add(note("my flight is on Sunday"), false, &memory)
            .unwrap();
        assert_eq!(old, KeptAs::Changed("Your flight was on Friday.".into()));
        assert_eq!(
            learned.recall("when is my flight").unwrap(),
            learned
                .current()
                .next()
                .unwrap()
                .on_the_day(chrono::Local::now().date_naive())
        );
        learned.add(note("I live in Oslo"), false, &memory).unwrap();
        learned
            .add(note("I live in Bergen"), false, &memory)
            .unwrap();
        assert_eq!(
            learned.recall("where do I live").unwrap(),
            "You live in Bergen."
        );
    }

    #[test]
    fn forgetting_is_real() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my dog is called Rex"), false, &memory)
            .unwrap();
        learned
            .add(Lesson::CallMe("Sam".into()), false, &memory)
            .unwrap();
        assert_eq!(learned.forget("my dog", &memory).unwrap().len(), 1);
        assert_eq!(Learned::load(&memory).recall("what is my dog called"), None);
        // Words that say nothing are no word for everything.
        for nothing in ["", "that", "it", "this one", "the"] {
            assert!(
                learned.forget(nothing, &memory).unwrap().is_empty(),
                "{nothing}"
            );
        }
        assert!(!Learned::load(&memory).is_empty());
        learned.forget_everything(&memory).unwrap();
        assert!(Learned::load(&memory).is_empty());
    }

    #[test]
    fn only_what_was_named_is_forgotten() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        for fact in [
            "my sister's name is Ines",
            "my cat is called Miso",
            "my cat is scared of the vacuum",
            "my boat's name is Tern",
        ] {
            learned.add(note(fact), false, &memory).unwrap();
        }
        let me = Lesson::CallMe("Oda".into());
        learned.add(me.clone(), false, &memory).unwrap();
        assert_eq!(learned.forget("my name", &memory).unwrap(), [me]);
        let left = Learned::load(&memory);
        let sister = left.recall("what is my sister called");
        assert_eq!(sister.unwrap(), "Your sister's name is Ines.");
        assert!(left.recall("whats my name").is_none());
        // Both are about the cat, and both are named before they go.
        assert_eq!(learned.would_go("the cat").len(), 2);
        assert_eq!(learned.would_go("the vacuum").len(), 1);
        assert_eq!(learned.forget("the vacuum", &memory).unwrap().len(), 1);
        assert_eq!(learned.would_go("cat").len(), 1);
    }

    #[test]
    fn a_second_fact_about_the_same_thing_joins_the_first() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        let mut add = |fact: &str| learned.add(note(fact), false, &memory).unwrap();
        add("my horse is called Juno");
        assert_eq!(add("my horse is scared of umbrellas"), KeptAs::New);
        assert_eq!(add("my horse is brown"), KeptAs::New);
        assert_eq!(add("the shed is green"), KeptAs::New);
        assert_eq!(add("the shed is always locked"), KeptAs::New);
        // These can't both be so.
        add("the spare key is under the mat");
        let moved = add("the spare key is in the shed");
        assert!(!matches!(moved, KeptAs::New), "{moved:?}");
        add("my shoe size is 42");
        assert_ne!(add("my shoe size is 43"), KeptAs::New);
        add("my favorite color is green");
        assert_ne!(add("my favorite color is blue"), KeptAs::New);
        assert_eq!(learned.current().count(), 8);
    }

    #[test]
    fn notices_facts_but_not_passing_moods() {
        for text in [
            "my sister's name is Ana",
            "My birthday is June 9",
            "my dog is called Rex.",
            "I live in Oslo",
            "my favorite color is green",
            "my flight is on Friday",
            "my exam is on the 4th",
        ] {
            assert!(notice(text).is_some(), "{text}");
        }
        for text in [
            "my sister is mad at me",
            "my computer is slow",
            "my brother is on the phone",
            "my dog is so funny",
            "is my birthday in June?",
            "I love this song",
            "my head hurts",
            "what is my name",
        ] {
            assert_eq!(notice(text), None, "{text}");
        }
    }

    #[test]
    fn sensitive_facts_are_asked_about_and_secrets_refused() {
        assert_eq!(note("I'm allergic to peanuts").care(), Care::Ask);
        assert_eq!(note("my email password is hunter2").care(), Care::Never);
        assert_eq!(note("my card is 4111 1111 1111 1111").care(), Care::Never);
        assert_eq!(note("my phone is 303 555 0100").care(), Care::Keep);
    }

    #[test]
    fn a_prompt_gets_only_the_few_facts_that_fit() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        for i in 0..20 {
            learned
                .add(note(&format!("fact number {i} here")), false, &memory)
                .unwrap();
        }
        learned
            .add(note("my dog is called Rex"), false, &memory)
            .unwrap();
        for i in 20..40 {
            learned
                .add(note(&format!("fact number {i} here")), false, &memory)
                .unwrap();
        }
        let prompt = learned.for_prompt("what should I feed my dog");
        assert_eq!(prompt.lines().count(), 5);
        assert!(prompt.lines().next().unwrap().contains("Rex"));
    }

    #[test]
    fn what_is_true_now_wins_over_what_sounds_alike() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        let mut say = |text: &str| {
            let lesson = learned.notice(text)?;
            Some(learned.add(lesson, false, &memory).unwrap())
        };
        say("I work at Acme").unwrap();
        assert_eq!(
            say("I got a new job at Initech"),
            Some(KeptAs::Changed("You used to work at Acme.".into()))
        );
        say("we decided on Rome for the trip").unwrap();
        say("let's go with Lisbon for the trip instead").unwrap();
        say("I live in Oslo").unwrap();
        // None of these may become facts.
        assert_eq!(say("if I worked at NASA I'd never shut up about it"), None);
        assert_eq!(say("I live in Narnia lol"), None);
        assert_eq!(say("Ana works at the bank"), None);
        assert_eq!(say("I left early"), None);
        // Someone else's, once they are known.
        say("my sister's name is Ana").unwrap();
        say("Ana works at Globex").unwrap();
        assert_eq!(
            say("I left Oslo"),
            Some(KeptAs::Over("You used to live in Oslo.".into()))
        );

        let again = Learned::load(&memory);
        let recall = |q: &str| again.recall(q);
        assert_eq!(recall("where do I work?").unwrap(), "You work at Initech.");
        assert_eq!(
            recall("who is my employer").unwrap(),
            "You work at Initech."
        );
        assert!(recall("where did I work before?")
            .unwrap()
            .starts_with("You used to work at Acme, until"));
        assert!(recall("do I still work at Acme?")
            .unwrap()
            .starts_with("Not any more."));
        assert_eq!(
            recall("what's my plan for the trip").unwrap(),
            "The plan for the trip is Lisbon."
        );
        assert_eq!(
            recall("where do I live"),
            Some(recall("do I still live in Oslo").unwrap())
        );

        let note = again
            .overtaken("You: my commute to Acme is an hour")
            .unwrap();
        assert_eq!(note, "You work at Initech.");
        assert_eq!(again.overtaken("You: Initech has good coffee"), None);
        assert!(again
            .for_prompt("where did I work")
            .contains("No longer true: You used to work at Acme"));
    }

    #[test]
    fn a_second_dog_is_asked_about() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        learned
            .add(note("my dog is called Rex"), false, &memory)
            .unwrap();
        let second = note("my dog is called Fido");
        assert_eq!(
            learned.unclear(&second),
            Some(("Fido".into(), "dog".into()))
        );
        assert_eq!(learned.unclear(&note("no, my dog is called Fido")), None);
        assert_eq!(learned.unclear(&note("my dog is called Rex")), None);
        learned.add(second, true, &memory).unwrap();
        assert_eq!(learned.list().len(), 2);
    }

    #[test]
    fn an_old_answer_admits_its_age() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        let long_ago = chrono::Local::now() - chrono::Duration::days(500);
        learned
            .add_at(note("I live in Oslo"), false, long_ago, &memory)
            .unwrap();
        learned
            .add_at(note("my birthday is June 9"), false, long_ago, &memory)
            .unwrap();
        assert!(learned
            .recall("where do I live")
            .unwrap()
            .ends_with("Still true?"));
        assert_eq!(
            learned.recall("when is my birthday").unwrap(),
            "Your birthday is June 9."
        );
    }

    #[test]
    fn dates_are_noticed_when_they_come() {
        let (_dir, memory) = memory();
        let mut learned = Learned::load(&memory);
        // A Wednesday.
        let said = chrono::Local
            .with_ymd_and_hms(2027, 4, 28, 12, 0, 0)
            .unwrap();
        for text in [
            "my sister's birthday is May 4",
            "my interview is on Friday",
            "my exam is tomorrow",
        ] {
            learned.add_at(note(text), false, said, &memory).unwrap();
        }
        let day = |m, d| NaiveDate::from_ymd_opt(2027, m, d).unwrap();
        for (when, expected) in [
            (day(4, 29), Some("Your exam is today.")),
            (day(4, 30), Some("Your interview is today.")),
            (
                day(5, 1),
                Some("Your interview was yesterday. How did it go?"),
            ),
            (day(5, 2), None),
            (day(5, 3), Some("Your sister's birthday is tomorrow.")),
            (day(5, 4), Some("Your sister's birthday is today.")),
        ] {
            assert_eq!(learned.coming_up(when).as_deref(), expected, "{when}");
        }
        let next_year = NaiveDate::from_ymd_opt(2028, 5, 4).unwrap();
        assert!(learned.coming_up(next_year).unwrap().contains("birthday"));
        let exam = learned
            .current()
            .find(|k| k.lesson.describe().contains("exam"))
            .unwrap();
        assert_eq!(
            exam.on_the_day(day(5, 20)),
            "Your exam was on Thursday, April 29."
        );
    }
}
