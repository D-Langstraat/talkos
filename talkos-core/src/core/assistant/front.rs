//! Who reads a sentence first: a quick rule or the model.
//!
//! A rule is instant and never tires, and it only sees the words it knows. So
//! it answers when it is a sure thing: when every word that says something went
//! into what it understood. Everything else is read by the model, whole, before
//! anyone says that it can't be done or found. Whatever comes of it, what is
//! about to happen passes the same checks as ever, and those are last.

use super::abilities;
use super::again;
use super::ambiguity::{Decision, Gap, Reason};
use super::asking::{only_states, NOT_THAT};
use super::brain::{Carries, Question, Task};
use super::desktop_words;
use super::did_that;
use super::dress;
use super::engine::{
    asks_about_this_computer, confirmation, is_about_the_computer, is_told_to, might_be_an_order,
    pick, Assistant, OnProgress, Pending, Session,
};
use super::go_ahead;
use super::intent::Intent;
use super::lookups;
use super::meant::{self, Correction};
use super::nearest;
use super::private_chat;
use super::reading;
use super::reply::{Choice, Progress, Reply};
use super::schedule;
use super::slips;
use super::so_now;
use super::understand::exactly;
use super::which_setting::Meant;
use super::work::Job;
use crate::core::ai_router::LlmChatMessage;
use crate::core::calc::explained;
use crate::core::desktop::apps::Found;
use crate::core::desktop::{panels, preferences};
use crate::core::text::is_typo_of;
use crate::core::ways::How;
use crate::t;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// The rules first, whatever they leave lying.
    Rules,
    /// The model first, for everything that is said in words, until they said
    /// it once: from then on these very words are known. Nobody's idea of how
    /// people talk is built in.
    #[default]
    Model,
    /// A rule when it takes in every word, and else the model.
    Sure,
}

/// How long the rules read alone when no model answered.
const NOBODY_READS: Duration = Duration::from_secs(60);

/// Words that make an order smaller than it looks.
const LIMITS: &[&str] = &[
    "only", "just", "except", "but", "half", "part", "side", "without", "nothing", "besides",
    "first", "letter", "border", "edge", "frame", "until", "unless", "before", "while",
];

/// What kind of thing it is, whatever it's about. "Is it on", "should it be
/// on" and "turn it on" are three of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wants {
    /// An answer in words: advice, what something means, a chat.
    Talk,
    /// Help with something bigger, talked through before anything is done.
    Plan,
    /// How this computer is now.
    Look,
    Act,
    /// To act on less than the order would.
    Part,
    /// Something that no order here does.
    Cannot,
}

/// What the model made of a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Understood {
    pub wants: Wants,
    /// For what can't be done, what comes nearest.
    pub request: String,
}

/// "do: open the calendar".
fn read_line(line: &str) -> Option<Understood> {
    let line = line.trim().trim_start_matches("-> ");
    let (kind, request) = line.split_once(':').unwrap_or((line, ""));
    let wants = match kind.trim().to_lowercase().as_str() {
        "talk" => Wants::Talk,
        "plan" => Wants::Plan,
        "look" => Wants::Look,
        "do" => Wants::Act,
        "part" => Wants::Part,
        "cannot" => Wants::Cannot,
        _ => return None,
    };
    let request = request.trim().trim_end_matches('.').to_string();
    Some(Understood { wants, request })
}

/// A question, by how it is built. "Can you" asks for something to be done.
pub(super) fn only_asks(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let mut words = low.split(|c: char| !c.is_alphanumeric() && c != '\'');
    let first = words.next().unwrap_or_default();
    // "When the battery is low, slow down" says when to do it.
    const ASKED: &[&str] = &[
        "is", "are", "was", "were", "does", "do", "did", "has", "have", "had", "will", "would",
        "can", "could", "should", "to", "am", "s", "exactly", "else", "on", "in", "about",
    ];
    if ["when", "where"].contains(&first) && !low.contains('?') {
        return words.next().is_none_or(|next| ASKED.contains(&next));
    }
    [
        "is", "are", "was", "were", "does", "do", "did", "has", "have", "should", "why", "which",
        "how", "what", "what's", "who", "when", "where", "am",
    ]
    .contains(&first)
        && !low.starts_with("are you able to ")
}

/// "What time is it and turn on the light" asks first and then says what to do.
pub(super) fn only_asks_all_along(text: &str) -> bool {
    let low = text.to_lowercase();
    let then = low
        .split(',')
        .flat_map(|part| part.split(" and "))
        .skip(1)
        .map(|part| part.trim().trim_start_matches("then "));
    only_asks(text) && !then.into_iter().any(is_told_to)
}

/// "Is it possible to hide the clock" asks about it. "Can you hide the clock"
/// is how people say it politely.
fn whether_he_can(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    [
        "are you able to ",
        "would you be able to ",
        "is it possible to ",
        "is there a way to ",
        "is there any way to ",
        "do you know how to ",
    ]
    .iter()
    .any(|start| low.starts_with(start))
}

/// A small model at a loss copies what it was shown. It gives itself away by a
/// number or a file that nobody spoke of.
fn is_only_an_example(request: &str, said: &[&str]) -> bool {
    let said = said.join(" ").to_lowercase();
    let made_up = request.split_whitespace().any(|word| {
        let names =
            word.chars().any(|c| c.is_ascii_digit()) || word.trim_matches('.').contains('.');
        names && !said.contains(&word.to_lowercase())
    });
    made_up && how_to_read().contains(request)
}

/// "Always have 4 workspaces" is more than a switch for all workspaces does. It
/// may still be the one they mean, and that is a question.
fn leaves_a_number_out(way: &str, said: &str) -> bool {
    let is_one = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        !word.is_empty() && word.chars().all(|c| c.is_ascii_digit())
    };
    said.split_whitespace().any(is_one) && !way.contains(|c: char| c.is_ascii_digit())
}

