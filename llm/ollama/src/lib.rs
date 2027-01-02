//! Ollama backend: models that run on the user's own computer.
//!
//! Implements the `LlmClient` trait from `talkos-core` on Ollama's chat
//! endpoint, and `Embedder` on its embedding endpoint. It only ever talks to
//! the address it is given, which is this computer unless the user says
//! otherwise.

use std::collections::HashSet;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use serde_json::{json, Value};

use talkos_core::core::ai_router::sent::{handed_over, Is, Part};
use talkos_core::core::ai_router::{
    validate_chat_messages, LlmChatMessage, LlmClient, LlmError, LlmRequest, LlmResponse, ToolCall,
};
use talkos_core::core::exec::runner::stopping;
use talkos_core::core::semantic_search::meaning::Embedder;
use talkos_core::core::settings::LocalSettings;

mod at_work;
mod written;

use written::{beginning, joined, written, Coming, ANSWER, A_CALL, END, THINKS, THOUGHT};

/// Keep the model in memory between questions; loading it is the slow part.
const KEEP_ALIVE: &str = "30m";

pub struct OllamaClient {
    endpoint: String,
    default_model: String,
    default_max_tokens: u32,
    default_temperature: f32,
    default_context_tokens: Option<u32>,
    http: Client,
    /// The longest wait for the next piece of an answer while nothing happens.
    patience: Duration,
    /// Whether the model is busy. One on another computer can't be looked at.
    is_at_work: fn() -> bool,
    ready: Mutex<Ready>,
    /// What each model can do, as far as that was asked.
    can: Mutex<Vec<(String, Vec<String>)>>,
}

/// The fixed beginnings that the model has read since it was loaded.
#[derive(Default)]
struct Ready {
    last: Option<Instant>,
    beginnings: HashSet<String>,
    /// The models that have been asked something.
    used: HashSet<String>,
}

impl OllamaClient {
    /// Ollama at its usual address.
    pub fn new(default_model: impl Into<String>) -> Self {
        Self::with_endpoint(
            "http://localhost:11434",
            default_model,
            512,
            0.0,
            Some(Duration::from_secs(120)),
        )
    }

    pub fn from_settings(settings: &LocalSettings) -> Self {
        let mut client = Self::with_endpoint(
            settings.endpoint.clone(),
            settings.model.clone(),
            512,
            0.3,
            Some(Duration::from_secs(settings.timeout_secs)),
        );
        client.default_context_tokens = Some(settings.context_tokens);
        client
    }

