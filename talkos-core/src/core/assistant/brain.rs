//! Decides which model answers, cheapest first.
//!
//! Requests the rules understand never get this far. What does goes to the
//! model on this computer, and to the cloud only when the user has switched it
//! on. Every answer says who gave it.

use crate::t;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::gate::{CloudModel, Gate, Personal, Refused};
use crate::core::ai_router::{LlmChatMessage, LlmClient, LlmError, LlmRequest};
use crate::core::characters::prompt_guardrails::equals;
use crate::core::exec::runner::stopping;
use crate::core::settings::{AiMode, LocalSettings, Settings};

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

/// Whatever is written for a person treats people as equals. A pick from a list
/// is read by nobody, and stays as short as it is.
fn with_the_rule(task: Task, mut messages: Vec<LlmChatMessage>) -> Vec<LlmChatMessage> {
    if task == Task::Understand || messages.iter().any(|m| m.content.contains(equals())) {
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

/// A question for a model.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub task: Task,
    pub messages: Vec<LlmChatMessage>,
    /// What of the user's own material is in there, in plain words.
    pub personal: Vec<Personal>,
    pub schema: Option<Value>,
    pub max_tokens: Option<u32>,
    /// The same question without what is theirs, for the cloud.
    pub out: Option<Vec<LlmChatMessage>>,
    /// Better answered here, because it is about their own life.
    pub here: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub source: Source,
    pub took_ms: u64,
}

/// What is wrong with the program that runs the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Nothing answers.
    Gone,
    /// It took the question and never came back.
    Stuck,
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
    pub(super) share_personal: bool,
    context_tokens: u32,
    max_answer_tokens: u32,
    pub models: LocalSettings,
    /// Answers to questions about unchanged evidence, so asking twice is free.
    remembered: HashMap<[u8; 32], Answer>,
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
            share_personal: settings.cloud.share_personal_context,
            context_tokens: settings.local.context_tokens,
            max_answer_tokens: settings.ai.max_answer_tokens,
            models: settings.local.clone(),
            remembered: HashMap::new(),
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
            messages: Some(with_the_rule(
                task,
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

    /// Room for the conversation, leaving space for the answer.
    pub fn prompt_budget(&self) -> usize {
        (self.context_tokens.saturating_sub(self.max_answer_tokens)) as usize
    }

    /// Get an answer, streaming it to `on_text` as it arrives.
    pub fn ask(
        &mut self,
        question: &Question,
        agreed: bool,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, NoAnswer> {
        let answer = self.ask_someone(question, agreed, on_text)?;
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
        let request = LlmRequest {
            request_id: uuid::Uuid::new_v4().to_string(),
            messages: Some(with_the_rule(question.task, question.messages.clone())),
            max_tokens: Some(question.max_tokens.unwrap_or(self.max_answer_tokens)),
            temperature: Some(if question.schema.is_some() { 0.0 } else { 0.3 }),
            response_schema: question.schema.clone(),
            context_tokens: Some(self.context_tokens),
            quick: question.task == Task::Understand,
            ..LlmRequest::default()
        };

        let mut why_not_local = None;
        // In a private chat a yes was for the cloud, after this one couldn't.
        let here_first = match self.private {
            _ if self.cloud_this_time => false,
            true => !agreed || self.cloud.is_none(),
            false => self.mode != AiMode::Cloud || (question.here && self.local.is_some()),
        };
        if here_first {
            let here = LlmRequest {
                model: Some(self.model_for(question.task).to_string()),
                ..request.clone()
            };
            match self.ask_local(here, on_text) {
                Ok((text, model)) => {
                    let as_is = question.schema.is_some();
                    return Ok(Answer {
                        text: if as_is { text } else { without_marks(&text) },
                        source: Source::Local(model),
                        took_ms: started.elapsed().as_millis() as u64,
                    });
                }
                Err(reason) if self.mode == AiMode::Local => {
                    return Err(NoAnswer::Unavailable(reason))
                }
                Err(reason) => why_not_local = Some(reason),
            }
        }

        let Some(cloud) = self.cloud.clone() else {
            return Err(NoAnswer::Unavailable(why_not_local.unwrap_or_else(|| {
                t!("brain.the_cloud_isnt_set_up_yet").to_string()
            })));
        };
        if self.private && !agreed {
            let mut items = vec![Personal("what you said in this private chat".into())];
            items.extend(question.personal.iter().cloned());
            return Err(NoAnswer::NeedsConsent(items));
        }
        let agreed = agreed || self.share_personal;
        let request = LlmRequest {
            messages: match &question.out {
                Some(out) if !self.keeps_it_here() => Some(out.clone()),
                _ => request.messages.clone(),
            },
            ..request
        };
        match self
            .gate
            .send(&cloud, request, &question.personal, agreed, on_text)
        {
            Ok(answer) => Ok(Answer {
                text: without_marks(answer.text.trim()),
                source: Source::Cloud(cloud.model().to_string()),
                took_ms: started.elapsed().as_millis() as u64,
            }),
            Err(Refused::NeedsConsent(items)) => Err(NoAnswer::NeedsConsent(items)),
            Err(Refused::Failed(error)) => Err(NoAnswer::Unavailable(t!(
                "brain.the_cloud_model_didnt_answer",
                error = error
            ))),
        }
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

    /// Ask the model on this computer and nobody else, whatever the mode.
    pub fn ask_here(&self, question: &Question) -> Option<String> {
        let request = LlmRequest {
            model: Some(self.model_for(question.task).to_string()),
            messages: Some(question.messages.clone()),
            max_tokens: Some(question.max_tokens.unwrap_or(self.max_answer_tokens)),
            temperature: Some(0.0),
            response_schema: question.schema.clone(),
            context_tokens: Some(self.context_tokens),
            ..LlmRequest::default()
        };
        self.ask_local(request, &mut |_| {})
            .ok()
            .map(|(text, _)| text)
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
            messages: Some(vec![LlmChatMessage {
                role: "user".into(),
                content: ask.into(),
            }]),
            max_tokens: Some(max_tokens),
            temperature: Some(temperature),
            context_tokens: Some(self.context_tokens),
            ..LlmRequest::default()
        };
        self.ask_local(request, &mut |_| {})
            .ok()
            .map(|(text, _)| text)
    }

    fn ask_local(
        &self,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<(String, String), String> {
        let Some(local) = &self.local else {
            return Err(t!("brain.theres_no_model_on_this_computer").to_string());
        };
        let model = request.model.clone().unwrap_or_default();
        // Waiting for the question to run out would take minutes.
        let stuck = self.is_stuck.as_ref().is_some_and(|is_stuck| is_stuck());
        let mut answer = match stuck {
            true => Err(LlmError::Timeout("no sign of life".into())),
            false => local.stream(request.clone(), on_text),
        };
        if stopping() {
            return Err(t!("brain.i_stopped_there").to_string());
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
            Ok(answer) if !answer.text.trim().is_empty() => {
                Ok((answer.text.trim().to_string(), answer.model_used))
            }
            Ok(_) => Err(t!("brain.the_model_came_back_with_nothing").to_string()),
            Err(LlmError::Transport(_)) => {
                Err(t!("brain.my_language_model_isnt_running_so").into())
            }
            Err(LlmError::Model(reason)) if reason.contains("not found") => Err(t!(
                "brain.the_model_isnt_installed_yet_running",
                model = model
            )),
            Err(LlmError::Timeout(_)) => Err(t!("brain.the_model_took_too_long_a").to_string()),
            Err(error) => Err(t!("brain.the_model_had_a_problem", error = error)),
        }
    }
}

/// Small models mark words with ` and ** although nothing here shows those as
/// anything else. A block of code keeps its marks.
fn without_marks(text: &str) -> String {
    if text.contains("```") {
        return text.to_string();
    }
    text.replace("**", "").replace('`', "")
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
pub(crate) mod tests {
    use super::super::gate::tests::FakeCloud;
    use super::*;
    use crate::core::ai_router::LlmResponse;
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

    /// Every way to a model that writes for someone goes through here.
    #[test]
    fn whoever_writes_treats_people_as_equals() {
        assert!(crate::core::characters::prompt_guardrails::PROMPT_GUARDRAILS.contains(equals()));
        for task in [Task::Chat, Task::Explain, Task::Code] {
            let own = LlmChatMessage::new("system", "Sum\n");
            for asked in [vec![own], vec![LlmChatMessage::new("user", "hi")]] {
                let ruled = with_the_rule(task, asked);
                assert_eq!(ruled[0].role, "system");
                assert!(ruled[0].content.ends_with(equals()));
                let twice = with_the_rule(task, ruled.clone());
                assert_eq!(twice[0].content, ruled[0].content);
            }
        }
        let pick = vec![LlmChatMessage::new("system", "Pick")];
        assert_eq!(with_the_rule(Task::Understand, pick)[0].content, "Pick");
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
        let answer = brain.ask(&Question::default(), false, &mut |_| {}).unwrap();
        assert_eq!(answer.text, "Here I am.");
        assert_eq!(*woken.lock().unwrap(), 1);
        // Down again at once: said, and not tried for ever.
        assert!(brain.ask(&Question::default(), false, &mut |_| {}).is_err());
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
        let answer = brain.ask(&Question::default(), false, &mut |_| {}).unwrap();
        assert_eq!(answer.text, "Here I am.");
        assert!(!*stuck.lock().unwrap());
    }

    fn brain(mode: AiMode, local: Arc<FakeModel>) -> (tempfile::TempDir, Brain, Arc<FakeCloud>) {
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

    fn question(text: &str) -> Question {
        Question {
            messages: vec![LlmChatMessage::new("user", text)],
            ..Question::default()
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
        private.personal = vec![Personal("a file".into())];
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
}