/// "At 5 pm" from one of the examples, for somebody who spoke of no time and
/// of no number at all.
fn has_a_number_nobody_said(request: &str, said: &[&str]) -> bool {
    const AMOUNTS: &[&str] = &[
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "fifteen",
        "twenty",
        "thirty",
        "forty",
        "fifty",
        "sixty",
        "hundred",
        "thousand",
        "half",
        "quarter",
        "third",
        "couple",
        "few",
        "dozen",
        "once",
        "twice",
        "double",
        "full",
        "max",
        "maximum",
        "noon",
        "midnight",
        "morning",
        "afternoon",
        "evening",
        "night",
        "tonight",
        "lunch",
        "hour",
        "hourly",
        "minute",
        "daily",
        "weekly",
    ];
    let said = said.join(" ").to_lowercase();
    let speaks_of_one = said.contains(|c: char| c.is_ascii_digit())
        || said
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| AMOUNTS.contains(&word));
    if speaks_of_one {
        return false;
    }
    let shown = how_to_read();
    let words: Vec<&str> = request.split_whitespace().collect();
    words.windows(2).any(|pair| {
        pair[1].starts_with(|c: char| c.is_ascii_digit())
            && shown.contains(&format!(" {} {}", pair[0], pair[1]))
    })
}

/// Whether an order has every word in it that says something.
fn says_all_of(request: &str, text: &str) -> bool {
    const SMALL: &[&str] = &[
        "can", "could", "would", "will", "you", "please", "hey", "paco", "i", "want", "need", "me",
        "for", "a", "an", "the", "some", "to", "of", "my", "get", "find", "show", "give", "look",
        "up",
    ];
    let words = |said: &str| -> Vec<String> {
        said.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !SMALL.contains(w))
            .map(str::to_string)
            .collect()
    };
    let there = words(request);
    let said = words(text);
    !said.is_empty() && said.iter().all(|word| there.contains(word))
}

/// Their sentence, with each slip of the finger as the request has the word.
fn spelled_like(text: &str, request: &str) -> String {
    let there: Vec<String> = request.split_whitespace().map(str::to_lowercase).collect();
    let words = text.split_whitespace().map(|word| {
        let word = word.to_lowercase();
        let right = there.iter().find(|right| is_typo_of(&word, right));
        right.cloned().unwrap_or(word)
    });
    words.collect::<Vec<_>>().join(" ")
}

pub(super) fn is_small(word: &str) -> bool {
    SMALL.contains(&word)
}

/// Words that say nothing about what is wanted. All others do, also those that
/// no rule here ever heard of.
const SMALL: &[&str] = &[
    "a", "an", "the", "my", "your", "me", "i", "you", "it", "its", "to", "of", "in", "on", "at",
    "for", "with", "and", "is", "are", "be", "please", "hey", "hi", "ok", "okay", "paco", "can",
    "could", "would", "will", "do", "does", "want", "i'd", "id", "like", "let", "let's", "lets",
    "thanks", "thank", "now", "what", "what's", "whats", "show", "tell", "give", "get", "go",
    "there", "here", "this", "that",
];

/// Whether what a rule makes of a sentence takes in every word that means
/// something. In the place of each, a word that nobody knows has to make a
/// difference: a rule that reads the same with it never looked at that word,
/// and has no right to answer for the whole.
fn takes_in_every_word<T: PartialEq>(text: &str, reads: &dyn Fn(&str) -> Option<T>) -> bool {
    let Some(reading) = reads(text) else {
        return false;
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > MANY {
        return false;
    }
    words.iter().enumerate().all(|(at, word)| {
        let bare = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
            .replace('\u{2019}', "'");
        if bare.is_empty() || SMALL.contains(&bare.as_str()) {
            return true;
        }
        let mut other = words.clone();
        other[at] = "qzxwv";
        reads(&other.join(" ")).as_ref() != Some(&reading)
    })
}

/// "12 times 30" isn't wording.
fn is_a_plain_sum(text: &str) -> bool {
    matches!(exactly(text), Some(Intent::Calculate(_))) && takes_in_every_word(text, &reading::of)
}

/// Whoever says this much has more to say than one order.
const MANY: usize = 25;

/// "Which settings would you recommend", "is it worth it": an answer in words,
/// whatever else is named in it.
pub(super) fn asks_for_advice(text: &str) -> bool {
    let low = format!(
        " {} ",
        text.to_lowercase().replace(['?', ',', '.', '!'], " ")
    );
    let advice = [
        " recommend ",
        " recommended ",
        " advice ",
        " should i ",
        " worth ",
        " what do you think ",
        " pros and cons ",
        " what would you ",
        " would you ",
        " best way ",
        " good way ",
        " better for ",
        " tips ",
        " how often should ",
        " if you were me ",
        " how do i tell ",
    ]
    .iter()
    .any(|sign| low.contains(sign));
    advice && !low.contains(" would you please ") || only_asks(text) && low.contains(" should ")
}

/// "Help me make the browser quieter": a job to think through with them,
/// whatever was said before.
fn asks_for_help(text: &str) -> bool {
    let low = text.to_lowercase();
    let low = low.trim_start_matches(|c: char| !c.is_alphabetic());
    let asks = [
        "",
        "please ",
        "pls ",
        "can you ",
        "can u ",
        "could you ",
        "would you ",
        "paco ",
        "hey ",
        "i need you to ",
    ];
    asks.iter()
        .filter_map(|ask| low.strip_prefix(ask))
        .filter_map(|rest| rest.strip_prefix("help me "))
        .any(|what| {
            let learns = ["understand", "learn", "with", "remember", "find"];
            let first = what.split_whitespace().next().unwrap_or_default();
            what.split_whitespace().count() > 1 && !learns.contains(&first)
        })
        && !super::engine::is_writing(text)
}

/// "Only the second one", "all except the browser": what comes after such a
/// word has to be in the order too, or it does more than was asked.
fn leaves_out_the_limit(text: &str, request: &str) -> bool {
    const HALVES: &[&str] = &["only", "just", "except", "but", "without", "besides"];
    let words = |said: &str| -> Vec<String> {
        said.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (said, there) = (words(text), words(request));
    let Some(at) = said.iter().position(|w| LIMITS.contains(&w.as_str())) else {
        return false;
    };
    // An edge or a half is itself what the order has to name.
    let after = match HALVES.contains(&said[at].as_str()) {
        true => &said[at + 1..],
        false => &said[at..],
    };
    let there = there.join(" ");
    let missing =
        |word: &&String| !SMALL.contains(&word.as_str()) && !there.contains(word.as_str());
    after.iter().take(4).any(|word| missing(&word))
}

/// Whether these are the words of an example in the list of what he can do.
/// That they work can't depend on a model.
fn he_told_them_so(text: &str) -> bool {
    let plain = |said: &str| -> String {
        let kept = said.chars().filter(|c| c.is_alphanumeric() || *c == ' ');
        kept.collect::<String>().to_lowercase()
    };
    let said = plain(text);
    abilities::requests().any(|own| plain(own) == said.trim())
}

/// Whether somebody says that they want something, or asks how they could.
fn wants_something(text: &str) -> bool {
    const WISH: &[&str] = &[
        "want",
        "wanna",
        "need",
        "like",
        "love",
        "wish",
        "trying",
        "looking",
        "something",
        "anything",
    ];
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|word| any.contains(word));
    words.len() > 3 && (has(WISH) || has(&["i", "we"]) && (only_asks(text) || has(&["can"])))
}

fn has_a_limit(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| LIMITS.contains(&w))
}

