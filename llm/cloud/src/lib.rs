//! A model in the cloud, reached only through TalkOS's gate.
//!
//! Works with any service that speaks the common `/chat/completions` format;
//! the address, model and key are the user's own. The `Permit` argument means
//! this code cannot be called without the request having been checked and
//! written to the local ledger first.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use reqwest::blocking::Client;
use serde_json::{json, Value};

use talkos_core::core::ai_router::{LlmError, LlmRequest, LlmResponse};
use talkos_core::core::assistant::gate::{CloudModel, Permit};
use talkos_core::core::exec::runner::stopping;
use talkos_core::core::settings::CloudSettings;

pub struct CloudClient {
    base_url: String,
    host: String,
    model: String,
    key: String,
    http: Client,
}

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
            .timeout(Duration::from_secs(settings.timeout_secs))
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

    fn body(&self, request: &LlmRequest) -> Value {
        let messages: Vec<Value> = match &request.messages {
            Some(messages) => messages
                .iter()
                .map(|m| json!({ "role": m.role, "content": m.content }))
                .collect(),
            None => vec![json!({ "role": "user", "content": request.prompt })],
        };
        let mut body = json!({ "model": self.model, "messages": messages, "stream": true });
        if let Some(max) = request.max_tokens {
            body["max_completion_tokens"] = json!(max);
        }
        if let Some(schema) = &request.response_schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": "answer", "schema": schema }
            });
        }
        body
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
        let response = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(&self.key)
            .json(&self.body(&request))
            .send()
            .map_err(|e| {
                if e.is_timeout() {
                    LlmError::Timeout(format!("{} took too long", self.host))
                } else {
                    LlmError::Transport(format!("can't reach {}", self.host))
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            let body: Value = response.json().unwrap_or_default();
            let detail = body["error"]["message"].as_str().unwrap_or("no details");
            return Err(match status.as_u16() {
                401 | 403 => LlmError::Other(format!("{} didn't accept the key", self.host)),
                429 => LlmError::Other(format!("{} says you've reached a limit", self.host)),
                code => LlmError::Model(format!("{} answered {code}: {detail}", self.host)),
            });
        }

        let mut text = String::new();
        let mut model_used = self.model.clone();
        let mut finished = false;
        for line in BufReader::new(response).lines() {
            let line = line.map_err(|e| LlmError::Transport(format!("answer cut off: {e}")))?;
            if stopping() {
                return Err(LlmError::Transport("stopped".into()));
            }
            let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                finished = true;
                break;
            }
            let piece: Value = serde_json::from_str(data)
                .map_err(|e| LlmError::Protocol(format!("unreadable answer: {e}")))?;
            if let Some(model) = piece["model"].as_str() {
                model_used = model.to_string();
            }
            let choice = &piece["choices"][0];
            if let Some(part) = choice["delta"]["content"]
                .as_str()
                .filter(|p| !p.is_empty())
            {
                on_text(part);
                text.push_str(part);
            }
            finished |= choice["finish_reason"].is_string();
        }
        if !finished {
            return Err(LlmError::Protocol("the answer ended early".to_string()));
        }
        Ok(LlmResponse {
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            model_used,
            text,
            total_duration_ms: None,
            load_duration_ms: None,
            eval_duration_ms: None,
            eval_count: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use talkos_core::core::ai_router::LlmChatMessage;
    use talkos_core::core::assistant::gate::Gate;
    use talkos_core::testing::FakeServer;

    fn settings(url: &str) -> CloudSettings {
        CloudSettings {
            base_url: url.to_string(),
            model: "big".to_string(),
            ..CloudSettings::default()
        }
    }

    /// The only way in is the gate, so that is how it is tested.
    fn ask(server: &FakeServer, pieces: &mut Vec<String>) -> Result<LlmResponse, String> {
        let dir = tempfile_dir();
        let gate = Gate::at(dir.join("cloud.jsonl"));
        let client = CloudClient::from_settings(&settings(&server.url()), Some("k".into()));
        let cloud: Arc<dyn CloudModel> = Arc::new(client.unwrap());
        let request = LlmRequest {
            messages: Some(vec![LlmChatMessage::new("user", "hi")]),
            ..LlmRequest::default()
        };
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

    #[test]
    fn problems_are_told_apart_and_never_show_the_key() {
        let server = FakeServer::start(vec![
            (401, "{\"error\":{\"message\":\"bad key k\"}}"),
            (429, "{}"),
            (
                200,
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            ),
        ]);
        assert!(ask(&server, &mut Vec::new())
            .unwrap_err()
            .contains("didn't accept the key"));
        assert!(ask(&server, &mut Vec::new()).unwrap_err().contains("limit"));
        assert!(ask(&server, &mut Vec::new())
            .unwrap_err()
            .contains("ended early"));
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
