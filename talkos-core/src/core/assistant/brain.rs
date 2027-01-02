//! Decides which model answers, cheapest first.
//!
//! Requests the rules understand never get this far. What does goes to the
//! model on this computer, and to the cloud only when the user has switched it
//! on. Every answer says who gave it.

use super::gate::{CloudModel, Gate, Personal, Refused};
use super::plain_math;
use super::window::as_a_round;
use crate::core::ai_router::sent::Witness;
use crate::core::ai_router::{
    LlmChatMessage, LlmClient, LlmError, LlmRequest, LlmResponse, Tool, ToolCall,
};
use crate::core::characters::prompt_guardrails::{equals, guarded};
use crate::core::exec::runner::stopping;
use crate::core::settings::{AiMode, LocalSettings, Settings, Thinking};
use crate::core::what_he_read::Round;
use crate::t;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Who produced an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// TalkOS itself: rules, facts read from the system, or a built-in answer.
    #[default]
    BuiltIn,
    /// A model on this computer.
    Local(String),
    /// A model in the cloud.
    Cloud(String),
}

impl Source {
    /// How to show it next to an answer.
    pub fn label(&self) -> String {
        match self {
            Source::BuiltIn => "built in".to_string(),
            Source::Local(model) => format!("on this computer · {model}"),
            Source::Cloud(model) => format!("cloud · {model}"),
        }
    }
}

/// What a question is for. Some models are better at one than another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Task {
    #[default]
    Chat,
    /// Working out which action someone means.
    Understand,
    Explain,
    /// Writing code.
    Code,
}

/// Who reads the answer decides which rules stand in front of a question.
///
/// What a person reads gets the guardrails, all of them and before anything
/// else. What only the program reads keeps its short rules with the one line
/// that treats people as equals. A pick from a list is read by nobody and stays
/// as short as it is.
fn with_the_rules(
    task: Task,
    for_the_program: bool,
    mut messages: Vec<LlmChatMessage>,
) -> Vec<LlmChatMessage> {
    if task == Task::Understand {
        return messages;
    }
    if !for_the_program {
        return guarded(messages);
    }
    if messages.iter().any(|m| m.content.contains(equals())) {
        return messages;
    }
    match messages.iter_mut().find(|m| m.role == "system") {
        Some(first) => {
            let rules = first.content.trim_end().to_string();
            first.content = [&rules, equals()].join("\n");
        }
        None => messages.insert(0, LlmChatMessage::new("system", equals())),
    }
    messages
}

/// What of theirs goes along with a question. There is no default: whoever
/// asks a model has to say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Carries {
    /// Nothing but what they just wrote, and words of ours.
    OnlyTheirWords,
    /// This as well, in plain words. It goes out after a yes.
    Theirs(Vec<Personal>),
    /// More of theirs, for a step that is too small to ask about. It is
    /// answered on this computer or not at all, unless they share such things.
    StaysHere(&'static str),
}

impl Carries {
    pub fn these(items: Vec<Personal>) -> Self {
        match items.is_empty() {
            true => Self::OnlyTheirWords,
            false => Self::Theirs(items),
        }
    }

    pub fn personal(&self) -> Vec<Personal> {
        match self {
            Self::OnlyTheirWords => Vec::new(),
            Self::Theirs(items) => items.clone(),
            Self::StaysHere(what) => vec![Personal((*what).to_string())],
        }
    }
}

/// A question for a model.
#[derive(Debug, Clone)]
pub struct Question {
    pub task: Task,
    pub messages: Vec<LlmChatMessage>,
    pub carries: Carries,
    pub schema: Option<Value>,
    pub max_tokens: Option<u32>,
    /// The same question without what is theirs, for the cloud.
    pub out: Option<Vec<LlmChatMessage>>,
    /// What it is about, for a model that can see: a JPEG file as base64.
    pub pictures: Vec<String>,
    /// One line for the program to read, the same one each time.
    pub one_line: bool,
    /// Skills that may be called before it answers.
    pub tools: Vec<Tool>,
    /// Words alone aren't taken this time.
    pub must_call: bool,
    /// The first words of the answer, for a model on this computer.
    pub begins: String,
    /// The answer ends before this, for a model on this computer.
    pub stops_at: Vec<String>,
}

impl Question {
    pub fn with(carries: Carries) -> Self {
        Self {
            task: Task::default(),
            messages: Vec::new(),
            carries,
            schema: None,
            max_tokens: None,
            out: None,
            pictures: Vec::new(),
            one_line: false,
            tools: Vec::new(),
            must_call: false,
            begins: String::new(),
            stops_at: Vec::new(),
        }
    }

    /// Read by the program, so there is one right way to say it.
    fn is_for_the_program(&self) -> bool {
        self.schema.is_some() || self.one_line
    }

    /// These messages with the rules in front that belong to this question.
    fn with_its_rules(&self, messages: &[LlmChatMessage]) -> Vec<LlmChatMessage> {
        with_the_rules(self.task, self.is_for_the_program(), messages.to_vec())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub source: Source,
    pub took_ms: u64,
    /// Skills that it wants called before it goes on.
    pub calls: Vec<ToolCall>,
    /// This turn as the service wrote it, to hand back with what came out.
    pub as_it_came: Vec<Value>,
}

/// What is wrong with the program that runs the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Nothing answers.
    Gone,
    /// It took the question and never came back.
    Stuck,
}

/// Why the model here gave no answer although it runs, for the way out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beyond {
    /// More to read than fits in one go.
    TooLong,
    /// It needs more memory than is free.
    NoMemory,
    /// It ran out of time.
    TooSlow,
}

/// What a piece of text costs a model at the most, in its own small pieces.
/// Counting too many only leaves some room free. Counting too few loses the
/// answer.
pub(super) fn weighs(text: &str) -> usize {
    let mut all = 0;
    let mut word = 0;
    for c in text.chars() {
        match c {
            c if c.is_ascii_alphabetic() => word += 1,
            // Words with ü or ж in them take about twice as much.
            c if c.is_alphabetic() && c < '\u{530}' => word += 2,
            // A space belongs to the word after it. A digit or a sign stands
            // alone, and so does each letter of the other alphabets.
            c => {
                all += usize::div_ceil(word, 5) + usize::from(c != ' ');
                word = 0;
            }
        }
    }
    all + usize::div_ceil(word, 5)
}

/// What the marks around each message cost.
const AROUND: usize = 8;

/// Take from the longest message what doesn't fit into `room`. The end of it
/// stays, because the question stands there, and so does the beginning.
fn made_to_fit(messages: &mut [LlmChatMessage], room: usize) -> bool {
    let mut cut = false;
    for _ in 0..12 {
        let each: Vec<usize> = messages.iter().map(|m| weighs(&m.content)).collect();
        let over = (each.iter().sum::<usize>() + AROUND * each.len()).saturating_sub(room);
        let Some(longest) = (0..each.len())
            .max_by_key(|at| each[*at])
            .filter(|_| over > 0)
        else {
            return cut;
        };
        cut = true;
        let text = &mut messages[longest].content;
        let long = text.chars().count();
        let share = over as f64 / each[longest].max(1) as f64;
        let gone = ((long as f64 * share).ceil() as usize + 40).min(long);
        let tail = 700.min((long - gone) / 2);
        let head = long - gone - tail;
        let begins: String = text.chars().take(head).collect();
        let ends: String = text.chars().skip(long - tail).collect();
        *text = format!("{begins}\n[...]\n{ends}");
    }
    cut
}