pub(super) fn how_to_read() -> String {
    t!("front.how_to_read", known = abilities::sayings())
}

/// What gets something done that they want.
#[derive(Clone, Copy, PartialEq)]
enum DoneWith {
    Program,
    Job,
    Nothing,
}

impl Assistant {
    pub fn talks_lean(&mut self, lean: bool) {
        self.lean = lean;
    }

    /// Little to read, then what was said, and what they wrote alone at the
    /// end. A small model goes by what it read last.
    pub(super) fn few_words_first(&self, facts: &str, text: &str) -> Vec<LlmChatMessage> {
        let today = chrono::Local::now().format("%A, %B %-d, %Y").to_string();
        let mut system = t!("front.few_words", today = today);
        system.push_str(facts);
        let mut messages = self.with_what_was_said(&system, "", text, true);
        if let Some(last) = messages.last_mut() {
            last.content = text.to_string();
        }
        messages
    }

    pub fn goes_by(&mut self, way: Way) {
        self.way = way;
    }

    /// Whether a rule may answer this without anyone else having read it.
    /// Every one that could speak up before the model is in here.
    fn is_a_sure_thing(&self, text: &str) -> bool {
        if has_a_limit(text) || asks_for_advice(text) {
            return false;
        }
        let said = |wish: &dyn std::fmt::Debug| format!("{wish:?}");
        let before = self.before.as_ref().map(|b| b.text.clone());
        let before = before.unwrap_or_default();
        let names = self.desktop_names.clone().unwrap_or_default();
        takes_in_every_word(text, &reading::of)
            || takes_in_every_word(text, &|t| so_now::understand(t, &before).map(|w| said(&w)))
            || takes_in_every_word(text, &|t| did_that::understand(t).map(|w| said(&w)))
            || takes_in_every_word(text, &|t| did_that::asks_what_he_did(t).map(|w| said(&w)))
            || takes_in_every_word(text, &|t| go_ahead::understand(t).then_some(()))
            || takes_in_every_word(text, &|t| {
                desktop_words::understand(t, &names).map(|deed| said(&deed))
            })
            || takes_in_every_word(text, &|t| self.wants_a_shortcut(t).map(|wish| said(&wish)))
    }

    /// Whether the model gets this before any rule may act on it.
    pub(super) fn needs_reading(&self, session: &Session, text: &str) -> bool {
        // "Why?", said to his question.
        if self.offered.is_some() && did_that::asks_what_for(text) {
            return false;
        }
        self.way != Way::Rules
            && session.pending.is_none()
            && !self.settled
            && !self.pressed
            && !self.by_menu
            && !self.following
            && !self.sensing
            && !self.in_a_shortcut
            // "I meant the other one" has a place of its own.
            && !matches!(
                meant::correction(text),
                Some(Correction::Meant(_) | Correction::NotThat | Correction::DontKeep)
            )
            && !self.explains_a_word(text)
            // The hello asked for it.
            && !(self.first_words && self.first_name(text).is_some())
            && confirmation(text).is_none()
            && pick(text, &session.choices).is_none()
            && !is_a_plain_sum(text)
            // Nobody else hears of it, not even that it begins.
            && private_chat::understand(text).is_none()
            && !(self.way == Way::Sure && self.is_a_sure_thing(text))
    }

    /// The whole sentence, read by the model. `None` leaves it to the rules.
    pub(super) fn read_whole(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // These very words, understood before, and nobody took it back.
        let theirs = self.learned.wants_word_for_word(text);
        let theirs = theirs.or_else(|| self.what_they_told_me(text));
        // Nor the words that he tells people to say.
        let theirs = theirs.or_else(|| he_told_them_so(text).then(|| text.to_string()));
        if let Some(way) = theirs.filter(|way| self.knows(way)) {
            self.decide(&way, None, true);
            self.settled = true;
            let reply = self.answer(session, &way, progress);
            self.settled = false;
            if !self.is_private() {
                self.learned.was_used(text);
            }
            return Some(reply);
        }
        if self.nobody_reads() {
            return self.only_offered(session, text, progress);
        }
        if let Some(reply) = self.numbers_in_a_file(session, text, progress) {
            return Some(reply);
        }
        // "And again" is about what was just done, and that is kept elsewhere.
        if self.way == Way::Sure && again::understand(text).is_some() {
            return None;
        }
        self.by_the_model(session, text, progress)
    }