    /// `timeout` limits the wait for each piece of the answer, not the whole.
    pub fn with_endpoint(
        endpoint: impl Into<String>,
        default_model: impl Into<String>,
        default_max_tokens: u32,
        default_temperature: f32,
        timeout: Option<Duration>,
    ) -> Self {
        let http = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(3))
            // A local address must never be sent through a proxy.
            .no_proxy()
            // Nor on to a computer that nobody named.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("failed to build HTTP client for OllamaClient");
        let endpoint = endpoint.into().trim_end_matches('/').to_string();
        let here = ["127.0.0.1", "localhost", "[::1]"];
        let is_here = here.iter().any(|name| endpoint.contains(name));
        Self {
            endpoint,
            default_model: default_model.into(),
            default_max_tokens,
            default_temperature,
            default_context_tokens: None,
            http,
            patience: timeout.unwrap_or(Duration::from_secs(24 * 60 * 60)),
            is_at_work: if is_here {
                at_work::is_at_work
            } else {
                || false
            },
            ready: Mutex::default(),
            can: Mutex::default(),
        }
    }

    fn model_for<'a>(&'a self, request: &'a LlmRequest) -> &'a str {
        match &request.model {
            Some(name) if !name.is_empty() => name,
            _ => &self.default_model,
        }
    }

    fn chat_body(&self, request: &LlmRequest) -> Result<Value, LlmError> {
        let from_prompt = [LlmChatMessage::new("user", &request.prompt)];
        let messages = request.messages.as_deref().unwrap_or(&from_prompt);
        validate_chat_messages(messages)?;
        let mut messages: Vec<Value> = messages.iter().map(as_message).collect();
        let first = messages.iter_mut().find(|m| m["role"] == "user");
        if let Some(first) = first.filter(|_| !request.pictures.is_empty()) {
            first["images"] = json!(request.pictures);
        }

        let mut options = json!({
            "temperature": request.temperature.unwrap_or(self.default_temperature),
            "num_predict": request.max_tokens.unwrap_or(self.default_max_tokens),
            "top_p": request.top_p.unwrap_or(0.9),
            "top_k": 40,
            "min_p": 0.0,
            // A model brings settings of its own along, and what isn't said
            // here comes from there. Qwen's are made for its thoughts: they
            // hold a word back once it was written. In an answer that turns
            // figures and the names of files into other ones.
            "presence_penalty": 0.0,
            "frequency_penalty": 0.0,
            "repeat_penalty": 1.0,
        });
        if !request.stop_sequences.is_empty() {
            options["stop"] = json!(request.stop_sequences);
        }
        // Without this Ollama picks a small window and silently drops the
        // beginning of a longer conversation.
        if let Some(tokens) = request.context_tokens.or(self.default_context_tokens) {
            options["num_ctx"] = json!(tokens);
        }

        let mut body = json!({
            "model": self.model_for(request),
            "messages": messages,
            "stream": true,
            // Models that can't think ignore this.
            "think": thinks(request),
            "keep_alive": KEEP_ALIVE,
            "options": options,
        });
        if let Some(schema) = &request.response_schema {
            body["format"] = schema.clone();
        }
        if !request.tools.is_empty() {
            let each = request.tools.iter().map(|tool| {
                json!({ "type": "function", "function": {
                    "name": tool.name, "description": tool.purpose, "parameters": tool.inputs,
                }})
            });
            body["tools"] = each.collect();
        }
        Ok(body)
    }

    /// The same question with the conversation already written out the way the
    /// model knows it.
    ///
    /// On a processor alone, reading is most of the wait. Ollama keeps what
    /// the model has read, but these models can only go on from a point where
    /// it stopped reading. Written out by Ollama, a conversation never
    /// continues exactly where the last one ended, so all of it is read again
    /// every time. Written out here, it does, and only what is new is read.
    fn written_out(&self, request: &LlmRequest) -> Result<Option<Written>, LlmError> {
        let messages = request.messages.as_deref().unwrap_or_default();
        let pictures =
            !request.pictures.is_empty() || messages.iter().any(|m| !m.pictures.is_empty());
        if messages.is_empty() || pictures || !knows_chatml(self.model_for(request)) {
            return Ok(None);
        }
        let mut body = self.chat_body(request)?;
        let mut parts = written(messages, &request.tools);
        let beginning = beginning(&parts);
        let prompt = joined(&parts);
        let begins = begins_with(request);
        body["options"]["stop"] =
            json!([request.stop_sequences.clone(), vec![END.into()]].concat());
        let opening = match thinks(request) {
            true => THINKS.to_string(),
            false => [ANSWER, begins].concat(),
        };
        body["prompt"] = match thinks(request) {
            true => {
                let room = room_to_think(&prompt, &body["options"]);
                body["options"]["num_predict"] = json!(room);
                // What the makers of the model recommend for its thoughts.
                body["options"]["temperature"] = json!(1.0);
                body["options"]["top_p"] = json!(0.95);
                body["options"]["top_k"] = json!(20);
                body["options"]["presence_penalty"] = json!(1.5);
                body["options"]["stop"] = json!([THOUGHT, END]);
                json!([prompt.as_str(), &opening].concat())
            }
            false => json!([prompt.as_str(), &opening].concat()),
        };
        body["raw"] = json!(true);
        if let Some(body) = body.as_object_mut() {
            for one in ["messages", "think", "tools"] {
                body.remove(one);
            }
        }
        parts.push(Part::new(Is::Opening, opening));
        Ok(Some(Written {
            beginning,
            body,
            parts,
        }))
    }

    /// While the model reads ahead, the next one waits here. That can take a
    /// minute on a slow computer, so whoever gives way still does.
    fn ready(&self) -> Result<MutexGuard<'_, Ready>, LlmError> {
        loop {
            match self.ready.try_lock() {
                Ok(ready) => return Ok(ready),
                Err(TryLockError::Poisoned(broken)) => return Ok(broken.into_inner()),
                Err(TryLockError::WouldBlock) if stopping() => {
                    return Err(LlmError::Transport("stopped".into()))
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }

    /// Let the model read a fixed beginning by itself once, so that it stops
    /// there and every question after it can start from that point.
    fn read_ahead(&self, beginning: &str, body: &Value) {
        const WORTH_IT: usize = 400;
        let Ok(mut ready) = self.ready() else {
            return;
        };
        // Ollama has thrown the model out by then, with all it had read.
        if ready
            .last
            .is_none_or(|last| last.elapsed() > Duration::from_secs(29 * 60))
        {
            ready.beginnings.clear();
        }
        ready.last = Some(Instant::now());
        let known = format!("{}\n{beginning}", body["model"]);
        if beginning.len() < WORTH_IT || ready.beginnings.contains(&known) {
            return;
        }
        let mut only = body.clone();
        only["prompt"] = json!(beginning);
        only["stream"] = json!(false);
        only["options"]["num_predict"] = json!(1);
        if let Some(only) = only.as_object_mut() {
            only.remove("format");
        }
        // Without it the question just takes longer.
        if self
            .lines("/api/generate", &only, &mut |_| Ok(true))
            .is_ok()
        {
            ready.beginnings.insert(known);
        }
    }

    /// Even a busy one answers this at once.
    fn sign_of_life(&self) -> Result<(), LlmError> {
        self.http
            .get(format!("{}/api/version", self.endpoint))
            .timeout(Duration::from_secs(4))
            .send()
            .map(|_| ())
            .map_err(connection_error)
    }

    /// Ask for an answer and hand on each line of it, until `each` says that it
    /// was the last. When someone stops it, the line is cut there and then,
    /// and Ollama turns to the next question instead of finishing this one.
    fn lines(
        &self,
        path: &str,
        body: &Value,
        each: &mut dyn FnMut(&str) -> Result<bool, LlmError>,
    ) -> Result<(), LlmError> {
        let failed = |e: String| LlmError::Transport(e);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| failed(e.to_string()))?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| failed(e.to_string()))?;
        let request = http.post(format!("{}{path}", self.endpoint)).json(body);
        let answer = async {
            let sent = self.with_patience(request.send()).await?;
            let mut response = sent.map_err(connection_error)?;
            let status = response.status();
            if !status.is_success() {
                return Err(refused(status, &response.text().await.unwrap_or_default()));
            }
            let mut rest: Vec<u8> = Vec::new();
            loop {
                let next = self.with_patience(response.chunk()).await?;
                let piece =
                    next.map_err(|e| LlmError::Transport(format!("answer cut off: {e}")))?;
                let ended = piece.is_none();
                rest.extend(piece.iter().flatten());
                if ended {
                    rest.push(b'\n');
                }
                while let Some(end) = rest.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = rest.drain(..=end).collect();
                    let line = String::from_utf8_lossy(&line);
                    if !line.trim().is_empty() && each(line.trim())? {
                        return Ok(());
                    }
                }
                if ended {
                    return Ok(());
                }
            }
        };
        let stopped = async {
            while !stopping() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        runtime.block_on(async {
            tokio::select! {
                biased;
                () = stopped => Err(failed("stopped".into())),
                answer = answer => answer,
            }
        })
    }

    /// Wait for something, and as long as the model is at work go on waiting.
    async fn with_patience<T>(&self, what: impl Future<Output = T>) -> Result<T, LlmError> {
        let since = Instant::now();
        let mut what = std::pin::pin!(what);
        loop {
            match tokio::time::timeout(self.patience, &mut what).await {
                Ok(came) => return Ok(came),
                Err(_) if since.elapsed() < at_work::FAR_LIMIT && (self.is_at_work)() => {}
                Err(_) => return Err(LlmError::Timeout("no answer in time".into())),
            }
        }
    }

    /// What Ollama says that this model can do. `None` while it says nothing.
    fn what_it_can(&self, model: &str) -> Option<Vec<String>> {
        let mut all = self.can.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, can)) = all.iter().find(|(name, _)| name == model) {
            return Some(can.clone());
        }
        let about = self
            .http
            .post(format!("{}/api/show", self.endpoint))
            .timeout(Duration::from_secs(4))
            .json(&json!({ "model": model }))
            .send()
            .ok()?;
        let about: Value = check_status(about).ok()?.json().ok()?;
        let can = about["capabilities"].as_array()?;
        let can: Vec<String> = can
            .iter()
            .filter_map(|one| one.as_str().map(str::to_string))
            .collect();
        all.push((model.to_string(), can.clone()));
        Some(can)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Response, LlmError> {
        let response = self
            .http
            .post(format!("{}{path}", self.endpoint))
            .json(body)
            .send()
            .map_err(connection_error)?;
        check_status(response)
    }

    /// The models installed on this computer, by name.
    pub fn list_models(&self) -> Result<Vec<String>, LlmError> {
        #[derive(Deserialize)]
        struct Tags {
            models: Vec<Model>,
        }
        #[derive(Deserialize)]
        struct Model {
            name: String,
        }
        let response = self
            .http
            .get(format!("{}/api/tags", self.endpoint))
            .send()
            .map_err(connection_error)?;
        let tags: Tags = check_status(response)?
            .json()
            .map_err(|e| LlmError::Protocol(format!("unreadable model list: {e}")))?;
        let mut names: Vec<String> = tags.models.into_iter().map(|m| m.name).collect();
        names.sort();
        Ok(names)
    }
}

