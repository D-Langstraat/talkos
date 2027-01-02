//! A model in the cloud, reached only through TalkOS's gate.
//!
//! Works with any service that speaks the common `/chat/completions` format;
//! the address, model and key are the user's own. The most widely used one
//! lets a model that thinks first call tools only in its newer format,
//! `/responses`, so a question with tools goes there in that one. The `Permit` argument means
//! this code cannot be called without the request having been checked and
//! written to the local ledger first.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use serde_json::{json, Value};

use talkos_core::core::ai_router::sent::handed_over;
use talkos_core::core::ai_router::{LlmChatMessage, LlmError, LlmRequest, LlmResponse, ToolCall};
use talkos_core::core::assistant::gate::{CloudModel, Permit};
use talkos_core::core::exec::runner::stopping;
use talkos_core::core::settings::CloudSettings;
use talkos_core::core::tts::openai_backend::Trouble;

/// The most widely used service of this kind. Others may not know its extras.
const OPENAI: &str = "api.openai.com";

/// Models that think first write that down too, out of sight. It counts as
/// part of the answer, so a tight limit leaves nothing of the answer itself.
const ROOM_TO_THINK: u32 = 25_000;
/// For a model I don't know, which may refuse more than it can write.
const SOME_ROOM: u32 = 8_000;

#[derive(Clone)]
pub struct CloudClient {
    base_url: String,
    host: String,
    model: String,
    key: String,
    http: Client,
}

/// Nobody waits as long for a network that isn't there.
const REACHED_WITHIN: Duration = Duration::from_secs(10);

impl CloudClient {
    /// `None` until the user has given a model and a key.
    pub fn from_settings(settings: &CloudSettings, key: Option<String>) -> Option<Self> {
        let key = key?;
        let model = settings.model.trim().to_string();
        let base_url = settings.base_url.trim().trim_end_matches('/').to_string();
        let url = reqwest::Url::parse(&base_url).ok()?;
        let host = url.host_str()?.to_string();
        // A key must not cross a network in the clear.
        let safe = url.scheme() == "https" || matches!(host.as_str(), "localhost" | "127.0.0.1");
        if model.is_empty() || !safe {
            return None;
        }
        let http = Client::builder()
            // How long it may say nothing: one that thinks is quiet for a while.
            .timeout(Duration::from_secs(settings.timeout_secs))
            .connect_timeout(REACHED_WITHIN)
            // A redirect could carry the question to a computer the user
            // never named.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?;
        Some(Self {
            base_url,
            host,
            model,
            key,
            http,
        })
    }

    /// The lines of the answer as they come. Who stops listening ends it.
    fn lines(&self, path: &'static str, body: Value) -> Receiver<Result<String, LlmError>> {
        let (tell, lines) = channel();
        let asker = self.clone();
        std::thread::spawn(move || match asker.send(path, &body) {
            Err(e) => drop(tell.send(Err(e))),
            Ok(response) => {
                for line in BufReader::new(response).lines() {
                    let line =
                        line.map_err(|e| LlmError::Transport(format!("answer cut off: {e}")));
                    if tell.send(line).is_err() {
                        return;
                    }
                }
            }
        });
        lines
    }