/// Why it didn't come back by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StillDown {
    /// It belongs to the whole computer, so starting it takes a password.
    NeedsPassword(Trouble),
    /// There is none here yet.
    Missing,
    Failed(String),
}

impl std::fmt::Display for StillDown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StillDown::NeedsPassword(Trouble::Gone) => f.write_str(t!("brain.isnt_running")),
            StillDown::NeedsPassword(Trouble::Stuck) => f.write_str(t!("brain.is_stuck")),
            StillDown::Missing => f.write_str(t!("brain.no_model_yet")),
            StillDown::Failed(why) => f.write_str(&t!("brain.starting_it_didnt_work", why = why)),
        }
    }
}

#[derive(Debug)]
pub enum NoAnswer {
    /// The user has to agree before this goes to the cloud.
    NeedsConsent(Vec<Personal>),
    /// No model could answer; the text says why and what would help.
    Unavailable(String),
}

pub(super) type Waker = Box<dyn Fn(Trouble) -> Result<(), StillDown> + Send + Sync>;

pub struct Brain {
    pub local: Option<Arc<dyn LlmClient>>,
    pub cloud: Option<Arc<dyn CloudModel>>,
    pub gate: Gate,
    pub mode: AiMode,
    /// This chat is private. The model here answers, and every question to
    /// the cloud needs a yes of its own.
    pub private: bool,
    /// They want this one from the cloud, whatever is set.
    pub(super) cloud_this_time: bool,
    /// Who answered last, for the label under a reply.
    pub answered: Option<Source>,
    /// Gets the program that runs the model going again.
    pub(super) waker: Option<Waker>,
    /// Whether that program still answers at all, asked in a moment.
    pub(super) is_stuck: Option<Box<dyn Fn() -> bool + Send + Sync>>,
    /// Why it couldn't, for what I offer to do about it.
    pub(super) still_down: Mutex<Option<StillDown>>,
    /// Why it had no answer although it runs.
    pub(super) beyond: Mutex<Option<Beyond>>,
    /// What went wrong in the words of whoever said it, for the log.
    pub(super) said_wrong: Mutex<Option<String>>,
    pub(super) share_personal: bool,
    /// How long the model here thinks, and whether it does so for this one
    /// question because they asked for it.
    pub(super) thinking: Thinking,
    pub(super) thinks_this_time: bool,
    /// They chose the cloud, and want a question each time all the same.
    pub(super) asks_first: bool,
    /// And to that question they said yes, for this answer.
    pub(super) said_yes: bool,
    /// They said no to the cloud for this one, so the model here does it.
    pub(super) here_this_time: bool,
    /// Whether the model here may go on where the cloud can't.
    pub(super) takes_over: bool,
    /// The cloud couldn't answer. Until then the model here does, and after
    /// that the cloud is asked again, without anybody doing something for it.
    out: Option<Out>,
    /// Why the model here didn't answer the last question, when it was asked.
    pub(super) why_not_here: Option<String>,
    /// The last answer from the cloud was to a question with nothing of theirs
    /// in it but their words.
    pub(super) nothing_went_along: bool,
    context_tokens: u32,
    max_answer_tokens: u32,
    pub models: LocalSettings,
    /// Answers to questions about unchanged evidence, so asking twice is free.
    remembered: HashMap<[u8; 32], Answer>,
    /// What was read since somebody took this, round by round.
    rounds: Mutex<Vec<Round>>,
}

/// The time that the cloud can't answer.
struct Out {
    /// In a few words, for the person.
    why: String,
    wait: Duration,
    /// Before this moment the model here answers. A moment that has passed
    /// means that nobody took over.
    until: Instant,
    told: bool,
    /// Whether asking it the same in another way is no use.
    for_sure: bool,
}

impl Brain {
    pub fn new(settings: &Settings, gate: Gate) -> Self {
        Self {
            local: None,
            cloud: None,
            gate,
            mode: settings.ai.mode,
            private: false,
            cloud_this_time: false,
            answered: None,
            waker: None,
            is_stuck: None,
            still_down: Mutex::default(),
            beyond: Mutex::default(),
            said_wrong: Mutex::default(),
            share_personal: settings.cloud.share_personal_context,
            thinking: settings.ai.thinking,
            thinks_this_time: false,
            asks_first: settings.cloud.ask_first,
            said_yes: false,
            here_this_time: false,
            takes_over: settings.cloud.local_takes_over,
            out: None,
            why_not_here: None,
            nothing_went_along: false,
            context_tokens: settings.local.context_tokens,
            max_answer_tokens: settings.ai.max_answer_tokens,
            models: settings.local.clone(),
            remembered: HashMap::new(),
            rounds: Mutex::default(),
        }
    }

    /// The model on this computer for a kind of work.
    pub(super) fn model_for(&self, task: Task) -> &str {
        let special = match task {
            Task::Chat => "",
            Task::Understand => &self.models.understand_model,
            Task::Explain => &self.models.explain_model,
            Task::Code => &self.models.code_model,
        };
        if special.is_empty() {
            &self.models.model
        } else {
            special
        }
    }

    /// What a question of this kind starts with, for the model here to read
    /// ahead of time.
    pub fn opening(&self, task: Task, system: String) -> LlmRequest {
        LlmRequest {
            model: Some(self.model_for(task).to_string()),
            messages: Some(with_the_rules(
                task,
                false,
                vec![LlmChatMessage::new("system", system)],
            )),
            context_tokens: Some(self.context_tokens),
            ..LlmRequest::default()
        }
    }

    /// Whether whatever is known about the user may be in a question. In a
    /// private chat a yes to the cloud is for what was said there, so what else
    /// is known has to stay out, also when it is shared at other times.
    pub fn keeps_it_here(&self) -> bool {
        let stays = self.cloud.is_none() || self.mode == AiMode::Local && !self.cloud_this_time;
        stays || self.share_personal && !self.private
    }

    pub(super) fn has_a_model(&self) -> bool {
        self.asks_the_cloud() || self.local.is_some()
    }

    /// Whether the model here answers the next question, and can call tools on
    /// the way to it.
    pub(super) fn has_tools_here(&self) -> bool {
        if self.thinks_there() || self.asks_the_cloud() {
            return false;
        }
        let local = self.local.as_ref();
        local.is_some_and(|local| local.can_use_tools(self.model_for(Task::Chat)))
    }

    /// Room for the conversation, leaving space for the answer.
    pub fn prompt_budget(&self) -> usize {
        (self.context_tokens.saturating_sub(self.longest_here())) as usize
    }