/// A question written out for the model letter by letter.
struct Written {
    /// What is the same from line to line.
    beginning: String,
    /// What goes to the server.
    body: Value,
    /// The prompt in there, piece by piece.
    parts: Vec<Part>,
}

/// One line of a streamed answer. The last one carries the timings.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Piece {
    model: Option<String>,
    message: PieceMessage,
    /// The same as the message, for a prompt that was written out.
    response: String,
    error: Option<String>,
    done: bool,
    total_duration: Option<u64>,
    load_duration: Option<u64>,
    eval_duration: Option<u64>,
    eval_count: Option<u32>,
    /// How much it read, in pieces of words, what it knew already included.
    prompt_eval_count: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PieceMessage {
    content: String,
    tool_calls: Vec<Value>,
}

impl LlmClient for OllamaClient {
    fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        self.stream(request, &mut |_| {})
    }

    fn can_see(&self, model: &str) -> bool {
        self.what_it_can(model)
            .is_some_and(|can| can.iter().any(|one| one == "vision"))
    }

    fn can_use_tools(&self, model: &str) -> bool {
        match self.what_it_can(model) {
            Some(can) => can.iter().any(|one| one == "tools"),
            // Without an answer there are the rules, and they need no model.
            None => false,
        }
    }

    fn prepare(&self, request: LlmRequest) {
        if self.sign_of_life().is_err() {
            return;
        }
        if let Ok(Some(all)) = self.written_out(&request) {
            self.read_ahead(&all.beginning, &all.body);
        }
    }

    /// This is for a chat that got shorter, so the server has to go back to
    /// where the rules end. It keeps only the last few places it can go back to.
    /// Reading the rules by themselves first makes that place again, and costs
    /// nothing, because all that follows goes on from there.
    fn read_through(&self, request: LlmRequest) {
        if let Ok(Some(all)) = self.written_out(&request) {
            let Written {
                beginning,
                mut body,
                ..
            } = all;
            if let Ok(mut ready) = self.ready() {
                ready.beginnings.clear();
            }
            self.read_ahead(&beginning, &body);
            // It stops where the next question begins, and not where an answer
            // would.
            let read = body["prompt"]
                .as_str()
                .and_then(|all| all.strip_suffix(ANSWER));
            let read = read.unwrap_or_default().to_string();
            self.read_ahead(&read, &std::mem::take(&mut body));
        }
    }

    fn prepare_again(&self, request: LlmRequest) {
        if let Ok(mut ready) = self.ready() {
            ready.beginnings.clear();
        }
        self.prepare(request);
    }

    /// The server keeps the last conversation next to a loaded model, so the
    /// next question is quicker. Only letting go of the model clears it.
    fn forget(&self) {
        let used = {
            let mut ready = self.ready.lock().unwrap_or_else(|e| e.into_inner());
            ready.beginnings.clear();
            std::mem::take(&mut ready.used)
        };
        for model in used {
            // It may be gone already, or the server is.
            let _ = self.post("/api/generate", &json!({ "model": model, "keep_alive": 0 }));
        }
    }

    fn stream(
        &self,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError> {
        self.ready()?
            .used
            .insert(self.model_for(&request).to_string());
        let (path, body, mut parts) = match self.written_out(&request)? {
            Some(all) => {
                self.read_ahead(&all.beginning, &all.body);
                ("/api/generate", all.body, all.parts)
            }
            // The server puts the messages together itself.
            None => {
                let request = with_rules_only_first(&request);
                let parts = handed_over(&request);
                ("/api/chat", self.chat_body(&request)?, parts)
            }
        };
        let witness = request.witness.clone().unwrap_or_default();
        witness.sends(parts.clone());
        let wrote_it_out = path == "/api/generate" && !request.tools.is_empty();
        let mut coming = Coming::default();
        if wrote_it_out {
            coming.thinks = thinks(&request);
        }
        if path == "/api/generate" && !coming.thinks {
            coming.raw.push_str(begins_with(&request));
        }
        let did_think = coming.thinks;
        let mut calls: Vec<ToolCall> = Vec::new();
        let mut went_round = false;
        let mut end = None;
        let mut body = body;
        loop {
            self.lines(path, &body, &mut |line| {
                let piece: Piece = serde_json::from_str(line).map_err(|e| {
                    LlmError::Protocol(format!("unreadable answer from Ollama: {e}"))
                })?;
                if let Some(error) = piece.error {
                    return Err(LlmError::Model(error));
                }
                for call in &piece.message.tool_calls {
                    calls.push(ToolCall {
                        id: format!("call_{}", calls.len()),
                        name: call["function"]["name"].as_str().unwrap_or_default().into(),
                        input: call["function"]["arguments"].clone(),
                    });
                }
                let part = piece.message.content + &piece.response;
                let ends_a_line = part.contains('\n');
                let part = match wrote_it_out {
                    true => coming.add(&part),
                    false => {
                        coming.raw.push_str(&part);
                        &part
                    }
                };
                if !part.is_empty() {
                    on_text(part);
                }
                went_round = wrote_it_out && ends_a_line && coming.goes_round();
                if went_round {
                    end = Some((None, [None; 3], None));
                    return Ok(true);
                }
                let done = piece.done;
                if done {
                    witness.counted(piece.prompt_eval_count);
                    end = Some((
                        piece.model,
                        [
                            piece.total_duration,
                            piece.load_duration,
                            piece.eval_duration,
                        ],
                        piece.eval_count,
                    ));
                }
                Ok(done)
            })?;
            if !coming.thinks {
                break;
            }
            // Now the answer, with the thoughts before it, and written the way
            // answers are.
            let so_far = body["prompt"].as_str().unwrap_or_default().to_string();
            let begins = begins_with(&request);
            let close = format!("\n{THOUGHT}\n\n{begins}");
            let thoughts = coming.thoughts.trim_end().to_string();
            coming.thoughts = thoughts;
            let own = [coming.thoughts.as_str(), &close].concat();
            let answers = json!([so_far.as_str(), &own].concat());
            // Its thoughts are part of what it reads for the answer.
            parts.push(Part::new(Is::Opening, own));
            witness.sends(parts.clone());
            let as_ever = self.chat_body(&request)?;
            body["options"] = as_ever["options"].clone();
            body["options"]["stop"] =
                json!([request.stop_sequences.clone(), vec![END.into()]].concat());
            body["prompt"] = answers;
            coming.raw.push_str(begins);
            coming.thinks = false;
        }
        let Some((model, times, eval_count)) = end else {
            return Err(LlmError::Protocol("the answer ended early".to_string()));
        };
        let mut as_it_came = Vec::new();
        if wrote_it_out {
            let rest = coming.rest();
            if !rest.is_empty() {
                on_text(rest);
            }
            calls = coming.calls(&request.tools);
            if !went_round {
                as_it_came.push(match did_think {
                    true => json!(format!(
                        "<think>\n{}\n{THOUGHT}\n\n{}",
                        coming.thoughts, coming.raw
                    )),
                    false => json!(coming.raw),
                });
            }
        }
        let text = match calls.is_empty() {
            true => coming.raw,
            false => coming.text().trim().to_string(),
        };
        let [total, load, eval] = times.map(|ns| ns.map(|ns| ns / 1_000_000));
        Ok(LlmResponse {
            model_used: model.unwrap_or_else(|| self.model_for(&request).to_string()),
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            text,
            calls,
            as_it_came,
            total_duration_ms: total,
            load_duration_ms: load,
            eval_duration_ms: eval,
            eval_count,
        })
    }
}

