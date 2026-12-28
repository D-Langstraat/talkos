//! Ollama backend: models that run on the user's own computer.
//!
//! Implements the `LlmClient` trait from `talkos-core` on Ollama's chat
//! endpoint, and `Embedder` on its embedding endpoint. It only ever talks to
//! the address it is given, which is this computer unless the user says
//! otherwise.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use serde_json::{json, Value};

use talkos_core::core::ai_router::{
    validate_chat_messages, LlmChatMessage, LlmClient, LlmError, LlmRequest, LlmResponse,
};
use talkos_core::core::exec::runner::stopping;
use talkos_core::core::semantic_search::meaning::Embedder;
use talkos_core::core::settings::LocalSettings;

/// Keep the model in memory between questions; loading it is the slow part.
const KEEP_ALIVE: &str = "30m";

pub struct OllamaClient {
    endpoint: String,
    default_model: String,
    default_max_tokens: u32,
    default_temperature: f32,
    default_context_tokens: Option<u32>,
    http: Client,
    /// The longest wait for the next piece of an answer.
    patience: Duration,
    ready: Mutex<Ready>,
    /// Which models can look at a picture, as far as that was asked.
    sees: Mutex<Vec<(String, bool)>>,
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
            .build()
            .expect("failed to build HTTP client for OllamaClient");
        Self {
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            default_model: default_model.into(),
            default_max_tokens,
            default_temperature,
            default_context_tokens: None,
            http,
            patience: timeout.unwrap_or(Duration::from_secs(24 * 60 * 60)),
            ready: Mutex::default(),
            sees: Mutex::default(),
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
        let mut messages: Vec<Value> = messages
            .iter()
            .map(|m| json!({ "role": m.role, "content": m.content }))
            .collect();
        let first = messages.iter_mut().find(|m| m["role"] == "user");
        if let (Some(picture), Some(first)) = (&request.picture, first) {
            first["images"] = json!([picture]);
        }

        let mut options = json!({
            "temperature": request.temperature.unwrap_or(self.default_temperature),
            "num_predict": request.max_tokens.unwrap_or(self.default_max_tokens),
        });
        if let Some(top_p) = request.top_p {
            options["top_p"] = json!(top_p);
        }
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
            // Some models think out loud first. On a processor alone that is
            // a minute of silence, so it is off; other models ignore this.
            "think": false,
            "keep_alive": KEEP_ALIVE,
            "options": options,
        });
        if let Some(schema) = &request.response_schema {
            body["format"] = schema.clone();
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
    fn written_out(&self, request: &LlmRequest) -> Result<Option<(String, Value)>, LlmError> {
        let Some(messages) = request
            .messages
            .as_deref()
            .filter(|_| request.picture.is_none() && knows_chatml(self.model_for(request)))
        else {
            return Ok(None);
        };
        let mut body = self.chat_body(request)?;
        let fixed = messages.iter().take_while(|m| m.role == "system").take(1);
        let beginning: String = fixed.map(chatml).collect();
        let prompt: String = messages.iter().map(chatml).collect();
        body["prompt"] = json!(format!("{prompt}{ANSWER}"));
        body["raw"] = json!(true);
        body["options"]["stop"] =
            json!([request.stop_sequences.clone(), vec![END.into()]].concat());
        if let Some(body) = body.as_object_mut() {
            body.remove("messages");
            body.remove("think");
        }
        Ok(Some((beginning, body)))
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
            .build()
            .map_err(|e| failed(e.to_string()))?;
        let request = http.post(format!("{}{path}", self.endpoint)).json(body);
        let too_long = || LlmError::Timeout("no answer in time".into());
        let answer = async {
            let sent = tokio::time::timeout(self.patience, request.send()).await;
            let mut response = sent.map_err(|_| too_long())?.map_err(connection_error)?;
            let status = response.status();
            if !status.is_success() {
                return Err(refused(status, &response.text().await.unwrap_or_default()));
            }
            let mut rest: Vec<u8> = Vec::new();
            loop {
                let next = tokio::time::timeout(self.patience, response.chunk()).await;
                let piece = next
                    .map_err(|_| too_long())?
                    .map_err(|e| LlmError::Transport(format!("answer cut off: {e}")))?;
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
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PieceMessage {
    content: String,
}

impl LlmClient for OllamaClient {
    fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        self.stream(request, &mut |_| {})
    }

    fn can_see(&self, model: &str) -> bool {
        let known = |all: &Vec<(String, bool)>| {
            let one = all.iter().find(|(name, _)| name == model);
            one.map(|(_, sees)| *sees)
        };
        let mut all = self.sees.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sees) = known(&all) {
            return sees;
        }
        let about = self.post("/api/show", &json!({ "model": model }));
        let Ok(about) = about.and_then(|a| {
            a.json::<Value>()
                .map_err(|e| LlmError::Transport(e.to_string()))
        }) else {
            return false;
        };
        let can = about["capabilities"].as_array();
        let sees = can.is_some_and(|can| can.iter().any(|one| one == "vision"));
        all.push((model.to_string(), sees));
        sees
    }

    fn prepare(&self, request: LlmRequest) {
        if self.sign_of_life().is_err() {
            return;
        }
        if let Ok(Some((beginning, body))) = self.written_out(&request) {
            self.read_ahead(&beginning, &body);
        }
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
        let (path, body) = match self.written_out(&request)? {
            Some((beginning, body)) => {
                self.read_ahead(&beginning, &body);
                ("/api/generate", body)
            }
            None => ("/api/chat", self.chat_body(&request)?),
        };
        let mut text = String::new();
        let mut end = None;
        self.lines(path, &body, &mut |line| {
            let piece: Piece = serde_json::from_str(line)
                .map_err(|e| LlmError::Protocol(format!("unreadable answer from Ollama: {e}")))?;
            if let Some(error) = piece.error {
                return Err(LlmError::Model(error));
            }
            let part = piece.message.content + &piece.response;
            if !part.is_empty() {
                on_text(&part);
                text.push_str(&part);
            }
            let done = piece.done;
            if done {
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
        let Some((model, times, eval_count)) = end else {
            return Err(LlmError::Protocol("the answer ended early".to_string()));
        };
        let [total, load, eval] = times.map(|ns| ns.map(|ns| ns / 1_000_000));
        Ok(LlmResponse {
            model_used: model.unwrap_or_else(|| self.model_for(&request).to_string()),
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            text,
            total_duration_ms: total,
            load_duration_ms: load,
            eval_duration_ms: eval,
            eval_count,
        })
    }
}

const END: &str = "<|im_end|>";

/// How an answer begins when the model is not to think out loud first.
const ANSWER: &str = "<|im_start|>assistant\n<think>\n\n</think>\n\n";

/// Models whose way of writing a conversation is known for sure.
fn knows_chatml(model: &str) -> bool {
    model
        .rsplit('/')
        .next()
        .is_some_and(|name| name.starts_with("qwen3.5"))
}

fn chatml(message: &LlmChatMessage) -> String {
    // Nothing that was read can end a message early or pose as another one.
    let text = message.content.replace("<|", "< |");
    match message.role.as_str() {
        "assistant" => format!("{ANSWER}{text}{END}\n"),
        role => format!("<|im_start|>{role}\n{text}{END}\n"),
    }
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
