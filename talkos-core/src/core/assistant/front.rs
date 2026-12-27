//! Who reads a sentence first: a quick rule or the model.
//!
//! A rule is instant and never tires, and it only sees the words it knows. So
//! it answers when it is a sure thing: when every word that says something went
//! into what it understood. Everything else is read by the model, whole, before
//! anyone says that it can't be done or found. Whatever comes of it, what is
//! about to happen passes the same checks as ever, and those are last.

use super::brain::{json_in, Carries, Question, Task};
use super::engine::{confirmation, pick, Assistant, OnProgress, Session};
use super::reading;
use super::reply::{Progress, Reply};
use super::work::Job;
use super::{abilities, sense};
use crate::core::ai_router::LlmChatMessage;
use crate::t;
use serde_json::json;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// The rules first, whatever they leave lying.
    #[default]
    Rules,
    /// The model first, for everything.
    Model,
    /// A rule when it is a sure thing, and else the model.
    Sure,
}

/// Words that make an order smaller than it looks.
const LIMITS: &[&str] = &[
    "only", "just", "except", "but", "half", "part", "side", "without", "nothing", "besides",
    "first", "letter", "border", "edge", "frame", "until", "unless", "before", "while",
];

/// What kind of thing it is, whatever it's about. "Is it on", "should it be
/// on" and "turn it on" are three of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wants {
    /// An answer in words: advice, what something means, a chat.
    Talk,
    /// How this computer is now.
    Look,
    Act,
}

/// What the model made of a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Understood {
    wants: Wants,
    request: String,
    too_wide: bool,
}

/// Whether a rule may answer this without anyone else having read it.
pub(super) fn is_a_sure_thing(text: &str) -> bool {
    let Some(reading) = reading::of(text) else {
        return false;
    };
    reading::left_over(text, &reading).is_empty() && !has_a_limit(text) && !asks_for_advice(text)
}

/// "Which settings would you recommend", "is it worth it": an answer in words,
/// whatever else is named in it.
pub(super) fn asks_for_advice(text: &str) -> bool {
    let low = format!(
        " {} ",
        text.to_lowercase().replace(['?', ',', '.', '!'], " ")
    );
    [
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
    .any(|sign| low.contains(sign))
        && !low.contains(" would you please ")
}

fn has_a_limit(text: &str) -> bool {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| LIMITS.contains(&w))
}

/// A word that limits what they want, and that the request doesn't have.
fn limit_left_out(text: &str, request: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_string)
            .collect()
    };
    let has = words(request);
    words(text)
        .iter()
        .any(|w| LIMITS.contains(&w.as_str()) && !has.contains(w))
}

fn how_to_read() -> String {
    t!("front.how_to_read", known = abilities::sayings())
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

    /// The whole sentence, read by the model. `None` leaves it to the rules.
    pub(super) fn read_whole(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let theirs = session.pending.is_none()
            && !self.settled
            && !self.pressed
            && !self.by_menu
            && !self.following
            && !self.sensing
            && !self.in_a_shortcut
            && confirmation(text).is_none()
            && pick(text, &session.choices).is_none();
        if !theirs || self.way == Way::Rules {
            return None;
        }
        if self.way == Way::Sure && is_a_sure_thing(text) {
            return None;
        }
        // Understood before, and nobody took it back: no need to read it again.
        let ways = self.learned.in_their_way(text);
        if let Some(way) = ways.into_iter().find(|way| self.knows(way)) {
            self.settled = true;
            let reply = self.answer(session, &way, progress);
            self.settled = false;
            return Some(reply);
        }
        progress(Progress::Doing(
            t!("engine.working_out_what_you_mean").into(),
        ));
        let understood = self.ask_what_they_want(text)?;
        self.log("INFO", &format!("read as {understood:?}"));
        if understood.wants == Wants::Talk || understood.request.is_empty() {
            return Some(self.chat(session, text, progress));
        }
        if understood.wants == Wants::Look && !self.knows(&understood.request) {
            return Some(self.work_on(session, Job::question(&understood.request), progress));
        }
        let orders: Vec<&str> = understood.request.split("&&").map(str::trim).collect();
        let wide = understood.too_wide || limit_left_out(text, &understood.request);
        if wide && sense::writes(&understood.request) | (orders.len() == 1) {
            let known = orders.iter().all(|order| self.knows(order));
            return Some(match known {
                true => Reply::ask_back(t!("front.only_all_of_it", request = understood.request))
                    .choice(t!("engine.yes_do_that"), understood.request),
                false => Reply::sorry(t!("front.not_yet")),
            });
        }
        if !orders.iter().all(|order| self.knows(order)) {
            return Some(self.work_on(session, Job::new(text), progress));
        }
        self.settled = true;
        let mut whole: Option<Reply> = None;
        for order in orders {
            let one = self.answer(session, order, progress);
            whole = Some(match whole {
                None => one,
                Some(mut before) => {
                    before.text = [before.text.as_str(), one.text.as_str()].join("\n");
                    before.asks |= one.asks;
                    before.ok &= one.ok;
                    before.choices = one.choices;
                    before
                }
            });
            if session.pending.is_some() {
                break;
            }
        }
        self.settled = false;
        if let (Some(reply), false) = (&whole, understood.request.contains("&&")) {
            self.note_what_it_meant(text, &understood.request, reply);
        }
        whole
    }

    /// The last thing they said and what came of it, in one line each.
    fn what_came_before(&self, text: &str) -> Option<(String, String)> {
        // The newest turn may be this very sentence.
        let mut turns = self.turns.iter().rev().peekable();
        turns.next_if(|turn| turn.role == "user" && turn.text == text);
        let one_line = |text: &str| {
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            crate::core::text::shorten(&line, 160)
        };
        let answer = turns.next().filter(|turn| turn.role == "assistant")?;
        let before = turns.next().filter(|turn| turn.role == "user")?;
        Some((one_line(&before.text), one_line(&answer.text)))
    }

    fn ask_what_they_want(&mut self, text: &str) -> Option<Understood> {
        let before = self.what_came_before(text);
        let had_more = before.is_some();
        let said = match before {
            Some((before, answer)) => t!(
                "front.said_after",
                before = before,
                answer = answer,
                text = text
            ),
            None => t!("front.said", text = text),
        };
        let question = Question {
            task: Task::Understand,
            messages: vec![
                LlmChatMessage::new("system", how_to_read()),
                LlmChatMessage::new("user", said),
            ],
            schema: Some(json!({
                "type": "object",
                "properties": {
                    "wants": { "type": "string", "enum": ["talk", "look", "do"] },
                    "request": { "type": "string" },
                    "too_wide": { "type": "string", "enum": ["no", "yes"] }
                },
                "required": ["wants", "request", "too_wide"]
            })),
            max_tokens: Some(90),
            ..Question::with(match had_more {
                true => Carries::StaysHere("what was said before"),
                false => Carries::OnlyTheirWords,
            })
        };
        let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
        let said = json_in(&answer.text);
        Some(Understood {
            wants: match said["wants"].as_str()? {
                "talk" => Wants::Talk,
                "look" => Wants::Look,
                _ => Wants::Act,
            },
            request: said["request"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string(),
            too_wide: said["too_wide"].as_str() == Some("yes"),
        })
    }
}