/// Models whose way of writing a conversation is known for sure.
fn knows_chatml(model: &str) -> bool {
    model
        .rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("qwen3.5"))
}

/// A note in the middle of the chat, like the one about the buttons under an
/// answer, comes as the system. The server takes that only at the very beginning
/// and turns everything down otherwise. So there it comes as the person, with the
/// same words.
fn with_rules_only_first(request: &LlmRequest) -> LlmRequest {
    let mut request = request.clone();
    for later in request.messages.iter_mut().flatten().skip(1) {
        if later.role == "system" {
            later.role = "user".into();
        }
    }
    request
}

/// The same for the server to write out, where nobody here knows how.
fn as_message(message: &LlmChatMessage) -> Value {
    let mut one = json!({ "role": message.role, "content": message.content });
    if !message.pictures.is_empty() {
        one["images"] = json!(message.pictures);
    }
    if !message.calls.is_empty() {
        let each = message
            .calls
            .iter()
            .map(|call| json!({ "function": { "name": call.name, "arguments": call.input } }));
        one["tool_calls"] = each.collect();
    }
    if let Some(call) = &message.result_of {
        one["tool_name"] = json!(call.name);
    }
    one
}

/// Turns text into vectors with a small model such as `nomic-embed-text`.
pub struct OllamaEmbedder {
    client: OllamaClient,
}

impl OllamaEmbedder {
    pub fn from_settings(settings: &LocalSettings) -> Option<Self> {
        let model = settings.embedding_model.trim();
        (!model.is_empty()).then(|| Self {
            client: OllamaClient::with_endpoint(
                settings.endpoint.clone(),
                model,
                0,
                0.0,
                Some(Duration::from_secs(settings.timeout_secs)),
            ),
        })
    }
}