    /// How much of a chat fits before the question. In the cloud that's a long
    /// one, about fifty pages.
    pub(super) fn chat_budget(&self) -> usize {
        const IN_THE_CLOUD: usize = 32_000;
        match self.asks_the_cloud() {
            true => IN_THE_CLOUD,
            false => self.prompt_budget(),
        }
    }

    /// The model here holds less, and what it says leaves no room for the chat.
    fn longest_here(&self) -> u32 {
        self.max_answer_tokens.min(self.context_tokens / 4)
    }

    /// Whether they chose that the cloud thinks. Then it does all of it, and
    /// the model here none, or nobody could tell who it was that answered. A
    /// private chat is never part of that.
    pub(super) fn thinks_there(&self) -> bool {
        let here_instead = self.here_this_time || self.is_out();
        self.mode == AiMode::Cloud && !self.private && !here_instead
    }

    /// Whether the cloud couldn't answer a moment ago, so that it isn't tried
    /// again just yet.
    pub(super) fn is_out(&self) -> bool {
        self.out
            .as_ref()
            .is_some_and(|out| Instant::now() < out.until)
    }

    /// Why the model here has the word at the moment, to be told once for each
    /// time that this happens.
    pub(super) fn why_here_now(&mut self) -> Option<String> {
        let out = self.out.as_mut().filter(|out| !out.told)?;
        out.told = true;
        Some(out.why.clone())
    }

    /// The model here goes on for a while, when it may and when there is one.
    /// Whoever asked for the cloud by name gets to hear that it can't.
    pub(super) fn takes_over_now(&mut self) -> bool {
        let may = self.takes_over && self.mode == AiMode::Cloud && !self.cloud_this_time;
        let Some(out) = &mut self.out else {
            return false;
        };
        if !may || self.local.is_none() || stopping() {
            return false;
        }
        out.until = Instant::now() + out.wait;
        true
    }

    /// An answer that the model here has begun stays with it to the end. It can
    /// take longer than the cloud is left alone, and halfway nobody changes.
    pub(super) fn stays_here_for_this(&mut self) {
        if let Some(out) = &mut self.out {
            out.until = Instant::now() + out.wait;
        }
    }

    /// Neither of the two can answer. Both reasons are told, and the first one
    /// only once.
    pub(super) fn why_neither(&mut self, here: String) -> String {
        match self.is_out().then(|| self.why_here_now()).flatten() {
            Some(cloud) => t!("tools.neither", cloud = cloud, here = here),
            None => here,
        }
    }

    /// The cloud can't answer, and nobody is here who could go on.
    pub(super) fn needs_one_here(&self) -> bool {
        let may = self.takes_over && self.mode == AiMode::Cloud && !self.cloud_this_time;
        let down = self.still_down.lock().unwrap_or_else(|e| e.into_inner());
        let missing = self.local.is_none() || matches!(*down, Some(StillDown::Missing));
        may && missing && self.out.is_some()
    }

    /// Whether asking it once more in another way is no use: an empty account
    /// stays empty. A service that only doesn't know tools can still answer.
    pub(super) fn its_no_use_to_ask_again(&self) -> bool {
        self.out.as_ref().is_some_and(|out| out.for_sure)
    }

    /// They changed something about the cloud, so it is worth a try at once.
    pub(super) fn tries_the_cloud_again(&mut self) {
        self.out = None;
    }

    /// Whether a no to the cloud leaves somebody who can do it.
    pub(super) fn could_do_it_here(&self) -> bool {
        self.local.is_some() && self.why_not_here.is_none()
    }

    /// They chose the cloud, and it stays out of this chat all the same.
    pub(super) fn stays_out_of_this_chat(&self) -> bool {
        self.mode == AiMode::Cloud && self.private
    }

    /// Whether what a question needs from this computer goes along with it.
    pub(super) fn shares(&self) -> bool {
        match self.thinks_there() {
            true => !self.waits_for_a_yes(),
            false => self.share_personal,
        }
    }

    /// They want to be asked before the cloud sees something from here, and
    /// weren't yet.
    pub(super) fn waits_for_a_yes(&self) -> bool {
        self.asks_first && !self.said_yes
    }

    /// Whether the next question goes to the model in the cloud.
    pub(super) fn asks_the_cloud(&self) -> bool {
        let there = self.cloud_this_time || self.thinks_there();
        there && self.cloud.is_some()
    }

    /// How many letters of these texts whoever answers can read at once.
    /// `usual` is what the model here gets with its usual room, and `beside`
    /// is what the rest of the question may weigh.
    pub(super) fn letters_that_fit(&self, texts: &[&str], usual: usize, beside: usize) -> usize {
        /// About sixty pages, which every model in the cloud can read.
        const IN_THE_CLOUD: usize = 120_000;
        if self.asks_the_cloud() {
            return IN_THE_CLOUD;
        }
        let letters: usize = texts.iter().map(|text| text.chars().count()).sum();
        let weight: usize = texts.iter().map(|text| weighs(text)).sum();
        let room = self.prompt_budget().saturating_sub(beside);
        let fits = letters.max(1) * room / weight.max(1);
        let usual_room = LocalSettings::default().context_tokens as usize;
        fits.min(usual * self.context_tokens as usize / usual_room.max(1))
    }