    fn send(&self, path: &str, body: &Value) -> Result<Response, LlmError> {
        let response = self
            .http
            .post(format!("{}/{path}", self.base_url))
            .bearer_auth(&self.key)
            .json(body)
            .send()
            .map_err(|e| {
                if e.is_timeout() && !e.is_connect() {
                    LlmError::Timeout(format!("{} took too long", self.host))
                } else {
                    LlmError::Transport(format!("can't reach {}", self.host))
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            let body: Value = response.json().unwrap_or_default();
            let code = body["error"]["code"].as_str().unwrap_or_default();
            return Err(match status.as_u16() {
                401 => LlmError::Service(Trouble::WrongKey),
                403 => LlmError::Service(Trouble::NotAllowed),
                429 if !matches!(Trouble::from_code(code, ""), Trouble::NoBalance) => {
                    let much = format!("{} says that's too much at once", self.host);
                    LlmError::Service(Trouble::Other(much))
                }
                _ => self.trouble(&body["error"]),
            });
        }
        Ok(response)
    }

    /// What the service says went wrong, in our words where they are known.
    fn trouble(&self, error: &Value) -> LlmError {
        let detail = error["message"].as_str().unwrap_or("no details");
        let code = error["code"].as_str().unwrap_or_default();
        LlmError::Service(match Trouble::from_code(code, detail) {
            Trouble::Other(_) => Trouble::Other(format!("{} said: {detail}", self.host)),
            known => known,
        })
    }

    /// How much it may write, with room for the thoughts that nobody sees.
    fn room(&self, request: &LlmRequest) -> Option<u32> {
        let usual = self.model == CloudSettings::USUAL_MODEL;
        let more = if usual { ROOM_TO_THINK } else { SOME_ROOM };
        request.max_tokens.map(|max| max + more)
    }

    fn does_not_think(&self, request: &LlmRequest) -> bool {
        request.quick && self.model == CloudSettings::USUAL_MODEL
    }

    fn body(&self, request: &LlmRequest) -> Value {
        let mut messages: Vec<Value> = match &request.messages {
            Some(messages) => messages.iter().map(as_message).collect(),
            None => vec![json!({ "role": "user", "content": request.prompt })],
        };
        let first = messages.iter_mut().find(|m| m["role"] == "user");
        if let Some(first) = first.filter(|_| !request.pictures.is_empty()) {
            let text = first["content"].as_str().unwrap_or_default().to_string();
            first["content"] = with_pictures(&text, &request.pictures);
        }
        let mut body = json!({ "model": self.model, "messages": messages, "stream": true });
        if let Some(room) = self.room(request) {
            body["max_completion_tokens"] = json!(room);
        }
        if self.host == OPENAI {
            // Whether they keep a copy otherwise depends on the account.
            body["store"] = json!(false);
            // What it wrote, thoughts included, to know what that costs.
            body["stream_options"] = json!({ "include_usage": true });
        }
        if self.does_not_think(request) {
            body["reasoning_effort"] = json!("none");
        }
        if let Some(schema) = &request.response_schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": "answer", "schema": schema }
            });
        }
        if !request.tools.is_empty() {
            let each = request.tools.iter().map(|tool| {
                json!({ "type": "function", "function": {
                    "name": tool.name, "description": tool.purpose, "parameters": tool.inputs,
                }})
            });
            body["tools"] = each.collect();
            if request.must_call {
                body["tool_choice"] = json!("required");
            }
        }
        body
    }

    /// The same in the newer format of the most widely used service.
    fn newer_body(&self, request: &LlmRequest) -> Value {
        let input: Vec<Value> = match &request.messages {
            Some(messages) => messages.iter().flat_map(as_items).collect(),
            None => vec![json!({ "role": "user", "content": request.prompt })],
        };
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function", "name": tool.name, "description": tool.purpose,
                    "parameters": tool.inputs, "strict": false,
                })
            })
            .collect();
        let mut body = json!({
            "model": self.model, "input": input, "tools": tools, "stream": true,
            "store": false,
            // They keep nothing, so what it thought goes along with the
            // results, in a form that only they can read.
            "include": ["reasoning.encrypted_content"],
        });
        if request.must_call && !request.tools.is_empty() {
            body["tool_choice"] = json!("required");
        }
        if let Some(room) = self.room(request) {
            body["max_output_tokens"] = json!(room);
        }
        if self.does_not_think(request) {
            body["reasoning"] = json!({ "effort": "none" });
        }
        body
    }

    fn is_newer(&self, request: &LlmRequest) -> bool {
        self.host == OPENAI && !request.tools.is_empty()
    }
}

fn as_an_address(picture: &str) -> String {
    format!("data:image/jpeg;base64,{picture}")
}

fn with_pictures(text: &str, pictures: &[String]) -> Value {
    let mut parts = vec![json!({ "type": "text", "text": text })];
    for picture in pictures {
        let address = json!({ "url": as_an_address(picture) });
        parts.push(json!({ "type": "image_url", "image_url": address }));
    }
    json!(parts)
}

