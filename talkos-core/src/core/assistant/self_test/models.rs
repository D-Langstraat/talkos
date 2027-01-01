//! The models of the test, with someone who writes down what goes to them.
//!
//! Paco's answers can only be judged by what he had to go on, so each question
//! to a model is noted in short. The one in the cloud costs something, and
//! that is added up before and after each question.

use super::kept::Sent;
use super::questions::Item;
use crate::core::ai_router::{LlmClient, LlmError, LlmRequest, LlmResponse};
use crate::core::assistant::gate::{CloudModel, Permit};
use crate::core::semantic_search::meaning::Embedder;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Dollars for a million tokens. An estimate: every service has its own
/// prices, and they change.
const READ: f64 = 0.10;
/// What it has read just before, and reads again.
const READ_AGAIN: f64 = 0.01;
const WRITTEN: f64 = 0.50;
/// More than this is never spent on one test.
pub(super) const MOST: f64 = 0.50;

/// Letters in a token, about.
const LETTERS: f64 = 4.0;
/// Tokens that a service keeps of what was read before begin with so many.
const WORTH_KEEPING: f64 = 1024.0;
/// For an answer that nobody counted: what it thought before it wrote.
const THOUGHT: f64 = 800.0;
/// The longest answer there can be, with all its thoughts. So much has to be
/// left before a question goes out, or the limit wouldn't be one.
const LONGEST: f64 = 27_000.0;

pub type Client = Arc<dyn LlmClient>;

/// What there is to ask, put together by the service.
#[derive(Default)]
pub struct Models {
    /// Makes a new one each time, which knows nothing of what the last one had
    /// the model read.
    pub here: Option<Box<dyn Fn() -> Client>>,
    pub cloud: Option<Arc<dyn CloudModel>>,
    pub embedder: Option<Arc<dyn Embedder>>,
}

fn open<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

/// What went to a model since the last look.
#[derive(Clone, Default)]
pub(super) struct Notes {
    sent: Arc<Mutex<Vec<Sent>>>,
    /// Why the last question got no answer.
    trouble: Arc<Mutex<Option<String>>>,
}

impl Notes {
    fn goes(&self, request: &LlmRequest) {
        let messages = request.messages.as_deref().unwrap_or_default();
        let system = messages.iter().filter(|m| m.role == "system");
        open(&self.sent).push(Sent {
            system: system.map(|m| m.content.chars().count()).sum(),
            messages: messages.iter().filter(|m| m.role != "system").count(),
            tools: request.tools.len(),
        });
    }

    fn came<T>(&self, answer: Result<T, LlmError>) -> Result<T, LlmError> {
        *open(&self.trouble) = answer.as_ref().err().map(ToString::to_string);
        answer
    }

    pub fn take(&self) -> Vec<Sent> {
        *open(&self.trouble) = None;
        std::mem::take(&mut open(&self.sent))
    }

    pub fn trouble(&self) -> Option<String> {
        open(&self.trouble).clone()
    }
}

/// The model on this computer.
pub(super) struct Heard {
    pub model: Client,
    pub notes: Notes,
}

impl LlmClient for Heard {
    fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        self.stream(request, &mut |_| {})
    }

    fn stream(
        &self,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError> {
        self.notes.goes(&request);
        self.notes.came(self.model.stream(request, on_text))
    }

    fn can_see(&self, model: &str) -> bool {
        self.model.can_see(model)
    }

    fn can_use_tools(&self, model: &str) -> bool {
        self.model.can_use_tools(model)
    }

    fn prepare(&self, request: LlmRequest) {
        self.model.prepare(request);
    }

    fn read_through(&self, request: LlmRequest) {
        self.model.read_through(request);
    }

    fn prepare_again(&self, request: LlmRequest) {
        self.model.prepare_again(request);
    }
}

/// The model in the cloud, up to a limit.
pub(super) struct Metered {
    pub model: Arc<dyn CloudModel>,
    pub notes: Notes,
    spent: Mutex<f64>,
    /// What it has read last, to know what it reads again.
    last: Mutex<String>,
    is_over: AtomicBool,
}

impl Metered {
    pub fn new(model: Arc<dyn CloudModel>, spent: f64) -> Self {
        Self {
            model,
            notes: Notes::default(),
            spent: Mutex::new(spent),
            last: Mutex::default(),
            is_over: AtomicBool::new(false),
        }
    }

    pub fn spent(&self) -> f64 {
        *open(&self.spent)
    }

    /// The next question could have gone over the limit, so it didn't go out.
    pub fn is_over(&self) -> bool {
        self.is_over.load(Ordering::Relaxed)
    }
}

impl CloudModel for Metered {
    fn model(&self) -> &str {
        self.model.model()
    }