    /// What the model makes of a sentence that no rule is sure about, or that
    /// a rule was sure about and got nowhere with. `None` leaves it to them.
    pub(super) fn by_the_model(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        self.was_read = Some(text.to_string());
        progress(Progress::Doing(
            t!("engine.working_out_what_you_mean").into(),
        ));
        let before = self.what_came_before(text);
        let before_it = before.clone();
        let Some(mut understood) = self.ask_what_they_want(text, &before) else {
            return self.only_offered(session, text, progress);
        };
        self.log("INFO", &format!("read as {understood:?}"));
        // A question gets an answer, whatever is named in it. So what it was
        // taken for only runs when it does nothing but look.
        let looks = |request: &str| reading::of(request).is_none_or(|reading| reading.looks);
        // "Do a t-test on these" is worked out here, and so is "does it cost
        // more the farther I drive", which is about no drive of a computer.
        let is_worked_out = lookups::is_worked_out(&understood.request);
        if is_worked_out {
            understood.wants = Wants::Talk;
        }
        if understood.wants == Wants::Act
            && only_asks_all_along(text)
            && !looks(&understood.request)
        {
            understood.wants = Wants::Look;
        }
        // One of the examples, word for word, for something that is no order.
        if understood.wants == Wants::Act
            && !might_be_an_order(text)
            && is_only_an_example(&understood.request, &[&before, text])
        {
            understood.wants = Wants::Talk;
        }
        // "Lock the screen" is an order, whatever it was called.
        if understood.wants == Wants::Look
            && !only_asks(text)
            && !only_asks(&understood.request)
            && self.knows(&understood.request)
            && !looks(&understood.request)
        {
            understood.wants = Wants::Act;
        }
        // What a rule reads with every word of theirs says more than a shorter
        // copy: "open music with that player from now on" and not "open music",
        // "make this one my default browser" and not "change my browser".
        let whole = |text: &str| {
            reading::of(text).filter(|r| !r.looks && reading::left_anywhere(text, r).is_empty())
        };
        // One that has it all, spelled right, is no shorter.
        let spelled = spelled_like(text, &understood.request);
        if understood.wants == Wants::Act && !says_all_of(&understood.request, &spelled) {
            let theirs = whole(text);
            let read = reading::of(&understood.request);
            let same_rule = theirs
                .as_ref()
                .zip(read.as_ref())
                .is_some_and(|(theirs, read)| theirs.rule == read.rule);
            let says_it_all = same_rule || says_all_of(text, &understood.request);
            // And it says more than something that isn't much like it.
            if theirs.is_some()
                && theirs != read
                && self.knows(text)
                && (says_it_all || !self.is_much_like(text, &understood.request))
            {
                understood.request = text.to_string();
            }
        }
        // A time that nobody named is asked for and not made up.
        if understood.wants == Wants::Act
            && has_a_number_nobody_said(&understood.request, &[&before, text])
        {
            if self.knows(text) {
                understood.request = text.to_string();
            } else if self.is_much_like(text, &understood.request) {
                return Some(self.ask_whether(text, understood.request));
            } else {
                // Only one of the examples, for want of anything better.
                understood.wants = Wants::Cannot;
            }
        }
        // For tomorrow is not for now, and their own words say when.
        if understood.wants == Wants::Act && schedule::loses_the_time(text, &understood.request) {
            understood.request = text.to_string();
        }
        // "All but the browser" and the order says nothing of a browser.
        let limited = has_a_limit(text);
        let changes = !looks(&understood.request);
        if understood.wants == Wants::Act
            && changes
            && leaves_out_the_limit(text, &understood.request)
        {
            understood.wants = Wants::Part;
        } else if understood.wants == Wants::Part
            && (!limited || !leaves_out_the_limit(text, &understood.request))
        {
            // "Call it Holidays instead" says nothing of a part.
            understood.wants = Wants::Act;
        }
        // "How do I make a call from here" is a question about it.
        if understood.wants == Wants::Cannot && only_asks(text) {
            understood.wants = Wants::Talk;
        }
        // The nearest thing may be the very thing they said.
        if understood.wants == Wants::Cannot
            && says_all_of(&understood.request, text)
            && self.knows(&understood.request)
        {
            understood.wants = Wants::Act;
        }
        // "What is this computer called" is no chat.
        if understood.wants == Wants::Talk
            && asks_about_this_computer(text)
            && !asks_for_advice(text)
            && !is_worked_out
        {
            understood.wants = Wants::Look;
        }
        // To look for it on the web is what somebody does who can't tell. He
        // tells, and offers that himself where he doesn't know.
        let is_a_search = |request: &str| {
            use super::browser::{self, To};
            matches!(browser::understand(request), Some(To::Search(..)))
                || matches!(
                    super::everyday::understand(request),
                    Some(super::everyday::Everyday::WebSearch { .. })
                )
        };
        if understood.wants == Wants::Talk && is_a_search(&understood.request) {
            understood.request.clear();
        }
        // "What date is it today" is known here to the letter, and no answer
        // from memory is better.
        let known_here = |reading: &reading::Reading| {
            reading.looks && reading::left_anywhere(text, reading).is_empty()
        };
        let only_answers = matches!(understood.wants, Wants::Talk | Wants::Look);
        if only_answers && reading::of(text).as_ref().is_some_and(known_here) {
            return None;
        }
        // One of his looks, by its name and with every word used. A small model
        // that reads a list of them writes the whole list.
        let a_look = matches!(dress::understand(text), Some(dress::Wish::Ready(_)));
        if a_look
            && !only_asks(text)
            && reading::of(text).is_some_and(|r| reading::left_anywhere(text, &r).is_empty())
        {
            return None;
        }
        // "Why did you ask me that?" is answered from what is on record, in
        // their words and not in the example that it was taken for.
        if did_that::understand(&understood.request).is_some()
            && did_that::understand(text).is_some()
        {
            return None;
        }
        // Ubuntu has more settings than the list that it was read with.
        let may_be_one = match understood.wants {
            Wants::Act | Wants::Part | Wants::Cannot => true,
            Wants::Look => !only_asks(text),
            // "Never go to sleep when plugged in" is said like a rule for life.
            Wants::Talk | Wants::Plan => {
                !only_asks_all_along(text)
                    && !asks_for_advice(text)
                    && !asks_for_help(text)
                    && (preferences::names_one(text)
                        || might_be_an_order(text)
                            && panels::named(text).is_some_and(|name| name.contains(' '))
                        // "The scroll bars keep disappearing on me."
                        || !self.settings_near(text, "").is_empty())
            }
        };
        // "The page goes up when I want it down" was once taken for a sum.
        let counts = is_worked_out && text.contains(|c: char| c.is_ascii_digit());
        if may_be_one && !counts {
            let nothing_else =
                understood.wants == Wants::Cannot || !self.knows(&understood.request);
            let sure = understood.wants == Wants::Act;
            match self.which_setting(text, &understood.request, nothing_else, sure, progress) {
                Some(Meant::Change(way)) if leaves_a_number_out(&way, text) => {
                    return Some(self.ask_whether(text, way));
                }
                Some(Meant::Change(way)) => {
                    understood = Understood {
                        wants: Wants::Act,
                        request: way,
                    };
                }
                Some(Meant::On(page)) => {
                    // "There's paper stuck in the printer" wants no settings.
                    let told = match might_be_an_order(text) {
                        true => None,
                        false => self.help_with(text, progress),
                    };
                    return Some(told.unwrap_or_else(|| self.open_page(&page, text)));
                }
                Some(Meant::IsSo(reply)) => return Some(*reply),
                Some(Meant::Neither) => understood.wants = Wants::Cannot,
                None => {}
            }
        }
        let Understood { wants, request } = understood;
        // What Ubuntu's own help has a page about, unless there is something
        // to find out about this computer first.
        let only_programs = lookups::read(&request)
            .iter()
            .all(|look| matches!(look, lookups::Lookup::Programs(_)));
        if matches!(wants, Wants::Talk | Wants::Plan | Wants::Cannot) && only_programs {
            if let Some(told) = self.help_with(text, progress) {
                return Some(told);
            }
        }
        // A word that nobody knows says what to do, or he took it for this
        // before and was wrong: asked once, and known from then on.
        let new = self.new_word_in(text, &request).is_some();
        let wrong = self.learned.is_known_wrong(text, &request);
        let talks = matches!(wants, Wants::Talk | Wants::Plan);
        if !talks && (wrong || new && (wants != Wants::Act || !self.knows(&request))) {
            return Some(self.what_should_i_do(session, text, &request));
        }
        // What a word of statistics means is known here, with an example that
        // is right.
        if talks && self.settings.paco.math_in_words {
            if let Some(says) = explained::answers(text) {
                return Some(Reply::say(says));
            }
        }
        match wants {
            // "I don't like the bubble around that" is no order, and what would
            // help is one: a question, before a talk that knows of nothing.
            Wants::Talk
                if !only_asks_all_along(text)
                    && !asks_for_advice(text)
                    && !request.is_empty()
                    && lookups::read(&request).is_empty()
                    && self.knows(&request)
                    && !looks(&request) =>
            {
                return Some(self.ask_whether(text, request))
            }
            Wants::Talk | Wants::Plan
                if !lookups::read(&request).is_empty() || self.goes_on_from_numbers(text) =>
            {
                let mut all = lookups::read(&request);
                if all.is_empty() {
                    all.push(lookups::Lookup::Worked);
                }
                // Whoever wants something explained is told, and pushed no
                // programs. What a command does is no matter for one either.
                let pushes = all
                    .iter()
                    .any(|l| matches!(l, lookups::Lookup::Programs(_)));
                let done_with = match pushes {
                    true => self.what_it_is_done_with(text),
                    false => DoneWith::Program,
                };
                if done_with != DoneWith::Program {
                    all.retain(|l| !matches!(l, lookups::Lookup::Programs(_)));
                }
                if done_with == DoneWith::Job {
                    return Some(self.tell_and_offer(session, text, progress));
                }
                let helping = wants == Wants::Plan || asks_for_help(text);
                let told = self.with_what_was_looked_up(session, text, &all, helping, progress);
                return Some(told.unwrap_or_else(|| self.talk(session, text, helping, progress)));
            }
            Wants::Talk | Wants::Plan => {
                let helping = wants == Wants::Plan || asks_for_help(text);
                let told = self.a_program_for(session, text, helping, progress);
                return Some(told.unwrap_or_else(|| self.talk(session, text, helping, progress)));
            }
            Wants::Look if request.is_empty() || !self.knows(&request) || !looks(&request) => {
                // Whether something is on is known here without a look around.
                if let Some(so) = self.what_is_so(&request) {
                    return Some(so);
                }
                let about = match request.is_empty() || !only_asks(&request) {
                    true => text,
                    false => request.as_str(),
                };
                return Some(self.work_on(session, Job::question(about), progress));
            }
            // A rule may know the whole of it all the same.
            Wants::Cannot if exactly(text).is_some() && self.knows(text) => return None,
            Wants::Cannot => {
                let told = self.a_program_for(session, text, false, progress);
                let told = told.filter(|told| !told.choices.is_empty());
                return Some(told.unwrap_or_else(|| self.not_yet(&request)));
            }
            Wants::Part if self.knows(&request) => {
                return Some(
                    Reply::ask_back(t!("front.only_all_of_it", request = request))
                        .choice(t!("engine.yes_do_that"), request),
                )
            }
            // Nothing that he does is any part of it, so it may be no order.
            Wants::Part if might_be_an_order(text) => return Some(self.not_yet("")),
            Wants::Part => return Some(self.talk(session, text, false, progress)),
            Wants::Look | Wants::Act => {}
        }
        if request.is_empty() {
            return Some(self.talk(session, text, false, progress));
        }
        // "Is it possible to hide the clock": yes, and it waits for the word.
        if whether_he_can(text) && self.knows(&request) && !looks(&request) {
            return Some(
                Reply::ask_back(t!("front.yes_i_can"))
                    .choice(t!("engine.yes_do_that"), request)
                    .choice(t!("reply.no"), "no"),
            );
        }
        // What was done for the line before isn't done again.
        let mut before: Vec<String> = self
            .did_before
            .replace(request.clone())
            .into_iter()
            .collect();
        before.extend(self.their_line_before(text));
        let mut orders: Vec<&str> = request.split("&&").map(str::trim).collect();
        if orders.len() > 1 {
            // Unless they name it again.
            let low = text.to_lowercase();
            orders.retain(|order| {
                let named = order
                    .split(' ')
                    .any(|word| word.len() > 3 && low.contains(word));
                named || !before.iter().any(|done| done.eq_ignore_ascii_case(order))
            });
        }
        // "The pdf about the boiler" is a file with that in its name.
        let by_its_words = match &orders[..] {
            [order] if !self.knows(order) => self.with_the_file_in_it(order),
            _ => None,
        };
        if let Some(order) = &by_its_words {
            orders = vec![order];
        }
        if !orders.iter().all(|order| self.knows(order)) {
            // "What about February" asks for no work on this computer.
            if only_asks(&request) && !is_about_the_computer(&request) {
                return Some(self.talk(session, text, false, progress));
            }
            // "Open the ebook reader", and there is none yet.
            let wanted = match (exactly(orders[0]), orders.len()) {
                (Some(Intent::Open(wanted)), 1) => Some(wanted),
                _ => None,
            };
            if let Some(wanted) = wanted.filter(|wanted| lookups::is_a_kind_of_program(wanted)) {
                let look = [lookups::Lookup::Programs(wanted)];
                let told = self.with_what_was_looked_up(session, text, &look, false, progress);
                if told.as_ref().is_some_and(|told| !told.choices.is_empty()) {
                    return told;
                }
            }
            // "Drop the needle" says nothing that anybody could try here, so
            // it is a way of theirs to say something.
            let of_before = takes_from_before(&request, text, &before_it, 1);
            let gives_work = of_before || self.gives_work(text) || self.gives_work(&request);
            if orders.len() == 1 && !gives_work {
                let told = self.a_program_for(session, text, false, progress);
                if told.as_ref().is_some_and(|told| !told.choices.is_empty()) {
                    return told;
                }
                return Some(self.what_should_i_do(session, text, &request));
            }
            // "Make it 4 gigs" alone doesn't say what "it" is.
            let goal = if of_before { request.as_str() } else { text };
            return Some(self.work_on(session, Job::new(goal), progress));
        }
        // Whether to ask first is decided in one place, for every order.
        let named = match &orders[..] {
            [order] => self.by_its_name(text, order),
            _ => None,
        };
        let one = named.unwrap_or_else(|| orders.join(" and "));
        let gap = match new {
            _ if orders.iter().all(|order| looks(order)) => None,
            true => Some(Gap::Deed),
            false => self.left_open(text, &before_it, &one),
        };
        let decision = self.decide(&one, gap, false);
        if decision == Decision::Ask {
            return Some(self.ask_whether(text, one));
        }
        self.settled = true;
        let mut whole: Option<Reply> = None;
        let one_order = orders.len() == 1;
        for order in &orders {
            // Asked how things are, nothing gets ready to change them.
            let so = looks(order).then(|| self.what_is_so(order)).flatten();
            let one = so.unwrap_or_else(|| self.answer(session, order, progress));
            whole = Some(match whole {
                None => one,
                Some(before) => before.and_then(one),
            });
            if session.pending.is_some() {
                break;
            }
        }
        self.settled = false;
        if let (Some(reply), Decision::DoAndSay) = (&mut whole, decision) {
            if reply.ok && !reply.missed && !reply.asks {
                reply.text = t!("meant.taken_as", request = one, answer = reply.text);
                let not_that = Choice::new(t!("asking.not_what_i_meant"), NOT_THAT);
                reply.choices.push(not_that);
            }
        }
        if let (Some(reply), true) = (&whole, one_order) {
            self.note_what_it_meant(text, orders[0], reply);
            // "Open Firefox" says all of it, whatever came before. "The
            // cheaper one" only means something behind another line.
            self.only_there = false;
            self.came_after = super::asking::leans_on_the_last(text)
                || takes_from_before(orders[0], text, &before_it, 0);
        }
        whole
    }