    /// Everything that was read since the last time, in its order.
    pub(super) fn take_rounds(&self) -> Vec<Round> {
        std::mem::take(&mut self.rounds.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Notes what `who` got to read with `messages`. Nothing is noted when
    /// nothing went out.
    fn note_a_round(
        &self,
        witness: &Witness,
        messages: &Option<Vec<LlmChatMessage>>,
        who: &Source,
    ) {
        let sent = witness.take();
        if sent.parts.is_empty() {
            return;
        }
        let room = matches!(who, Source::Local(_)).then_some(self.context_tokens);
        let messages = messages.as_deref().unwrap_or_default();
        let round = as_a_round(sent, messages, who, room);
        let mut rounds = self.rounds.lock().unwrap_or_else(|e| e.into_inner());
        rounds.push(round);
    }

    /// Get an answer, streaming it to `on_text` as it arrives.
    pub fn ask(
        &mut self,
        question: &Question,
        agreed: bool,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, NoAnswer> {
        let mut pieces = plain_math::InPieces::default();
        let mut readable = |piece: &str| {
            let now = pieces.add(piece);
            if !now.is_empty() {
                on_text(&now);
            }
        };
        let answer = self.ask_someone(question, agreed, &mut readable)?;
        self.answered = Some(answer.source.clone());
        Ok(answer)
    }

    fn ask_someone(
        &mut self,
        question: &Question,
        agreed: bool,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, NoAnswer> {
        let started = Instant::now();
        self.why_not_here = None;
        let request = LlmRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            messages: Some(question.with_its_rules(&question.messages)),
            max_tokens: Some(question.max_tokens.unwrap_or(self.max_answer_tokens)),
            temperature: Some(match () {
                () if question.is_for_the_program() => 0.0,
                () => 0.3,
            }),
            stop_sequences: match question.one_line {
                true => vec!["\n".to_string()],
                false => Vec::new(),
            },
            response_schema: question.schema.clone(),
            context_tokens: Some(self.context_tokens),
            quick: question.task == Task::Understand,
            thinks: self.thinking == Thinking::High || self.thinks_this_time,
            pictures: question.pictures.clone(),
            tools: question.tools.clone(),
            must_call: question.must_call,
            witness: Some(Witness::default()),
            ..LlmRequest::default()
        };
        let witness = request.witness.clone().unwrap_or_default();

        let stays = matches!(question.carries, Carries::StaysHere(_)) && !self.shares();
        let personal = question.carries.personal();
        let mut why_not_local = None;
        // In a private chat a yes was for the cloud, after this one couldn't.
        if stays && self.thinks_there() {
            return Err(NoAnswer::NeedsConsent(personal));
        }
        let here_first = match self.private {
            _ if stays || self.here_this_time => true,
            _ if self.cloud_this_time => false,
            _ if self.is_out() => true,
            true => !agreed || self.cloud.is_none(),
            false => self.mode != AiMode::Cloud,
        };
        if here_first {
            let here = LlmRequest {
                model: Some(self.model_for(question.task).to_string()),
                ..request.clone()
            };
            let source = Source::Local(self.model_for(question.task).to_string());
            let answer = self.ask_local(here, on_text);
            self.note_a_round(&witness, &request.messages, &source);
            match answer {
                Ok(answer) => {
                    let as_is = question.is_for_the_program();
                    return Ok(Answer {
                        text: match as_is {
                            true => answer.text,
                            false => shown(&answer.text),
                        },
                        source: Source::Local(answer.model_used),
                        took_ms: started.elapsed().as_millis() as u64,
                        calls: answer.calls,
                        as_it_came: answer.as_it_came,
                    });
                }
                // Whoever says stop wants no other one to go on with it.
                Err(reason)
                    if self.mode == AiMode::Local
                        || stays
                        || self.here_this_time
                        || self.is_out()
                        || stopping() =>
                {
                    return Err(NoAnswer::Unavailable(reason))
                }
                Err(reason) => why_not_local = Some(reason),
            }
        }

        self.why_not_here.clone_from(&why_not_local);
        let Some(cloud) = self.cloud.clone() else {
            return Err(NoAnswer::Unavailable(why_not_local.unwrap_or_else(|| {
                t!("brain.the_cloud_isnt_set_up_yet").to_string()
            })));
        };
        if self.private && !agreed {
            let mut items = vec![Personal("what you said in this private chat".into())];
            items.extend(personal);
            return Err(NoAnswer::NeedsConsent(items));
        }
        let agreed = agreed || self.shares();
        let mut request = LlmRequest {
            messages: match &question.out {
                Some(out) if !self.keeps_it_here() => Some(question.with_its_rules(out)),
                _ => request.messages.clone(),
            },
            ..request
        };
        // How the model here wrote it means nothing to another one.
        for message in request.messages.iter_mut().flatten() {
            message.as_it_came.retain(Value::is_object);
        }
        let messages = request.messages.clone();
        let source = Source::Cloud(cloud.model().to_string());
        let answer = self.gate.send(&cloud, request, &personal, agreed, on_text);
        self.note_a_round(&witness, &messages, &source);
        match answer {
            Ok(answer) => {
                self.nothing_went_along = personal.is_empty();
                // It's back, and the next time is a new one.
                self.out = None;
                Ok(Answer {
                    text: shown(answer.text.trim()),
                    source: Source::Cloud(cloud.model().to_string()),
                    took_ms: started.elapsed().as_millis() as u64,
                    calls: answer.calls,
                    as_it_came: answer.as_it_came,
                })
            }
            Err(Refused::NeedsConsent(items)) => Err(NoAnswer::NeedsConsent(items)),
            Err(Refused::Failed(error)) => {
                self.note_that_it_is_out(&error);
                // With tools there is more to hand over than one question, so
                // whoever goes through the steps does that.
                if question.tools.is_empty() && self.takes_over_now() {
                    return self.ask_someone(question, agreed, on_text);
                }
                Err(NoAnswer::Unavailable(t!(
                    "brain.the_cloud_model_didnt_answer",
                    error = error
                )))
            }
        }
    }

    /// How long the cloud is left alone depends on what's wrong. A line that is
    /// down can be back in a minute, and money doesn't come by itself.
    fn note_that_it_is_out(&mut self, error: &LlmError) {
        use crate::core::tts::openai_backend::Trouble as Of;
        let (why, seconds) = match error {
            LlmError::Service(Of::NoBalance) => (t!("brain.out_no_money"), 600),
            LlmError::Service(Of::WrongKey) => (t!("brain.out_wrong_key"), 600),
            LlmError::Service(Of::NotAllowed) => (t!("brain.out_not_allowed"), 600),
            LlmError::Service(_) => (t!("brain.out_too_much"), 60),
            LlmError::Timeout(_) => (t!("brain.out_too_slow"), 60),
            LlmError::Transport(_) => (t!("brain.out_no_net"), 30),
            _ => (t!("brain.out_not_working"), 60),
        };
        let told = self
            .out
            .as_ref()
            .is_some_and(|out| out.told && out.why == why);
        let for_sure = matches!(
            error,
            LlmError::Service(Of::NoBalance | Of::WrongKey | Of::NotAllowed)
                | LlmError::Timeout(_)
                | LlmError::Transport(_)
        );
        self.out = Some(Out {
            why: why.to_string(),
            wait: Duration::from_secs(seconds),
            until: Instant::now(),
            told,
            for_sure,
        });
    }

    /// Like [`ask`](Self::ask), reusing the answer to an identical question.
    pub fn ask_once(
        &mut self,
        question: &Question,
        agreed: bool,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, NoAnswer> {
        let mut hash = blake3::Hasher::new();
        hash.update(self.mode.to_string().as_bytes());
        for picture in &question.pictures {
            hash.update(picture.as_bytes());
        }
        for message in &question.messages {
            hash.update(message.role.as_bytes());
            hash.update(&[0]);
            hash.update(message.content.as_bytes());
            hash.update(&[0]);
        }
        let key = *hash.finalize().as_bytes();
        if let Some(answer) = self.remembered.get(&key) {
            on_text(&answer.text);
            self.answered = Some(answer.source.clone());
            return Ok(Answer {
                took_ms: 0,
                ..answer.clone()
            });
        }
        let answer = self.ask(question, agreed, on_text)?;
        if self.remembered.len() >= 64 {
            self.remembered.clear();
        }
        self.remembered.insert(key, answer.clone());
        Ok(answer)
    }

    /// Drop the answers kept for asking twice.
    pub fn forget_answers(&mut self) {
        self.remembered.clear();
    }

    /// Whether whoever would answer now can look at a picture. The cloud can.
    pub fn can_see(&self) -> bool {
        if self.thinks_there() || self.cloud_this_time {
            return self.cloud.is_some();
        }
        let local = self.local.as_ref();
        local.is_some_and(|local| local.can_see(self.model_for(Task::Chat)))
    }

    /// Ask the model on this computer and nobody else. When the cloud thinks
    /// there is nobody here to ask.
    pub fn ask_here(&self, question: &Question) -> Option<String> {
        let request = LlmRequest {
            model: Some(self.model_for(question.task).to_string()),
            messages: Some(match question.tools.is_empty() {
                true => question.messages.clone(),
                // Then it has to begin letter by letter like every question.
                false => question.with_its_rules(&question.messages),
            }),
            max_tokens: Some(question.max_tokens.unwrap_or(self.max_answer_tokens)),
            temperature: Some(0.0),
            response_schema: question.schema.clone(),
            context_tokens: Some(self.context_tokens),
            tools: question.tools.clone(),
            begins: question.begins.clone(),
            stop_sequences: question.stops_at.clone(),
            witness: Some(Witness::default()),
            ..LlmRequest::default()
        };
        let witness = request.witness.clone().unwrap_or_default();
        let messages = request.messages.clone();
        let source = Source::Local(self.model_for(question.task).to_string());
        let answer = self.ask_local(request, &mut |_| {});
        self.note_a_round(&witness, &messages, &source);
        answer.ok().map(|answer| answer.text)
    }

    /// The same for the cloud, when nobody asked for an answer. It is nobody
    /// else's turn if that one can't, and nothing of it shows.
    pub(super) fn ask_there_quietly(&mut self, question: &Question) -> Option<String> {
        let before = self.answered.take();
        let answer = self.ask(question, false, &mut |_| {});
        self.answered = before;
        let answer = answer.ok()?;
        matches!(answer.source, Source::Cloud(_)).then_some(answer.text)
    }

    /// One line from the model here, freely, to see whether it says the same
    /// twice.
    pub fn try_out(&self, ask: &str) -> Option<String> {
        self.one_line(ask, 26, 1.0)
    }

    /// A short answer from the model here to a question that needs nothing
    /// else: no rules, no chat and nothing about this computer.
    pub fn in_short(&self, ask: &str) -> Option<String> {
        self.one_line(ask, 80, 0.0)
    }

    fn one_line(&self, ask: &str, max_tokens: u32, temperature: f32) -> Option<String> {
        let request = LlmRequest {
            model: Some(self.model_for(Task::Chat).to_string()),
            messages: Some(vec![LlmChatMessage::new("user", ask)]),
            max_tokens: Some(max_tokens),
            temperature: Some(temperature),
            context_tokens: Some(self.context_tokens),
            ..LlmRequest::default()
        };
        if self.thinks_there() {
            let cloud = self.cloud.as_ref()?;
            let answer = self.gate.send(cloud, request, &[], true, &mut |_| {});
            return Some(answer.ok()?.text.trim().to_string());
        }
        self.ask_local(request, &mut |_| {})
            .ok()
            .map(|answer| answer.text)
    }

    /// The model here can't do this one. What it said itself is for the log,
    /// and a person gets the reason.
    fn beyond_it(&self, why: Beyond, raw: &LlmError) -> String {
        *self.beyond.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
        match why {
            Beyond::TooLong => t!("brain.too_long").to_string(),
            Beyond::NoMemory => match memory_in(&raw.to_string()) {
                Some((needs, free)) => t!("brain.no_memory_for_it", needs = needs, free = free),
                None => t!("brain.no_memory").to_string(),
            },
            Beyond::TooSlow => t!("brain.the_model_took_too_long_a").to_string(),
        }
    }

    /// So much is read at once from now on.
    pub(super) fn reads(&mut self, tokens: u32) {
        self.context_tokens = tokens;
        self.models.context_tokens = tokens;
        self.forget_answers();
    }

    /// Whether the model still answers with that much room.
    pub(super) fn try_room(&self, tokens: u32) -> Result<(), String> {
        let request = LlmRequest {
            model: Some(self.model_for(Task::Chat).to_string()),
            messages: Some(vec![LlmChatMessage::new("user", "Hi")]),
            max_tokens: Some(1),
            context_tokens: Some(tokens),
            ..LlmRequest::default()
        };
        self.ask_the_one_here(request, &mut |_| {}).map(|_| ())
    }

    fn ask_local(
        &self,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, String> {
        // Whoever asks it: the cloud thinks, and that means all of it.
        if self.thinks_there() {
            return Err(t!("brain.the_cloud_thinks").to_string());
        }
        self.ask_the_one_here(request, on_text)
    }

    fn ask_the_one_here(
        &self,
        mut request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, String> {
        let Some(local) = &self.local else {
            return Err(t!("brain.theres_no_model_on_this_computer").to_string());
        };
        *self.beyond.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if request.max_tokens == Some(self.max_answer_tokens) {
            request.max_tokens = Some(self.longest_here());
        }
        // A little stays free, because this only estimates.
        let answer = request.max_tokens.unwrap_or(self.max_answer_tokens) as usize;
        let room = (self.context_tokens as usize).saturating_sub(answer + 32);
        // A chat with tools was made to fit already, and its beginning has to
        // stay as it is.
        if let Some(messages) = request
            .messages
            .as_mut()
            .filter(|_| request.tools.is_empty())
        {
            made_to_fit(messages, room);
        }
        let model = request.model.clone().unwrap_or_default();
        // Waiting for the question to run out would take minutes.
        let stuck = self.is_stuck.as_ref().is_some_and(|is_stuck| is_stuck());
        let mut answer = match stuck {
            true => Err(LlmError::Timeout("no sign of life".into())),
            false => local.stream(request.clone(), on_text),
        };
        if let (Err(raw), Some(messages)) = (&answer, &mut request.messages) {
            if beyond(raw) == Some(Beyond::TooLong) {
                let now: usize = messages.iter().map(|m| weighs(&m.content) + AROUND).sum();
                match request.tools.is_empty() {
                    true => made_to_fit(messages, now.min(room) * 3 / 5),
                    false => made_to_fit(&mut messages[1..], room * 2 / 5),
                };
                answer = local.stream(request.clone(), on_text);
            }
        }
        if stopping() {
            return Err(t!("brain.i_stopped_there").to_string());
        }
        if let Err(raw) = &answer {
            *self.said_wrong.lock().unwrap_or_else(|e| e.into_inner()) = Some(raw.to_string());
        }
        let trouble = match &answer {
            Err(LlmError::Transport(_)) => Some(Trouble::Gone),
            Err(LlmError::Timeout(_)) => Some(Trouble::Stuck),
            _ => None,
        };
        if let (Some(trouble), Some(wake)) = (trouble, &self.waker) {
            match wake(trouble) {
                // Once. What stops twice in a row has a reason to.
                Ok(()) if trouble == Trouble::Gone || stuck => {
                    answer = local.stream(request, on_text)
                }
                Ok(()) => return Err(t!("brain.my_language_model_got_stuck_so").into()),
                Err(why) => {
                    let says = why.to_string();
                    *self.still_down.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
                    return Err(says);
                }
            }
        }
        match answer {
            Ok(answer) if !answer.text.trim().is_empty() || !answer.calls.is_empty() => {
                Ok(LlmResponse {
                    text: answer.text.trim().to_string(),
                    ..answer
                })
            }
            Ok(_) => Err(t!("brain.the_model_came_back_with_nothing").to_string()),
            Err(LlmError::Transport(_)) => {
                Err(t!("brain.my_language_model_isnt_running_so").into())
            }
            Err(LlmError::Model(reason)) if reason.contains("not found") => Err(t!(
                "brain.the_model_isnt_installed_yet_running",
                model = model
            )),
            Err(raw) => Err(match beyond(&raw) {
                Some(why) => self.beyond_it(why, &raw),
                None => t!("brain.the_model_had_a_problem").to_string(),
            }),
        }
    }
}

/// Which of the known reasons it is, from what the program that runs the model
/// said.
fn beyond(raw: &LlmError) -> Option<Beyond> {
    if matches!(raw, LlmError::Timeout(_)) {
        return Some(Beyond::TooSlow);
    }
    let said = raw.to_string().to_lowercase();
    let has = |any: &[&str]| any.iter().any(|one| said.contains(one));
    if has(&["context length", "context window", "context size"]) {
        return Some(Beyond::TooLong);
    }
    // The system stops a program like that when memory runs out.
    let killed = [
        "signal: killed",
        "system memory",
        "out of memory",
        "unable to allocate",
    ];
    has(&killed).then_some(Beyond::NoMemory)
}

/// "requires more system memory (5.5 GiB) than is available (3.2 GiB)".
fn memory_in(said: &str) -> Option<(String, String)> {
    let mut found = said
        .split('(')
        .skip(1)
        .filter_map(|part| part.split_once(')').map(|(inside, _)| inside))
        .filter(|inside| inside.ends_with("iB") && inside.starts_with(|c: char| c.is_ascii_digit()))
        .map(|size| size.replace("iB", "B"));
    Some((found.next()?, found.next()?))
}

/// What a model says, as it can be shown here: formulas as one types them, and
/// no marks that would only stand there.
fn shown(text: &str) -> String {
    without_marks(&plain_math::readable(text))
}

/// Small models mark words with `, * and ** and lines with #, although nothing
/// here shows those as anything else. A block of code keeps its marks, and so
/// does what a star means something in: "*.txt", "5*3", "SELECT *".
fn without_marks(text: &str) -> String {
    let mut code = false;
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let fence = line.trim_start().starts_with("```");
        code ^= fence;
        if code || fence {
            lines.push(line.to_string());
            continue;
        }
        let bare = line.trim_start();
        let space = &line[..line.len() - bare.len()];
        let sharps = bare.len() - bare.trim_start_matches('#').len();
        let bare = match &bare[sharps..] {
            title if (1..=6).contains(&sharps) && title.starts_with(' ') => title.trim_start(),
            _ => bare,
        };
        let line = match bare.strip_prefix("* ") {
            Some(item) => format!("{space}- {item}"),
            None => format!("{space}{bare}"),
        };
        lines.push(without_stars(&line.replace("**", "").replace('`', "")));
    }
    lines.join("\n")
}

/// "In *Season 4* there are": a star right before a word and one right after.
fn without_stars(line: &str) -> String {
    let letters: Vec<char> = line.chars().collect();
    let at = |place: Option<usize>| place.and_then(|p| letters.get(p)).copied();
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let begins = |i: usize| {
        let after = at(Some(i + 1));
        !word(at(i.checked_sub(1)))
            && after.is_some_and(|c| c.is_alphanumeric() || "\"'\u{201c}(".contains(c))
    };
    let ends = |i: usize| {
        let before = at(i.checked_sub(1));
        !word(at(Some(i + 1)))
            && before.is_some_and(|c| c.is_alphanumeric() || "\"'\u{201d}).!?,".contains(c))
    };
    let mut gone = vec![false; letters.len()];
    let mut open: Option<usize> = None;
    for i in (0..letters.len()).filter(|i| letters[*i] == '*') {
        match open {
            Some(first) if ends(i) => {
                (gone[first], gone[i]) = (true, true);
                open = None;
            }
            _ if begins(i) => open = Some(i),
            _ => {}
        }
    }
    let kept = letters.iter().zip(&gone).filter(|(_, gone)| !**gone);
    kept.map(|(c, _)| c).collect()
}

/// The JSON object in an answer. Small models like to wrap it in a code block
/// or a sentence, whatever they were told.
pub fn json_in(text: &str) -> serde_json::Value {
    let object = text
        .find('{')
        .zip(text.rfind('}'))
        .filter(|(start, end)| start < end)
        .map_or(text, |(start, end)| &text[start..=end]);
    serde_json::from_str(object).unwrap_or_default()
}

#[cfg(test)]
mod more_than_it_can {
    use super::tests::{brain, question, FakeModel};
    use super::*;

    /// What the 4B model really counted for each of these.
    #[test]
    fn a_text_never_weighs_less_than_it_does() {
        let table = "Date\tOpen\tHigh\tLow\tClose\tVolume\n\
                     2026-12-21\t412.18\t418.90\t410.02\t417.33\t18,220,113\n\
                     2026-12-22\t417.50\t421.75\t415.11\t420.08\t16,904,552\n";
        let german = "Größere Überraschungen gab es für die Bürgermeisterin während der \
                      außerordentlichen Sitzung am späten Nachmittag nicht.\n";
        let japanese = "市議会は月曜日、通りの再建計画を承認したと当局者が述べた。\n";
        for (text, real) in [(table, 111), (german, 28), (japanese, 18)] {
            let mine = weighs(text);
            assert!(
                (real..=real * 5 / 2).contains(&mine),
                "{text}: {mine}, {real}"
            );
        }
    }

    #[test]
    fn what_is_too_long_loses_its_middle_and_keeps_the_question() {
        let long = format!(
            "Begin. {}What was the total?",
            "1,240.50 paid\n".repeat(900)
        );
        let mut messages = vec![
            LlmChatMessage::new("system", "Read."),
            LlmChatMessage::new("user", long),
        ];
        assert!(made_to_fit(&mut messages, 3000));
        let text = &messages[1].content;
        assert!(text.starts_with("Begin.") && text.ends_with("What was the total?"));
        let all: usize = messages.iter().map(|m| weighs(&m.content) + AROUND).sum();
        assert!((2000..=3000).contains(&all), "{all}");
        assert!(!made_to_fit(&mut messages, 3000));
    }

    #[test]
    fn too_long_is_tried_once_more_with_less() {
        let said = "prompt is longer than the context length currently set";
        let local = FakeModel::saying(&["It's about a bridge."]);
        let too_long = || Err(LlmError::Model(said.into()));
        local.answers.lock().unwrap().push(too_long());
        let (_dir, mut brain, _) = brain(AiMode::Local, Arc::clone(&local));
        let page = question(&"The bridge opens on Monday. ".repeat(300));
        let answer = brain.ask(&page, false, &mut |_| {}).unwrap();
        assert_eq!(answer.text, "It's about a bridge.");
        let length = |at: usize| {
            let asked = local.asked.lock().unwrap();
            let messages = asked[at].messages.as_ref().unwrap();
            messages.iter().map(|m| m.content.len()).sum::<usize>()
        };
        assert!(length(1) * 3 < length(0) * 2);
        // Twice in a row, and what the program said is for the log alone.
        *local.answers.lock().unwrap() = vec![too_long(), too_long()];
        let Err(NoAnswer::Unavailable(why)) = brain.ask(&page, false, &mut |_| {}) else {
            panic!("there was no answer");
        };
        assert!(!why.contains("context"), "{why}");
        assert_eq!(*brain.beyond.lock().unwrap(), Some(Beyond::TooLong));
        assert!(brain
            .said_wrong
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .contains(said));
    }

    #[test]
    fn too_little_memory_is_told_with_its_numbers() {
        let said = "model requires more system memory (5.5 GiB) than is available (3.2 GiB)";
        let local = FakeModel::saying(&[]);
        local
            .answers
            .lock()
            .unwrap()
            .push(Err(LlmError::Model(said.into())));
        let (_dir, mut brain, _) = brain(AiMode::Local, local);
        let Err(NoAnswer::Unavailable(why)) = brain.ask(&question("hi"), false, &mut |_| {}) else {
            panic!("there was no answer");
        };
        assert!(why.contains("5.5 GB") && why.contains("3.2 GB"), "{why}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::gate::tests::FakeCloud;
    use super::*;
    use crate::core::ai_router::LlmResponse;
    use crate::core::characters::prompt_guardrails::PROMPT_GUARDRAILS;
    use std::sync::Mutex;

    /// Answers from a script and keeps the questions.
    #[derive(Default)]
    pub(crate) struct FakeModel {
        pub(crate) answers: Mutex<Vec<Result<String, LlmError>>>,
        pub(crate) asked: Mutex<Vec<LlmRequest>>,
    }

    impl FakeModel {
        pub(crate) fn saying(answers: &[&str]) -> Arc<Self> {
            let answers = answers.iter().rev().map(|a| Ok(a.to_string())).collect();
            Arc::new(Self {
                answers: Mutex::new(answers),
                asked: Mutex::default(),
            })
        }
    }

    impl LlmClient for FakeModel {
        fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
            self.asked.lock().unwrap().push(request.clone());
            let next = self.answers.lock().unwrap().pop();
            next.unwrap_or(Err(LlmError::Transport("not running".into())))
                .map(|text| LlmResponse {
                    calls: Vec::new(),
                    as_it_came: Vec::new(),
                    request_id: request.request_id,
                    conversation_id: request.conversation_id,
                    model_used: "small-model".into(),
                    text,
                    total_duration_ms: None,
                    load_duration_ms: None,
                    eval_duration_ms: None,
                    eval_count: None,
                })
        }
    }

    /// Every way to a model goes through here. What a person reads begins with
    /// the guardrails, and what only the program reads ends with one line.
    #[test]
    fn the_guardrails_come_first_in_all_that_a_person_reads() {
        for task in [Task::Chat, Task::Explain, Task::Code] {
            let own = LlmChatMessage::new("system", "Sum\n");
            for asked in [vec![own], vec![LlmChatMessage::new("user", "hi")]] {
                let ruled = with_the_rules(task, false, asked.clone());
                assert!(ruled[0].content.starts_with(PROMPT_GUARDRAILS));
                let short = with_the_rules(task, true, asked);
                assert_eq!(short[0].role, "system");
                assert!(short[0].content.ends_with(equals()));
                assert!(!short[0].content.contains(PROMPT_GUARDRAILS));
                let twice = with_the_rules(task, true, short.clone());
                assert_eq!(twice[0].content, short[0].content);
            }
        }
        let pick = vec![LlmChatMessage::new("system", "Pick")];
        let pick = with_the_rules(Task::Understand, false, pick);
        assert_eq!(pick[0].content, "Pick");
    }

    /// The same words go to the model here and to the cloud, also when what is
    /// theirs is left out for the cloud.
    #[test]
    fn here_and_in_the_cloud_they_are_the_same() {
        let first = |request: &LlmRequest| {
            let messages = request.messages.clone().unwrap_or_default();
            messages
                .first()
                .map(|m| m.content.clone())
                .unwrap_or_default()
        };
        let local = FakeModel::saying(&["Here."]);
        let (_dir, mut here, _) = brain(AiMode::Local, Arc::clone(&local));
        here.ask(&question("hi"), false, &mut |_| {}).unwrap();
        let (_dir, mut there, cloud) = brain(AiMode::Cloud, FakeModel::saying(&[]));
        let without = Question {
            out: Some(vec![
                LlmChatMessage::new("system", "Be brief."),
                LlmChatMessage::new("user", "hi"),
            ]),
            ..question("hi")
        };
        there.ask(&question("hi"), true, &mut |_| {}).unwrap();
        there.ask(&without, true, &mut |_| {}).unwrap();
        let mut all: Vec<String> = local.asked.lock().unwrap().iter().map(first).collect();
        all.extend(cloud.got.lock().unwrap().iter().map(first));
        assert_eq!(all.len(), 3);
        for begins in all {
            assert!(begins.starts_with(PROMPT_GUARDRAILS), "{begins}");
        }
    }

    #[test]
    fn a_model_that_stopped_is_started_again_and_answers() {
        let local = FakeModel::saying(&["Here I am."]);
        local
            .answers
            .lock()
            .unwrap()
            .push(Err(LlmError::Transport("refused".into())));
        let (_dir, mut brain, _) = brain(AiMode::Local, Arc::clone(&local));
        let woken = Arc::new(Mutex::new(0));
        let count = Arc::clone(&woken);
        brain.waker = Some(Box::new(move |trouble| {
            assert_eq!(trouble, Trouble::Gone);
            *count.lock().unwrap() += 1;
            Ok(())
        }));
        let answer = brain
            .ask(&Question::with(Carries::OnlyTheirWords), false, &mut |_| {})
            .unwrap();
        assert_eq!(answer.text, "Here I am.");
        assert_eq!(*woken.lock().unwrap(), 1);
        // Down again at once: said, and not tried for ever.
        assert!(brain
            .ask(&Question::with(Carries::OnlyTheirWords), false, &mut |_| {})
            .is_err());
        assert_eq!(*woken.lock().unwrap(), 2);
    }

    #[test]
    fn a_stuck_model_is_restarted_before_the_question_waits_on_it() {
        let (_dir, mut brain, _) = brain(AiMode::Local, FakeModel::saying(&["Here I am."]));
        let stuck = Arc::new(Mutex::new(true));
        let (seen, woken) = (Arc::clone(&stuck), Arc::clone(&stuck));
        brain.is_stuck = Some(Box::new(move || *seen.lock().unwrap()));
        brain.waker = Some(Box::new(move |trouble| {
            assert_eq!(trouble, Trouble::Stuck);
            *woken.lock().unwrap() = false;
            Ok(())
        }));
        let answer = brain
            .ask(&Question::with(Carries::OnlyTheirWords), false, &mut |_| {})
            .unwrap();
        assert_eq!(answer.text, "Here I am.");
        assert!(!*stuck.lock().unwrap());
    }

    pub(super) fn brain(
        mode: AiMode,
        local: Arc<FakeModel>,
    ) -> (tempfile::TempDir, Brain, Arc<FakeCloud>) {
        let dir = tempfile::tempdir().unwrap();
        let cloud = Arc::new(FakeCloud::default());
        let mut brain = Brain::new(
            &Settings::default(),
            Gate::at(dir.path().join("cloud.jsonl")),
        );
        brain.mode = mode;
        brain.local = Some(local);
        brain.cloud = Some(cloud.clone());
        (dir, brain, cloud)
    }

    pub(super) fn question(text: &str) -> Question {
        Question {
            messages: vec![LlmChatMessage::new("user", text)],
            ..Question::with(Carries::OnlyTheirWords)
        }
    }

    #[test]
    fn local_mode_never_touches_the_cloud() {
        let (_dir, mut brain, cloud) = brain(AiMode::Local, FakeModel::saying(&["hi"]));
        let answer = brain.ask(&question("hello"), true, &mut |_| {}).unwrap();
        assert_eq!(answer.source, Source::Local("small-model".into()));
        // Even when the local model stops answering.
        assert!(matches!(
            brain.ask(&question("hello"), true, &mut |_| {}),
            Err(NoAnswer::Unavailable(_))
        ));
        assert!(cloud.got.lock().unwrap().is_empty());
    }

    #[test]
    fn each_kind_of_work_can_have_its_own_model() {
        let model = FakeModel::saying(&["a", "b"]);
        let (_dir, mut brain, _) = brain(AiMode::Local, model.clone());
        brain.models.code_model = "coder".into();
        let mut code = question("write");
        code.task = Task::Code;
        brain.ask(&code, false, &mut |_| {}).unwrap();
        brain.ask(&question("chat"), false, &mut |_| {}).unwrap();
        let asked = model.asked.lock().unwrap();
        assert_eq!(asked[0].model.as_deref(), Some("coder"));
        assert_eq!(asked[1].model.as_deref(), Some("qwen3.5:4b"));
    }

    #[test]
    fn auto_mode_uses_the_cloud_only_when_local_fails() {
        let (_dir, mut brain, cloud) = brain(AiMode::Auto, FakeModel::saying(&["hi"]));
        brain.ask(&question("one"), false, &mut |_| {}).unwrap();
        assert!(cloud.got.lock().unwrap().is_empty());
        let answer = brain.ask(&question("two"), false, &mut |_| {}).unwrap();
        assert_eq!(answer.source, Source::Cloud("big-model".into()));

        let mut private = question("three");
        private.carries = Carries::Theirs(vec![Personal("a file".into())]);
        assert!(matches!(
            brain.ask(&private, false, &mut |_| {}),
            Err(NoAnswer::NeedsConsent(_))
        ));
    }

    #[test]
    fn the_same_question_is_answered_once() {
        let model = FakeModel::saying(&["first", "second"]);
        let (_dir, mut brain, _) = brain(AiMode::Local, model.clone());
        let ask = |brain: &mut Brain, q: &str| {
            brain
                .ask_once(&question(q), false, &mut |_| {})
                .unwrap()
                .text
        };
        assert_eq!(ask(&mut brain, "a"), "first");
        assert_eq!(ask(&mut brain, "a"), "first");
        assert_eq!(ask(&mut brain, "b"), "second");
        assert_eq!(model.asked.lock().unwrap().len(), 2);
    }

    /// It can't, so the one here does. After a while it is asked again, and
    /// when it answers, the next time that it can't is told again.
    #[test]
    fn the_one_here_goes_on_until_the_cloud_is_back() {
        let here = FakeModel::saying(&["one", "two"]);
        let (_dir, mut brain, cloud) = brain(AiMode::Cloud, here);
        let gone = Some("no route".to_string());
        *cloud.gone.lock().unwrap() = gone.clone();
        let local = Source::Local("small-model".into());
        let ask = |brain: &mut Brain| brain.ask(&question("hello"), false, &mut |_| {});
        assert_eq!(ask(&mut brain).unwrap().source, local);
        assert!(brain.why_here_now().is_some());
        assert!(brain.why_here_now().is_none(), "said once");
        // Not tried at every question: each try is a wait.
        assert_eq!(ask(&mut brain).unwrap().source, local);
        assert_eq!(cloud.got.lock().unwrap().len(), 1);

        *cloud.gone.lock().unwrap() = None;
        brain.out.as_mut().unwrap().until = Instant::now();
        let back = ask(&mut brain).unwrap();
        assert_eq!(back.source, Source::Cloud("big-model".into()));
        assert!(brain.why_here_now().is_none());
        *cloud.gone.lock().unwrap() = gone;
        assert!(matches!(ask(&mut brain), Err(NoAnswer::Unavailable(_))));
        assert!(brain.why_here_now().is_some(), "a new time is told");
    }

    /// The next step of an answer can come long after the cloud is worth a try
    /// again. It stays with the one who began, and the answer after it doesn't.
    #[test]
    fn halfway_through_an_answer_nobody_changes() {
        let (_dir, mut brain, cloud) = brain(AiMode::Cloud, FakeModel::saying(&["one", "two"]));
        *cloud.gone.lock().unwrap() = Some("no route".into());
        brain.takes_over = true;
        brain.ask(&question("hello"), true, &mut |_| {}).unwrap();
        let minutes_later = |brain: &mut Brain| {
            let out = brain.out.as_mut().unwrap();
            out.until = Instant::now();
        };
        minutes_later(&mut brain);
        assert!(brain.thinks_there());
        brain.stays_here_for_this();
        assert!(!brain.thinks_there());
        let next = brain.ask(&question("and then"), true, &mut |_| {});
        assert_eq!(next.unwrap().text, "two");
        minutes_later(&mut brain);
        assert!(brain.thinks_there());
    }

    /// From the cloud to here and never the other way, only when they let it,
    /// and not for what they asked the cloud for by name.
    #[test]
    fn nobody_takes_over_who_may_not() {
        let answers = ["one", "two"];
        for (mode, may, by_name) in [
            (AiMode::Cloud, false, false),
            (AiMode::Cloud, true, true),
            (AiMode::Auto, true, true),
        ] {
            let (_dir, mut brain, cloud) = brain(mode, FakeModel::saying(&answers));
            *cloud.gone.lock().unwrap() = Some("no route".into());
            (brain.takes_over, brain.cloud_this_time) = (may, by_name);
            let answer = brain.ask(&question("hello"), true, &mut |_| {});
            assert!(answer.is_err(), "{mode:?} {may} {by_name}: {answer:?}");
        }
        let (_dir, mut brain, cloud) = brain(AiMode::Local, FakeModel::saying(&[]));
        assert!(brain.ask(&question("hello"), true, &mut |_| {}).is_err());
        assert!(cloud.got.lock().unwrap().is_empty());
    }
}