fn as_message(message: &LlmChatMessage) -> Value {
    let mut one = json!({ "role": message.role, "content": message.content });
    if !message.pictures.is_empty() {
        one["content"] = with_pictures(&message.content, &message.pictures);
    }
    if !message.calls.is_empty() {
        let each = message.calls.iter().map(|call| {
            json!({ "id": call.id, "type": "function", "function": {
                "name": call.name, "arguments": call.input.to_string(),
            }})
        });
        one["tool_calls"] = each.collect();
    }
    if let Some(call) = &message.result_of {
        one["tool_call_id"] = json!(call.id);
    }
    one
}

/// One message is one or more items there: what it says, and each call.
fn as_items(message: &LlmChatMessage) -> Vec<Value> {
    if let Some(call) = &message.result_of {
        let output = json!({
            "type": "function_call_output", "call_id": call.id, "output": message.content,
        });
        return vec![output];
    }
    if !message.as_it_came.is_empty() {
        return message.as_it_came.clone();
    }
    let mut items = Vec::new();
    if !message.pictures.is_empty() {
        let mut parts = vec![json!({ "type": "input_text", "text": message.content })];
        for picture in &message.pictures {
            parts.push(json!({ "type": "input_image", "image_url": as_an_address(picture) }));
        }
        items.push(json!({ "role": message.role, "content": parts }));
    } else if !message.content.is_empty() {
        items.push(json!({ "role": message.role, "content": message.content }));
    }
    items.extend(message.calls.iter().map(|call| {
        json!({
            "type": "function_call", "call_id": call.id, "name": call.name,
            "arguments": call.input.to_string(),
        })
    }));
    items
}

/// What was written to call one. Nonsense is handed on as it is, and whoever
/// runs the tool says what was wrong with it.
fn input_of(written: &str) -> Value {
    match written.trim() {
        "" => json!({}),
        written => serde_json::from_str(written).unwrap_or_else(|_| json!(written)),
    }
}

/// An answer as it comes in.
#[derive(Default)]
struct Coming {
    text: String,
    model: Option<String>,
    calls: Vec<(ToolCall, String)>,
    as_it_came: Vec<Value>,
    finished: bool,
    /// Tokens that it wrote, where the service counts them.
    wrote: Option<u64>,
    /// The same for what it read.
    read: Option<u64>,
}

impl Coming {
    /// One piece in the common format.
    fn piece(&mut self, piece: &Value, on_text: &mut dyn FnMut(&str)) {
        if let Some(model) = piece["model"].as_str() {
            self.model = Some(model.to_string());
        }
        let choice = &piece["choices"][0];
        self.says(&choice["delta"]["content"], on_text);
        for call in choice["delta"]["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let at = call["index"].as_u64().unwrap_or(0) as usize;
            while self.calls.len() <= at.min(63) {
                self.calls.push(Default::default());
            }
            let (one, written) = &mut self.calls[at.min(63)];
            if let Some(id) = call["id"].as_str() {
                one.id = id.to_string();
            }
            let function = &call["function"];
            one.name
                .push_str(function["name"].as_str().unwrap_or_default());
            written.push_str(function["arguments"].as_str().unwrap_or_default());
        }
        self.finished |= choice["finish_reason"].is_string();
        self.wrote = piece["usage"]["completion_tokens"].as_u64().or(self.wrote);
        self.read = piece["usage"]["prompt_tokens"].as_u64().or(self.read);
    }

    /// One event in the newer one.
    fn event(&mut self, event: &Value, on_text: &mut dyn FnMut(&str)) -> Result<(), Value> {
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" | "response.refusal.delta" => {
                self.says(&event["delta"], on_text);
            }
            "response.output_item.done" => {
                let item = &event["item"];
                if item["type"] == "function_call" {
                    let word = |name: &str| item[name].as_str().unwrap_or_default().to_string();
                    let call = ToolCall {
                        id: word("call_id"),
                        name: word("name"),
                        input: Value::Null,
                    };
                    self.calls.push((call, word("arguments")));
                }
                self.as_it_came.push(item.clone());
            }
            "response.completed" | "response.incomplete" => {
                self.model = event["response"]["model"].as_str().map(str::to_string);
                self.wrote = event["response"]["usage"]["output_tokens"].as_u64();
                self.read = event["response"]["usage"]["input_tokens"].as_u64();
                self.finished = true;
            }
            "response.failed" => return Err(event["response"]["error"].clone()),
            "error" => return Err(event.clone()),
            _ => {}
        }
        Ok(())
    }

    fn says(&mut self, part: &Value, on_text: &mut dyn FnMut(&str)) {
        if let Some(part) = part.as_str().filter(|part| !part.is_empty()) {
            on_text(part);
            self.text.push_str(part);
        }
    }
}