    /// "I want to read my ebooks here" asks for no program, and one is what
    /// would help. A small model that reads the whole sentence misses that,
    /// and asked about it alone it hardly ever does.
    fn kind_of_program_for(&mut self, text: &str) -> Option<String> {
        match wants_something(text) {
            true => self.done_with_what_program(text),
            false => None,
        }
    }

    /// Whether it takes a program at all, or this computer can do it itself.
    fn what_it_is_done_with(&mut self, text: &str) -> DoneWith {
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("front.program_or_job")),
                LlmChatMessage::new("user", t!("front.they_say", text = text)),
            ],
            max_tokens: Some(12),
            one_line: true,
            ..Question::with(Carries::OnlyTheirWords)
        };
        let Ok(answer) = self.brain.ask_once(&question, false, &mut |_| {}) else {
            return DoneWith::Program;
        };
        self.log("INFO", &format!("it is done with: {}", answer.text));
        let said = answer.text.trim().to_lowercase();
        match said.split(|c: char| !c.is_alphabetic()).next() {
            Some("job") => DoneWith::Job,
            Some("none") => DoneWith::Nothing,
            _ => DoneWith::Program,
        }
    }

    /// "Can you help me make a swap file": what has to be done is told, and a
    /// yes is all it takes for him to do it.
    fn tell_and_offer(&mut self, session: &mut Session, text: &str, progress: OnProgress) -> Reply {
        self.about_a_job = true;
        let told = self.talk(session, text, true, progress);
        self.about_a_job = false;
        match told.ok && !told.asks && session.pending.is_none() {
            true => self.offer_to_work_on(session, text, Some(told)),
            false => told,
        }
    }

    fn done_with_what_program(&mut self, text: &str) -> Option<String> {
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", t!("front.what_program")),
                LlmChatMessage::new("user", t!("front.they_say", text = text)),
            ],
            max_tokens: Some(12),
            one_line: true,
            ..Question::with(Carries::OnlyTheirWords)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let kind = answer.text.trim().trim_end_matches('.').to_lowercase();
        let some = (1..=4).contains(&kind.split_whitespace().count());
        let kind = Some(kind).filter(|kind| some && kind != "none" && !kind.contains(':'))?;
        self.log("INFO", &format!("a program could help: {kind}"));
        Some(kind)
    }

    /// What comes of it, when a program is what would help.
    fn a_program_for(
        &mut self,
        session: &mut Session,
        text: &str,
        helping: bool,
        progress: OnProgress,
    ) -> Option<Reply> {
        let look = [lookups::Lookup::Programs(self.kind_of_program_for(text)?)];
        self.with_what_was_looked_up(session, text, &look, helping, progress)
    }

    /// What they said these words mean, when that is something to do. A word
    /// for a time or a person only helps to understand them.
    fn what_they_told_me(&self, text: &str) -> Option<String> {
        let low = text.to_lowercase();
        let opened = || self.learned.told_to_mean(low.strip_prefix("open ")?);
        let meant = self.learned.told_to_mean(text).or_else(opened)?;
        if let Found::One(app) = self.app_called(meant) {
            return Some(format!("open {}", app.name));
        }
        self.knows(meant).then(|| meant.to_string())
    }

    /// Whether this is an order that he can do once somebody read it out of a
    /// loose sentence.
    pub fn knows_the_order(&self, order: &str) -> bool {
        self.knows(order)
    }

    /// What these very words stand for, when he learned that.
    pub fn what_it_learned(&self, text: &str) -> Option<String> {
        self.learned.wants_word_for_word(text)
    }

    /// Nobody was there to read a moment ago, so the rules do what they can.
    pub(super) fn nobody_reads(&self) -> bool {
        self.unread
            .is_some_and(|since| since.elapsed() < NOBODY_READS)
    }

    /// Without a model there are the rules. What they read in every word is
    /// done, and with a word left over it is a guess that waits for a yes.
    fn only_offered(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // How they put it before is a word of theirs and no guess.
        let theirs = self.learned.in_their_way(text).into_iter();
        if let Some(way) = theirs.into_iter().find(|way| self.knows(way)) {
            self.settled = true;
            let reply = self.answer(session, &way, progress);
            self.settled = false;
            return Some(reply);
        }
        // A question changes nothing, whoever reads it.
        let reading = reading::of(text);
        if only_asks_all_along(text) || reading.as_ref().is_some_and(|reading| reading.looks) {
            return None;
        }
        let left = reading.as_ref().map(|r| reading::left_anywhere(text, r));
        let heard = reading.map(|reading| reading::heard(text, &reading));
        let heard = heard.filter(|heard| self.knows(heard));
        let heard = heard.or_else(|| exactly(text)?.in_words());
        let heard = heard.or_else(|| Some(self.sense_of(text)?.request));
        let mended = || slips::likeliest(text).filter(|mended| self.knows(mended));
        let heard = heard.or_else(mended);
        let heard = heard.or_else(|| self.knows(text).then(|| text.to_string()))?;
        if nearest::only_looks(&heard) {
            return None;
        }
        // "Remember that the key is under the pot" is named, whoever reads it.
        let gap = match left {
            Some(left) if !left.is_empty() => Some(Gap::Deed),
            _ if only_states(text) => Some(Gap::Deed),
            // No rule read the whole of it, so what is over counts.
            None if !self.over(text, &heard).is_empty() => Some(Gap::Deed),
            _ => self.left_open(text, "", &heard),
        };
        match self.decide(&heard, gap, false) {
            Decision::Do | Decision::AlwaysAsk => None,
            // Without anybody who understands it, a guess stays a question.
            Decision::DoAndSay | Decision::Ask => Some(self.ask_whether(text, heard)),
        }
    }

    /// Words of a sentence that this was made of without them.
    fn over(&self, text: &str, heard: &str) -> Vec<String> {
        let same = |said: &str| {
            let made_of = exactly(said).and_then(|intent| intent.in_words());
            let made_of = made_of.or_else(|| Some(self.sense_of(said)?.request));
            made_of.is_some_and(|made_of| made_of == heard)
        };
        reading::over(text, heard, &same)
    }

    /// One plain word that he can't, and what comes nearest.
    fn not_yet(&self, nearest: &str) -> Reply {
        let reply = Reply::sorry(t!("front.not_yet"));
        match !nearest.is_empty() && self.knows(nearest) {
            true => reply.choice(nearest, nearest),
            false => reply,
        }
    }

    /// Their own line before this one.
    fn their_line_before(&self, text: &str) -> Option<String> {
        let mut theirs = self.turns.iter().rev().filter(|turn| turn.role == "user");
        let newest = theirs.next()?;
        match newest.text == text {
            true => theirs.next().map(|turn| turn.text.clone()),
            false => Some(newest.text.clone()),
        }
    }

    /// The last things they said and what came of each, in one line each.
    pub(super) fn what_came_before(&self, text: &str) -> String {
        self.last_turns(text, false)
    }

    /// The same, without what the cloud was never told.
    pub(super) fn what_came_before_out_there(&self, text: &str) -> String {
        self.last_turns(text, true)
    }

    fn last_turns(&self, text: &str, out: bool) -> String {
        const TURNS: usize = 3;
        // The newest turn may be this very sentence.
        let mut turns = self.turns.iter().rev().peekable();
        turns.next_if(|turn| turn.role == "user" && turn.text == text);
        let shares = self.brain.share_personal;
        let turns = turns.filter(|turn| !out || !turn.private && (!turn.stayed || shares));
        let turns: Vec<_> = turns.take(2 * TURNS).collect();
        let mut said = String::new();
        for turn in turns.into_iter().rev() {
            let line = turn.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let line = crate::core::text::shorten(&line, 160);
            let who = match turn.role {
                "user" => t!("front.they"),
                _ => t!("front.paco"),
            };
            said.push_str(&format!("{who}: {line}\n"));
        }
        said
    }

    /// Whether a wording means the same without what came before it. Then it is
    /// theirs, and the next time nobody has to read it.
    /// No guess that is worth a yes: what comes near is on buttons, and they
    /// can say it in their own words.
    fn what_should_i_do(&mut self, session: &mut Session, text: &str, not: &str) -> Reply {
        self.decided = Some(Reason::NewDeed);
        let mut reply = Reply::ask_back(t!("asking.what_should_i_do"));
        for other in self.what_else_it_may_be(text, not) {
            reply = reply.choice(other.clone(), other);
        }
        if reply.choices.is_empty() {
            reply.text = t!("asking.say_it_another_way").into();
        }
        self.before = None;
        session.pending = Some(Pending::Meant(text.to_string()));
        self.will_remember = true;
        reply
    }

    /// Whether something waits to be read by itself, so that it is known the
    /// next time.
    pub fn has_one_to_read(&self) -> bool {
        let last = self.took_it_for.is_some() && self.came_after && !self.only_there;
        last || !self.to_read_alone.is_empty()
    }

    pub fn reads_one_alone(&mut self) -> bool {
        let last = self.took_it_for.clone();
        let last = last.filter(|_| self.came_after && !self.only_there);
        // What was said last isn't known to be right before they say more. Read
        // now, it is known as soon as they do.
        if let Some((said, meant)) = last {
            let alone = self.ask_what_they_want(&said, "");
            let same = |alone: Understood| alone.wants == Wants::Act && alone.request == meant;
            self.came_after = !alone.is_some_and(same);
            self.only_there = self.came_after;
            return true;
        }
        let Some((said, meant)) = self.to_read_alone.pop() else {
            return false;
        };
        let alone = self.ask_what_they_want(&said, "");
        if alone.is_some_and(|alone| alone.wants == Wants::Act && alone.request == meant) {
            self.pick_up(&said, &meant, How::Done);
        }
        true
    }

    /// An answer in words, for what was read as talk.
    fn talk(
        &mut self,
        session: &mut Session,
        text: &str,
        helping: bool,
        progress: OnProgress,
    ) -> Reply {
        (self.helping, self.is_talk) = (helping, true);
        let reply = self.chat(session, text, progress);
        (self.helping, self.is_talk) = (false, false);
        reply
    }

    pub(super) fn ask_what_they_want(&mut self, text: &str, before: &str) -> Option<Understood> {
        // What the cloud hasn't read doesn't go there with the next line.
        let theirs = self.what_their_words_meant(text);
        let (before, carries) = match self.brain.asks_the_cloud() {
            true => (
                self.what_came_before_out_there(text),
                Carries::OnlyTheirWords,
            ),
            false if theirs.is_empty() && before.is_empty() => {
                (String::new(), Carries::OnlyTheirWords)
            }
            false => (theirs + before, Carries::StaysHere("what was said before")),
        };
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", how_to_read()),
                LlmChatMessage::new("user", t!("front.said", before = before, text = text)),
            ],
            one_line: true,
            // Two rows of numbers take their room.
            max_tokens: Some(if text.matches(|c: char| c.is_ascii_digit()).count() > 8 {
                200
            } else {
                60
            }),
            ..Question::with(carries)
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {});
        self.unread = answer.is_err().then(Instant::now);
        // A line that makes no sense is no order.
        Some(read_line(&answer.ok()?.text).unwrap_or(Understood {
            wants: Wants::Talk,
            request: String::new(),
        }))
    }
}