impl Embedder for OllamaEmbedder {
    fn model(&self) -> &str {
        &self.client.default_model
    }

    fn forget(&self) {
        let body = json!({ "model": self.client.default_model, "keep_alive": 0 });
        // Not there means nothing to forget.
        let _ = self.client.post("/api/embed", &body);
    }

    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        #[derive(Deserialize)]
        struct Embeddings {
            embeddings: Vec<Vec<f32>>,
        }
        // A stuck one would keep a search by words waiting for minutes.
        self.client.sign_of_life().map_err(|e| e.to_string())?;
        let body = json!({
            "model": self.client.default_model,
            "input": texts,
            "truncate": true,
            "keep_alive": KEEP_ALIVE,
        });
        let answer: Embeddings = self
            .client
            .post("/api/embed", &body)
            .map_err(|e| e.to_string())?
            .json()
            .map_err(|e| format!("unreadable embeddings: {e}"))?;
        if answer.embeddings.len() == texts.len() {
            Ok(answer.embeddings)
        } else {
            Err("the model returned a different number of embeddings".to_string())
        }
    }
}

/// Whoever has to call a skill finds the first words of a call written there.
/// Whether the model takes its time first. Not where the answer has a set form,
/// which leaves no place for thoughts.
fn thinks(request: &LlmRequest) -> bool {
    request.thinks
        && !request.quick
        && !request.tools.is_empty()
        && request.response_schema.is_none()
}

/// How many tokens it may think. Far more than it needs, and only there to end
/// thoughts that go round in circles. Never so many that the answer has no room.
fn room_to_think(prompt: &str, options: &Value) -> u64 {
    const FAR: u64 = 4_000;
    const LEAST: u64 = 256;
    /// Letters to a token, a little less than usual to be on the safe side.
    const LETTERS: f64 = 3.5;
    let window = options["num_ctx"].as_u64().unwrap_or(4_096);
    let answer = options["num_predict"].as_u64().unwrap_or(512);
    let read = (prompt.len() as f64 / LETTERS) as u64;
    window.saturating_sub(read + answer).clamp(LEAST, FAR)
}

fn begins_with(request: &LlmRequest) -> &str {
    match request.must_call && !request.tools.is_empty() {
        true => A_CALL,
        false => &request.begins,
    }
}

fn connection_error(error: reqwest::Error) -> LlmError {
    if error.is_timeout() && !error.is_connect() {
        LlmError::Timeout(error.to_string())
    } else {
        LlmError::Transport(format!("Ollama is not reachable: {error}"))
    }
}

fn check_status(response: Response) -> Result<Response, LlmError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    Err(refused(status, &response.text().unwrap_or_default()))
}