impl CloudModel for CloudClient {
    fn model(&self) -> &str {
        &self.model
    }

    fn host(&self) -> &str {
        &self.host
    }

    fn ask(
        &self,
        _permit: &Permit,
        request: LlmRequest,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse, LlmError> {
        let mut coming = Coming::default();
        let newer = self.is_newer(&request);
        let witness = request.witness.clone().unwrap_or_default();
        witness.sends(handed_over(&request));
        let lines = match newer {
            true => self.lines("responses", self.newer_body(&request)),
            false => self.lines("chat/completions", self.body(&request)),
        };
        while !(newer && coming.finished) {
            // A model that thinks first says nothing for a while, and Esc
            // counts then too.
            if stopping() {
                return Err(LlmError::Transport("stopped".into()));
            }
            let line = match lines.recv_timeout(Duration::from_millis(50)) {
                Ok(line) => line?,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                coming.finished = true;
                break;
            }
            let piece: Value = serde_json::from_str(data)
                .map_err(|e| LlmError::Protocol(format!("unreadable answer: {e}")))?;
            match newer {
                true => coming
                    .event(&piece, on_text)
                    .map_err(|error| self.trouble(&error))?,
                false => coming.piece(&piece, on_text),
            }
        }
        if !coming.finished {
            return Err(LlmError::Protocol("the answer ended early".to_string()));
        }
        witness.counted(coming.read.and_then(|count| count.try_into().ok()));
        let calls = coming.calls.into_iter();
        let calls: Vec<ToolCall> = calls
            .filter(|(call, _)| !call.name.is_empty())
            .map(|(call, written)| ToolCall {
                input: input_of(&written),
                ..call
            })
            .collect();
        if coming.text.trim().is_empty() && calls.is_empty() {
            return Err(LlmError::Protocol("the answer was empty".to_string()));
        }
        Ok(LlmResponse {
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            model_used: coming.model.unwrap_or_else(|| self.model.clone()),
            text: coming.text,
            calls,
            as_it_came: coming.as_it_came,
            eval_count: coming.wrote.and_then(|count| count.try_into().ok()),
            ..LlmResponse::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use talkos_core::core::ai_router::Tool;
    use talkos_core::core::assistant::gate::Gate;
    use talkos_core::testing::FakeServer;

    fn settings(url: &str) -> CloudSettings {
        CloudSettings {
            base_url: url.to_string(),
            model: "big".to_string(),
            ..CloudSettings::default()
        }
    }

    #[test]
    fn they_are_asked_not_to_keep_it_and_to_be_quick_with_small_things() {
        let settings = CloudSettings {
            model: CloudSettings::USUAL_MODEL.into(),
            ..CloudSettings::default()
        };
        let client = CloudClient::from_settings(&settings, Some("k".into())).unwrap();
        let mut request = LlmRequest {
            max_tokens: Some(20),
            ..LlmRequest::default()
        };
        let body = client.body(&request);
        assert_eq!(body["store"], json!(false));
        assert_eq!(body["max_completion_tokens"], json!(20 + ROOM_TO_THINK));
        assert!(body.get("reasoning_effort").is_none());
        request.quick = true;
        assert_eq!(client.body(&request)["reasoning_effort"], json!("none"));
    }

    /// The only way in is the gate, so that is how it is tested.
    fn ask(server: &FakeServer, pieces: &mut Vec<String>) -> Result<LlmResponse, String> {
        let request = LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "hi")]),
            ..LlmRequest::default()
        };
        ask_this(server, request, pieces)
    }