    fn host(&self) -> &str {
        self.model.host()
    }

    fn ask(
        &self,
        permit: &Permit,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError> {
        let goes = written_out(&request);
        let to_read = to_read(&goes, &open(&self.last));
        if self.spent() + to_read + dollars(LONGEST, WRITTEN) > MOST {
            self.is_over.store(true, Ordering::Relaxed);
            return Err(LlmError::Other("over the limit".into()));
        }
        self.notes.goes(&request);
        let answer = self.notes.came(self.model.ask(permit, request, on_text));
        // One that broke off may be on the bill all the same.
        let wrote = answer.as_ref().map_or(THOUGHT, tokens_written);
        *open(&self.spent) += to_read + dollars(wrote, WRITTEN);
        *open(&self.last) = goes;
        answer
    }
}

fn dollars(tokens: f64, for_a_million: f64) -> f64 {
    tokens * for_a_million / 1_000_000.0
}

/// All that has to be read, in one piece and in the order in which it goes.
fn written_out(request: &LlmRequest) -> String {
    let mut all = String::new();
    for tool in &request.tools {
        all.push_str(&tool.name);
        all.push_str(&tool.purpose);
        all.push_str(&tool.inputs.to_string());
    }
    all.push_str(&request.prompt);
    for message in request.messages.iter().flatten() {
        all.push_str(&message.content);
        for call in &message.calls {
            all.push_str(&call.name);
            all.push_str(&call.input.to_string());
        }
    }
    all
}

/// What reading this costs, right after the one before it.
fn to_read(now: &str, before: &str) -> f64 {
    let same = now.chars().zip(before.chars()).take_while(|(a, b)| a == b);
    let again = same.count() as f64 / LETTERS;
    let again = if again < WORTH_KEEPING { 0.0 } else { again };
    let all = now.chars().count() as f64 / LETTERS;
    dollars(all - again, READ) + dollars(again, READ_AGAIN)
}

/// By the count of the service where it gives one, since most of what a model
/// thinks is never shown.
fn tokens_written(answer: &LlmResponse) -> f64 {
    let calls = answer.calls.iter().map(|c| c.input.to_string().len());
    let letters = answer.text.chars().count() + calls.sum::<usize>();
    match answer.eval_count {
        Some(count) => f64::from(count),
        None => letters as f64 / LETTERS + THOUGHT,
    }
}

/// What it may come to, said before it begins. A turn goes to the bare model
/// once, and with Paco there are his instructions and the calls on the way.
pub(super) fn roughly(items: &[&Item]) -> f64 {
    const PACO_READS: f64 = 9_000.0;
    const CALLS: f64 = 1.5;
    let turns: usize = items.iter().map(|item| item.len()).sum();
    let bare = dollars(400.0, READ) + dollars(THOUGHT, WRITTEN);
    let paco = dollars(PACO_READS * CALLS / 2.0, READ)
        + dollars(PACO_READS * CALLS / 2.0, READ_AGAIN)
        + dollars(THOUGHT * CALLS, WRITTEN);
    (turns as f64 * (bare + paco)).min(MOST)
}

/// "$0.12", and never nothing.
pub(super) fn in_dollars(amount: f64) -> String {
    format!("${:.2}", (amount * 100.0).ceil().max(1.0) / 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ai_router::LlmChatMessage;

    #[test]
    fn what_was_just_read_is_cheap() {
        let long = "a".repeat(40_000);
        let first = to_read(&long, "");
        assert!((first - 0.001).abs() < 1e-9, "{first}");
        let again = to_read(&[&long, "bbbb"].concat(), &long);
        assert!((0.0001..0.0002).contains(&again), "{again}");
        // Too short to be kept anywhere.
        assert_eq!(to_read("abcd", "abcd"), to_read("abcd", ""));
    }

    #[test]
    fn a_count_goes_before_a_guess() {
        let answer = |eval_count| LlmResponse {
            text: "abcd".into(),
            eval_count,
            ..LlmResponse::default()
        };
        assert_eq!(tokens_written(&answer(Some(7))), 7.0);
        assert_eq!(tokens_written(&answer(None)), 801.0);
        assert_eq!(in_dollars(0.0), "$0.01");
        assert_eq!(in_dollars(0.121), "$0.13");
    }

    #[test]
    fn a_note_has_numbers_and_no_words() {
        let notes = Notes::default();
        notes.goes(&LlmRequest {
            messages: Some(vec![
                LlmChatMessage::new("system", "12345"),
                LlmChatMessage::new("user", "hi"),
            ]),
            ..LlmRequest::default()
        });
        let sent = notes.take();
        assert_eq!(sent[0].system, 5);
        assert_eq!((sent[0].messages, sent[0].tools), (1, 0));
        assert!(notes.take().is_empty());
    }
}