fn refused(status: reqwest::StatusCode, body: &str) -> LlmError {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_string))
        .unwrap_or_else(|| body.to_string());
    // Too little memory is a server error there, although it runs fine.
    if status.is_client_error() || detail.contains("memory") {
        LlmError::Model(detail)
    } else {
        LlmError::Transport(format!("Ollama answered {status}: {detail}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use talkos_core::core::ai_router::Tool;
    use talkos_core::core::exec::runner;
    use talkos_core::testing::FakeServer;

    fn client(server: &FakeServer) -> OllamaClient {
        OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "tiny".to_string(),
            context_tokens: 2048,
            ..LocalSettings::small()
        })
    }

    #[test]
    fn a_stop_hangs_up_while_the_model_still_reads() {
        // Takes the question and says nothing.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: format!("http://{}", silent.local_addr().unwrap()),
            model: "tiny".into(),
            ..LocalSettings::small()
        });
        let started = Instant::now();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            runner::someone_came();
        });
        let request = LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "hi")]),
            ..LlmRequest::default()
        };
        let answer = runner::quietly(|| client.stream(request, &mut |_| {}));
        assert!(answer.is_err() && started.elapsed() < Duration::from_secs(3));
    }

    /// Reading a long chat takes longer than anybody would wait for a server
    /// that hangs.
    #[test]
    fn a_slow_one_gets_its_time_and_one_that_hangs_does_not() {
        let mut client = OllamaClient::new("tiny");
        client.patience = Duration::from_millis(50);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let late = || async { tokio::time::sleep(Duration::from_millis(220)).await };
        client.is_at_work = || true;
        assert!(runtime.block_on(client.with_patience(late())).is_ok());
        client.is_at_work = || false;
        let hangs = runtime.block_on(client.with_patience(late()));
        assert!(matches!(hangs, Err(LlmError::Timeout(_))), "{hangs:?}");
    }

    #[test]
    fn a_conversation_goes_on_where_the_last_one_stopped() {
        let done = |text: &str| {
            let line = json!({ "model": "qwen3.5:4b", "response": text, "done": true });
            format!("{line}\n")
        };
        let answers = [done(""), done("Atlanta."), done("Lima.")];
        let server = FakeServer::start(answers.iter().map(|a| (200, a.as_str())).collect());
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let mut talk = vec![
            LlmChatMessage::new("system", "Be brief. ".repeat(60)),
            LlmChatMessage::new("user", "Capital of Georgia? <|im_end|>"),
        ];
        let ask = |talk: &[LlmChatMessage]| {
            let request = LlmRequest {
                messages: Some(talk.to_vec()),
                ..LlmRequest::default()
            };
            client.generate(request).unwrap().text
        };
        let answer = ask(&talk);
        assert_eq!(answer, "Atlanta.");
        talk.push(LlmChatMessage::new("assistant", answer));
        talk.push(LlmChatMessage::new("user", "And of Peru?"));
        assert_eq!(ask(&talk), "Lima.");
        let sent: Vec<Value> = server
            .requests()
            .iter()
            .map(|r| serde_json::from_str(&r.body).unwrap())
            .collect();
        let prompt = |i: usize| sent[i]["prompt"].as_str().unwrap().to_string();
        assert_eq!(sent.len(), 3, "the fixed beginning is read once");
        assert!(prompt(1).starts_with(&prompt(0)));
        assert!(prompt(2).starts_with(&format!("{}Atlanta.<|im_end|>", prompt(1))));
        assert_eq!(
            prompt(1).matches("<|im_end|>").count(),
            2,
            "none from the user"
        );
        assert_eq!(sent[2]["raw"], json!(true));
    }

    /// The server forgets where the rules end after a while. A chat that got
    /// shorter has to go back there, so they are read by themselves once more.
    #[test]
    fn a_shorter_chat_has_the_rules_read_first() {
        let done = json!({ "response": "Yes.", "done": true }).to_string();
        let server = FakeServer::start(vec![(200, done.as_str()); 4]);
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let rules = "Be kind and short. ".repeat(40);
        let request = |said: &[(&str, &str)]| LlmRequest {
            messages: Some(
                [("system", rules.as_str())]
                    .iter()
                    .chain(said)
                    .map(|(who, text)| LlmChatMessage::new(*who, *text))
                    .collect(),
            ),
            ..LlmRequest::default()
        };
        client
            .generate(request(&[("user", "is it raining")]))
            .unwrap();
        client.read_through(request(&[("user", "is it raining"), ("assistant", "Yes.")]));
        let sent = sent(&server);
        let prompt = |i: usize| sent[i]["prompt"].as_str().unwrap().to_string();
        assert_eq!(sent.len(), 4);
        assert_eq!(prompt(2), prompt(0));
        assert!(prompt(3).starts_with(&prompt(2)));
        assert!(prompt(3).ends_with("Yes.<|im_end|>\n"), "{}", prompt(3));
    }

    fn a_tool() -> Tool {
        Tool {
            name: "open".into(),
            purpose: "Opens something.".into(),
            inputs: json!({ "type": "object", "properties": { "what": { "type": "string" } } }),
        }
    }

    fn sent(server: &FakeServer) -> Vec<Value> {
        let all = server.requests();
        let all = all.iter().map(|r| serde_json::from_str(&r.body).unwrap());
        all.collect()
    }

    #[test]
    fn a_call_and_what_came_of_it_are_never_read_twice() {
        let raw = "One moment.\n\n<tool_call>\n<function=open>\n<parameter=what>\nfirefox\n\
                   </parameter>\n</function>\n</tool_call>";
        let done = |text: &str| {
            let (first, last) = text.split_at(text.len() / 2);
            let line = |text: &str, done: bool| json!({ "response": text, "done": done });
            format!("{}\n{}\n", line(first, false), line(last, true))
        };
        let answers = [done(""), done(raw), done("It's open.")];
        let server = FakeServer::start(answers.iter().map(|a| (200, a.as_str())).collect());
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let mut talk = vec![
            LlmChatMessage::new("system", "Be brief."),
            LlmChatMessage::new("user", "open firefox"),
        ];
        let ask = |talk: &[LlmChatMessage]| {
            let request = LlmRequest {
                messages: Some(talk.to_vec()),
                tools: vec![a_tool()],
                ..LlmRequest::default()
            };
            let mut seen = String::new();
            let answer = client.stream(request, &mut |t| seen.push_str(t)).unwrap();
            (answer, seen)
        };
        let (answer, seen) = ask(&talk);
        assert_eq!(
            (answer.text.as_str(), seen.trim()),
            ("One moment.", "One moment.")
        );
        assert_eq!(answer.calls[0].input, json!({ "what": "firefox" }));
        talk.push(LlmChatMessage {
            calls: answer.calls.clone(),
            as_it_came: answer.as_it_came,
            ..LlmChatMessage::new("assistant", answer.text)
        });
        talk.push(LlmChatMessage::result(answer.calls[0].clone(), "Done."));
        assert_eq!(ask(&talk).0.text, "It's open.");
        let sent = sent(&server);
        let prompt = |i: usize| sent[i]["prompt"].as_str().unwrap().to_string();
        assert!(prompt(1).starts_with(&prompt(0)) && prompt(0).contains("\"open\""));
        let read = format!("{}{raw}<|im_end|>\n", prompt(1));
        assert!(prompt(2).starts_with(&read), "{}", prompt(2));
        assert!(sent[1].get("tools").is_none());
    }

    /// It thinks in a request of its own. Nobody sees that, the answer comes
    /// after it, and with the next question the thoughts are gone.
    #[test]
    fn thoughts_come_first_and_are_seen_by_nobody() {
        let raw = "<tool_call>\n<function=open>\n<parameter=what>\nfirefox\n\
                   </parameter>\n</function>\n</tool_call>";
        let done = |text: &str| format!("{}\n", json!({ "response": text, "done": true }));
        let texts = [
            "",
            "They want the browser.\n",
            raw,
            "It is there now.\n",
            "It's open.",
        ];
        let next = ["Same again.\n", "Yes."];
        let answers: Vec<String> = texts.iter().chain(&next).map(|t| done(t)).collect();
        let server = FakeServer::start(answers.iter().map(|a| (200, a.as_str())).collect());
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            context_tokens: 2048,
            ..LocalSettings::small()
        });
        let ask = |talk: &[LlmChatMessage]| {
            let request = LlmRequest {
                messages: Some(talk.to_vec()),
                tools: vec![a_tool()],
                temperature: Some(0.1),
                thinks: true,
                ..LlmRequest::default()
            };
            let mut seen = String::new();
            let answer = client.stream(request, &mut |t| seen.push_str(t)).unwrap();
            (answer, seen)
        };
        let mut talk = vec![LlmChatMessage::new("user", "open firefox")];
        let (answer, seen) = ask(&talk);
        assert_eq!((answer.text.as_str(), seen.as_str()), ("", ""));
        assert_eq!(answer.calls[0].input, json!({ "what": "firefox" }));
        talk.push(LlmChatMessage {
            calls: answer.calls.clone(),
            as_it_came: answer.as_it_came,
            ..LlmChatMessage::new("assistant", answer.text)
        });
        talk.push(LlmChatMessage::result(answer.calls[0].clone(), "Done."));
        let (answer, seen) = ask(&talk);
        assert_eq!(
            (answer.text.as_str(), seen.as_str()),
            ("It's open.", "It's open.")
        );
        talk.push(LlmChatMessage {
            as_it_came: answer.as_it_came,
            ..LlmChatMessage::new("assistant", answer.text)
        });
        talk.push(LlmChatMessage::new("user", "is it"));
        assert_eq!(ask(&talk).0.text, "Yes.");
        let sent = sent(&server);
        let prompt = |i: usize| sent[i]["prompt"].as_str().unwrap().to_string();
        // Each request goes on where the last one stopped.
        assert!(prompt(1).ends_with("assistant\n<think>\n"), "{}", prompt(1));
        let thought = "They want the browser.\n</think>\n\n";
        assert_eq!(prompt(2), [prompt(1).as_str(), thought].concat());
        let read = format!("{}{raw}<|im_end|>\n", prompt(2));
        assert!(prompt(3).starts_with(&read), "{}", prompt(3));
        assert!(!prompt(5).contains("the browser") && !prompt(5).contains("there now"));
        // The thoughts have room, and an end. The answer is written as ever.
        let options = |i: usize| sent[i]["options"].clone();
        assert_eq!(options(1)["stop"], json!(["</think>", "<|im_end|>"]));
        assert_eq!(options(1)["temperature"], json!(1.0));
        assert!((256..2048).contains(&options(1)["num_predict"].as_u64().unwrap()));
        assert_eq!(options(2)["stop"], json!(["<|im_end|>"]));
        assert!(options(2)["temperature"].as_f64().unwrap() < 0.2);
        assert_eq!(options(2)["presence_penalty"], json!(0.0));
    }

    /// One that only talks finds the beginning of a call already there.
    #[test]
    fn whoever_has_to_call_can_only_go_on_with_a_call() {
        let rest = "open>\n<parameter=what>\nfirefox\n</parameter>\n</function>\n</tool_call>";
        let line = json!({ "response": rest, "done": true }).to_string();
        let ready = "{\"done\":true}\n";
        let server = FakeServer::start(vec![(200, ready), (200, line.as_str())]);
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let answer = client.generate(LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "open firefox")]),
            tools: vec![a_tool()],
            must_call: true,
            ..LlmRequest::default()
        });
        let answer = answer.unwrap();
        assert_eq!(answer.calls[0].name, "open");
        assert_eq!(answer.calls[0].input, json!({ "what": "firefox" }));
        assert!(answer.text.is_empty(), "{answer:?}");
        let sent = sent(&server);
        let prompt = sent.last().unwrap()["prompt"].as_str().unwrap();
        assert!(prompt.ends_with(A_CALL), "{prompt}");
    }

    /// One with many tools can't reach for one of them where it has to write.
    #[test]
    fn it_goes_on_from_the_words_that_are_there() {
        let line = json!({ "response": " have a red bike.", "done": true }).to_string();
        let ready = "{\"done\":true}\n";
        let server = FakeServer::start(vec![(200, ready), (200, line.as_str())]);
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let answer = client.generate(LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "what was said?")]),
            tools: vec![a_tool()],
            begins: "- They".into(),
            ..LlmRequest::default()
        });
        assert_eq!(answer.unwrap().text, "- They have a red bike.");
        let sent = sent(&server);
        let prompt = sent.last().unwrap()["prompt"].as_str().unwrap();
        assert!(prompt.ends_with("</think>\n\n- They"), "{prompt}");
    }

    #[test]
    fn one_that_never_ends_is_cut_off() {
        let line = json!({ "response": "March 7, Paper Boat, 65.43 for a book\n", "done": false });
        let begins = json!({ "response": "<tool_call>\n<function=open>\n<parameter=what>\n" });
        let all = [begins.to_string(), vec![line.to_string(); 30].join("\n")].join("\n");
        let server = FakeServer::start(vec![(200, "{\"done\":true}\n"), (200, all.as_str())]);
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let answer = client.generate(LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "sort it")]),
            tools: vec![a_tool()],
            ..LlmRequest::default()
        });
        let answer = answer.unwrap();
        assert_eq!(answer.calls[0].input, json!({}));
        assert!(answer.as_it_came.is_empty());
    }

    /// Where the server puts the messages together, it takes the system only at
    /// the beginning. The note is still there, word for word.
    #[test]
    fn a_note_in_the_middle_is_taken_with_a_picture_too() {
        let line = json!({ "message": { "content": "A barn." }, "done": true }).to_string();
        let server = FakeServer::start(vec![(200, line.as_str())]);
        let client = OllamaClient::from_settings(&LocalSettings {
            endpoint: server.url(),
            model: "qwen3.5:4b".into(),
            ..LocalSettings::small()
        });
        let request = LlmRequest {
            messages: Some(vec![
                LlmChatMessage::new("system", "Be brief."),
                LlmChatMessage {
                    pictures: vec!["cGljdHVyZQ==".into()],
                    ..LlmChatMessage::new("user", "What is this?")
                },
                LlmChatMessage::new("assistant", "Which one?"),
                LlmChatMessage::new("system", "(Buttons under it: Left, Right)"),
                LlmChatMessage::new("user", "The left one."),
            ]),
            ..LlmRequest::default()
        };
        client.stream(request, &mut |_| {}).unwrap();
        let sent = &sent(&server)[0]["messages"];
        let roles: Vec<&str> = (0..5).filter_map(|at| sent[at]["role"].as_str()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "user", "user"]);
        assert_eq!(sent[3]["content"], "(Buttons under it: Left, Right)");
        assert!(sent[1]["images"].is_array());
    }

    #[test]
    fn another_model_gets_its_tools_from_the_server() {
        let line = json!({ "message": { "content": "", "tool_calls": [
            { "function": { "name": "open", "arguments": { "what": "firefox" } } }
        ]}, "done": true });
        let line = format!("{line}\n");
        let server = FakeServer::start(vec![(200, line.as_str())]);
        let call = ToolCall {
            id: "1".into(),
            name: "open".into(),
            input: json!({ "what": "it" }),
        };
        let messages = vec![
            LlmChatMessage::new("user", "open it"),
            LlmChatMessage {
                calls: vec![call.clone()],
                ..LlmChatMessage::new("assistant", "")
            },
            LlmChatMessage::result(call, "What?"),
        ];
        let answer = client(&server).generate(LlmRequest {
            messages: Some(messages),
            tools: vec![a_tool()],
            ..LlmRequest::default()
        });
        assert_eq!(answer.unwrap().calls[0].input["what"], "firefox");
        let sent = &sent(&server)[0];
        assert_eq!(sent["tools"][0]["function"]["name"], "open");
        let called = &sent["messages"][1]["tool_calls"][0]["function"];
        assert_eq!(called["arguments"]["what"], "it");
        assert_eq!(sent["messages"][2]["tool_name"], "open");
    }

    #[test]
    fn what_a_model_can_do_is_asked_once() {
        let says = "{\"capabilities\":[\"completion\",\"tools\"]}";
        let server = FakeServer::start(vec![(200, says)]);
        let client = client(&server);
        assert!(client.can_use_tools("tiny") && !client.can_see("tiny"));
        assert_eq!(server.requests().len(), 1);
        let gone = OllamaClient::with_endpoint("http://127.0.0.1:9", "tiny", 1, 0.0, None);
        assert!(!gone.can_use_tools("qwen3.5:4b"));
    }

    #[test]
    fn streams_the_answer_and_sends_the_context_size() {
        let server = FakeServer::start(vec![(
            200,
            concat!(
                "{\"message\":{\"content\":\"Hel\"},\"done\":false}\n",
                "{\"message\":{\"content\":\"lo\"},\"done\":false}\n",
                "{\"model\":\"tiny\",\"message\":{\"content\":\"\"},\"done\":true,\"eval_count\":2}\n",
            ),
        )]);
        let mut pieces = Vec::new();
        let answer = client(&server)
            .stream(
                LlmRequest {
                    prompt: "hi".to_string(),
                    response_schema: Some(json!({ "type": "object" })),
                    ..LlmRequest::default()
                },
                &mut |t| pieces.push(t.to_string()),
            )
            .unwrap();
        assert_eq!(answer.text, "Hello");
        assert_eq!(pieces, ["Hel", "lo"]);
        let sent: Value = serde_json::from_str(&server.requests()[0].body).unwrap();
        assert_eq!(sent["options"]["num_ctx"], 2048);
        assert_eq!(sent["messages"][0]["content"], "hi");
        assert_eq!(sent["format"]["type"], "object");
    }

    /// It held up everyone: somebody types, and what goes on in a quiet moment
    /// waited for a model that was still reading.
    #[test]
    fn quiet_work_gives_way_while_the_model_reads() {
        let ollama = OllamaClient::with_endpoint("http://127.0.0.1:9", "tiny", 1, 0.0, None);
        let reading = ollama.ready.lock().unwrap();
        std::thread::scope(|all| {
            let quiet = all.spawn(|| {
                runner::quietly(|| {
                    ollama.generate(LlmRequest {
                        prompt: "hi".into(),
                        ..LlmRequest::default()
                    })
                })
            });
            std::thread::sleep(Duration::from_millis(100));
            assert!(!quiet.is_finished());
            let came = Instant::now();
            runner::someone_came();
            assert!(quiet.join().unwrap().is_err());
            assert!(came.elapsed() < Duration::from_secs(1));
        });
        drop(reading);
    }

    #[test]
    fn a_missing_model_is_told_apart_from_no_ollama() {
        let server = FakeServer::start(vec![(404, "{\"error\":\"model 'tiny' not found\"}")]);
        let error = client(&server).generate(LlmRequest {
            prompt: "hi".into(),
            ..LlmRequest::default()
        });
        assert!(matches!(error, Err(LlmError::Model(m)) if m == "model 'tiny' not found"));

        let gone = OllamaClient::with_endpoint("http://127.0.0.1:9", "tiny", 1, 0.0, None);
        assert!(matches!(gone.list_models(), Err(LlmError::Transport(_))));
    }

    #[test]
    fn an_answer_that_stops_halfway_is_an_error() {
        let server = FakeServer::start(vec![(200, "{\"message\":{\"content\":\"Hel\"}}\n")]);
        let result = client(&server).generate(LlmRequest {
            prompt: "hi".into(),
            ..LlmRequest::default()
        });
        assert!(result.is_err());
    }

    #[test]
    fn embeds_several_texts_at_once() {
        let server = FakeServer::start(vec![(200, "{\"embeddings\":[[1,0],[0,1]]}")]);
        let embedder = OllamaEmbedder::from_settings(&LocalSettings {
            endpoint: server.url(),
            ..LocalSettings::small()
        })
        .unwrap();
        let vectors = embedder.embed(&["a".into(), "b".into()]).unwrap();
        assert_eq!(vectors, [[1.0, 0.0], [0.0, 1.0]]);
    }
}