    fn ask_this(
        server: &FakeServer,
        request: LlmRequest,
        pieces: &mut Vec<String>,
    ) -> Result<LlmResponse, String> {
        let dir = tempfile_dir();
        let gate = Gate::at(dir.join("cloud.jsonl"));
        let client = CloudClient::from_settings(&settings(&server.url()), Some("k".into()));
        let cloud: Arc<dyn CloudModel> = Arc::new(client.unwrap());
        gate.send(&cloud, request, &[], false, &mut |t| pieces.push(t.into()))
            .map_err(|e| format!("{e:?}"))
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let unique = format!(
            "talkos-cloud-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        std::env::temp_dir().join(unique)
    }

    #[test]
    fn streams_the_answer() {
        let server = FakeServer::start(vec![(
            200,
            "data: {\"model\":\"big-1\",\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\ndata: [DONE]\n\n",
        )]);
        let mut pieces = Vec::new();
        let answer = ask(&server, &mut pieces).unwrap();
        assert_eq!(answer.text, "Hello");
        assert_eq!(answer.model_used, "big-1");
        assert_eq!(pieces, ["Hel", "lo"]);
        let request = &server.requests()[0];
        assert_eq!(request.line, "POST /chat/completions");
        assert!(request
            .headers
            .iter()
            .any(|h| h.eq_ignore_ascii_case("authorization: bearer k")));
    }

    fn with_a_tool(messages: Vec<LlmChatMessage>) -> LlmRequest {
        LlmRequest {
            messages: Some(messages),
            tools: vec![Tool {
                name: "add".into(),
                purpose: "Adds two numbers.".into(),
                inputs: json!({ "type": "object", "properties": {} }),
            }],
            ..LlmRequest::default()
        }
    }

    fn a_call() -> ToolCall {
        ToolCall {
            id: "c1".into(),
            name: "add".into(),
            input: json!({ "a": 2 }),
        }
    }

    #[test]
    fn a_call_comes_in_pieces_and_goes_back_with_its_result() {
        let server = FakeServer::start(vec![(
            200,
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"add\",\"arguments\":\"\"}}]}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"a\\\":\"}}]}}]}\n\n\
             data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"2}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\ndata: [DONE]\n\n",
        )]);
        let answer = ask_this(
            &server,
            with_a_tool(vec![LlmChatMessage::new("user", "hi")]),
            &mut Vec::new(),
        );
        assert_eq!(answer.unwrap().calls, [a_call()]);

        let client = CloudClient::from_settings(&settings("https://a.example"), Some("k".into()));
        let client = client.unwrap();
        let mut turn = LlmChatMessage::new("assistant", "");
        turn.calls = vec![a_call()];
        let request = with_a_tool(vec![turn, LlmChatMessage::result(a_call(), "4")]);
        let body = client.body(&request);
        assert_eq!(body["tools"][0]["function"]["name"], "add");
        let call = &body["messages"][0]["tool_calls"][0];
        assert_eq!(call["function"]["arguments"], "{\"a\":2}");
        assert_eq!(body["messages"][1]["tool_call_id"], "c1");
        assert_eq!(body["messages"][1]["role"], "tool");
    }