/// "Get rid of it", read as "delete the tmpfs", and that is what the lines
/// before were about.
/// The first `skip` words of the request say what to do with it.
fn takes_from_before(request: &str, text: &str, before: &str, skip: usize) -> bool {
    let words = |text: &str| -> Vec<String> {
        let low = text.to_lowercase();
        let all = low.split(|c: char| !c.is_alphanumeric());
        all.filter(|word| word.len() > 2 && !is_small(word))
            .map(str::to_string)
            .collect()
    };
    let (said, before) = (words(text), words(before));
    let mut last = words(request).into_iter().skip(skip);
    last.any(|word| !said.contains(&word) && before.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_with_a_job_is_thought_through() {
        for text in [
            "help me make the browser quieter",
            "can you help me set up a guest account?",
            "please help me speed up this laptop",
        ] {
            assert!(asks_for_help(text), "{text}");
        }
        for text in [
            "help me understand fractions",
            "help me write a letter to the landlord",
            "help me",
            "help",
            "they never help me with that",
        ] {
            assert!(!asks_for_help(text), "{text}");
        }
    }

    #[test]
    fn it_can_be_what_the_lines_before_were_about() {
        let before = "They wrote: make me a ramdisk\nYou: Done, the ramdisk is there.";
        let takes = |request, text| takes_from_before(request, text, before, 1);
        assert!(takes("delete the ramdisk", "get rid of it"));
        assert!(!takes("delete the needle", "drop the needle"));
        assert!(!takes("delete it", "get rid of it"));
    }

    #[test]
    fn a_line_is_read_and_anything_else_is_not() {
        let read = |line: &str| read_line(line).map(|u| (u.wants, u.request));
        assert_eq!(
            read("do: open the calendar && volume up"),
            Some((Wants::Act, "open the calendar && volume up".into()))
        );
        assert_eq!(read("talk:"), Some((Wants::Talk, String::new())));
        assert_eq!(read("Cannot"), Some((Wants::Cannot, String::new())));
        assert_eq!(read("I would open it: now"), None);
        assert_eq!(read(""), None);
    }

    #[test]
    fn an_example_that_nobody_asked_for_is_none() {
        let copied = "remind me at 5 pm to call the bank";
        assert!(how_to_read().contains(copied), "the example went");
        assert!(is_only_an_example(
            copied,
            &["my fish is ill", "since monday"]
        ));
        assert!(!is_only_an_example(
            copied,
            &["the bank, at 5", "remind me of it"]
        ));
        assert!(!is_only_an_example("volume down", &["", "my ears hurt"]));
    }

    #[test]
    fn a_time_that_nobody_named_is_made_up() {
        let shown = "remind me at 5 pm to stretch";
        assert!(leaves_a_number_out(
            "turn sounds on",
            "play a sound 3 times"
        ));
        assert!(!leaves_a_number_out("dim after 5 minutes", "dim after 5"));
        assert!(!leaves_a_number_out("turn wifi on", "turn on my wifi6"));
        assert!(has_a_number_nobody_said(
            shown,
            &["", "remind me to stretch"]
        ));
        assert!(!has_a_number_nobody_said(shown, &["", "stretch at five"]));
        assert!(!has_a_number_nobody_said(
            shown,
            &["what's on at 5?", "remind me to go"]
        ));
        assert!(!has_a_number_nobody_said(
            "set the volume to 99%",
            &["", "louder than ever"]
        ));
    }

    #[test]
    fn the_nearest_thing_may_be_what_they_said() {
        let near = "get me a picture of a windmill";
        assert!(says_all_of(near, "can you find me a picture of a windmill"));
        assert!(!says_all_of(near, "paint a picture of a windmill"));
        assert!(!says_all_of("", "please"));
    }

    #[test]
    fn what_is_left_out_makes_it_a_part() {
        for (said, order) in [
            (
                "make everything light except the terminal",
                "make everything light",
            ),
            ("dim just the left monitor", "make the screen darker"),
            (
                "paint only the edge of the window red",
                "make the window red",
            ),
        ] {
            assert!(leaves_out_the_limit(said, order), "{said}");
        }
        assert!(!leaves_out_the_limit(
            "delete only the letter",
            "delete letter.txt"
        ));
        assert!(!leaves_out_the_limit("make it louder", "volume up"));
    }

    #[test]
    fn a_rule_that_skips_a_word_is_not_sure() {
        // Reads "quiet" wherever it stands.
        let reads = |said: &str| said.contains("quiet").then_some(());
        assert!(takes_in_every_word("please be quiet", &reads));
        assert!(!takes_in_every_word(
            "find me a quiet place to read",
            &reads
        ));
        assert!(takes_in_every_word("volume down", &reading::of));
        assert!(!takes_in_every_word(
            "volume down when the news comes on",
            &reading::of
        ));
    }

    #[test]
    fn a_question_is_known_by_how_it_is_built() {
        assert!(only_asks("when was the last update"));
        assert!(only_asks("when the shop opens?"));
        assert!(!only_asks("when the battery is low slow things down"));
        for asks in ["is it on", "What's running?", "should i turn it off"] {
            assert!(only_asks(asks), "{asks}");
        }
        for orders in [
            "can you turn it on",
            "turn it on",
            "are you able to open it",
        ] {
            assert!(!only_asks(orders), "{orders}");
        }
    }
}