    #[test]
    fn the_newer_format_is_for_tools_at_the_one_service_that_wants_it() {
        let settings = CloudSettings {
            model: CloudSettings::USUAL_MODEL.into(),
            ..CloudSettings::default()
        };
        let client = CloudClient::from_settings(&settings, Some("k".into())).unwrap();
        let mut picture = LlmChatMessage::new("user", "what is it?");
        picture.pictures = vec!["AAAA".into()];
        let mut turn = LlmChatMessage::new("assistant", "");
        turn.calls = vec![a_call()];
        let mut request = with_a_tool(vec![
            LlmChatMessage::new("system", "be kind"),
            picture,
            turn,
            LlmChatMessage::result(a_call(), "4"),
        ]);
        request.max_tokens = Some(20);
        assert!(client.is_newer(&request));
        let body = client.newer_body(&request);
        assert_eq!(body["store"], json!(false));
        assert_eq!(body["tools"][0]["name"], "add");
        assert_eq!(body["max_output_tokens"], json!(20 + ROOM_TO_THINK));
        let input = &body["input"];
        assert_eq!(input[0]["role"], "system");
        assert_eq!(input[1]["content"][1]["type"], "input_image");
        assert_eq!(input[2]["type"], "function_call");
        assert_eq!(input[2]["arguments"], "{\"a\":2}");
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[3]["call_id"], "c1");
        // While it is at it, its own words go back as they came.
        request.messages.as_mut().unwrap()[2].as_it_came = vec![json!({ "type": "reasoning" })];
        assert_eq!(client.newer_body(&request)["input"][2]["type"], "reasoning");
        // Words alone aren't enough any more.
        assert!(client.newer_body(&request).get("tool_choice").is_none());
        assert!(client.body(&request).get("tool_choice").is_none());
        request.must_call = true;
        assert_eq!(client.newer_body(&request)["tool_choice"], "required");
        assert_eq!(client.body(&request)["tool_choice"], "required");
        request.tools.clear();
        assert!(client.body(&request).get("tool_choice").is_none());
        assert!(!client.is_newer(&request));
    }

    #[test]
    fn the_events_of_the_newer_format_are_read() {
        let mut coming = Coming::default();
        let mut shown = String::new();
        for event in [
            json!({ "type": "response.created" }),
            json!({ "type": "response.output_item.done", "item": { "type": "reasoning", "id": "r1" } }),
            json!({ "type": "response.output_text.delta", "delta": "One " }),
            json!({ "type": "response.output_text.delta", "delta": "moment." }),
            json!({ "type": "response.output_item.done", "item": {
                "type": "function_call", "id": "f1", "call_id": "c1", "name": "add",
                "arguments": "{\"a\":2}" } }),
            json!({ "type": "response.completed", "response": {
                "model": "big-2", "usage": { "output_tokens": 70 } } }),
        ] {
            let read = coming.event(&event, &mut |t| shown.push_str(t));
            read.unwrap();
        }
        assert!(coming.finished);
        assert_eq!(
            (shown.as_str(), coming.text.as_str()),
            ("One moment.", "One moment.")
        );
        assert_eq!(coming.model.as_deref(), Some("big-2"));
        assert_eq!(coming.as_it_came.len(), 2);
        assert_eq!(coming.wrote, Some(70));
        // The other format counts after the last word, in a piece without any.
        let count = json!({ "choices": [], "usage": { "completion_tokens": 8 } });
        coming.piece(&count, &mut |_| {});
        assert_eq!(coming.wrote, Some(8));
        assert_eq!(coming.calls[0].0.id, "c1");
        let failed = json!({ "type": "response.failed", "response": { "error": { "code": "x" } } });
        assert!(coming.event(&failed, &mut |_| {}).is_err());
    }

    #[test]
    fn problems_are_told_apart_and_never_show_the_key() {
        let server = FakeServer::start(vec![
            (401, "{\"error\":{\"message\":\"bad key k\"}}"),
            (429, "{}"),
            (429, "{\"error\":{\"code\":\"insufficient_quota\"}}"),
            // It thought until there was no room left for an answer.
            (
                200,
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
            ),
            (
                200,
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            ),
        ]);
        for says in [
            "WrongKey",
            "too much at once",
            "NoBalance",
            "was empty",
            "ended early",
        ] {
            let why = ask(&server, &mut Vec::new()).unwrap_err();
            assert!(why.contains(says) && !why.contains("bad key"), "{why}");
        }
    }

    #[test]
    fn stays_off_until_it_is_set_up_safely() {
        let good = settings("https://api.example.com/v1");
        assert!(CloudClient::from_settings(&good, None).is_none());
        assert!(CloudClient::from_settings(&good, Some("k".into())).is_some());
        let open = settings("http://api.example.com/v1");
        assert!(CloudClient::from_settings(&open, Some("k".into())).is_none());
        let nameless = CloudSettings {
            model: String::new(),
            ..good
        };
        assert!(CloudClient::from_settings(&nameless, Some("k".into())).is_none());
    }
}
