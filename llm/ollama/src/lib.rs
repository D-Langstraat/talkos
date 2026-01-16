// ============================================================================
// File: talkos-llm-ollama/src/lib.rs
// Module: Ollama-backed LLM Client for TalkOS
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This crate provides an implementation of the LlmClient trait defined in
// talkos-core, using a local Ollama server as the backend.
//
// Responsibilities:
//   - Translate LlmRequest into Ollama's /api/generate JSON payload.
//   - Perform a blocking HTTP POST to http://localhost:11434.
//   - Parse the JSON response into LlmResponse.
//   - Map network and protocol failures into LlmError.
//
// talkos-core remains free of HTTP and vendor logic; only this crate knows
// that Ollama is being used as the local LLM runtime.
// ============================================================================

use std::time::Duration;

use log::{debug, error};
use reqwest::blocking::Client as HttpClient;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use talkos_core::core::ai_router::{LlmClient, LlmError, LlmRequest, LlmResponse, validate_chat_messages};

// ============================================================================
// Ollama Client Type
// ============================================================================

/// Configuration and HTTP client for talking to a local Ollama instance.
///
/// By default, Ollama listens on http://localhost:11434, but a custom
/// endpoint can be provided if needed (for example when running inside a
/// container or behind a reverse proxy).
pub struct OllamaClient {
    /// Base URL for the Ollama server, for example:
    ///   "http://localhost:11434"
    endpoint: String,

    /// Default model name to use when LlmRequest::model is None.
    /// For example: "mistral" for Mistral 7B Instruct.
    default_model: String,

    /// Default maximum number of tokens to generate when LlmRequest::max_tokens
    /// is None.
    default_max_tokens: u32,

    /// Default temperature to apply when LlmRequest::temperature is None.
    default_temperature: f32,

    /// Underlying HTTP client used for all requests to Ollama.
    http_client: HttpClient,
}

impl OllamaClient {
    /// Create a new OllamaClient using the standard local endpoint and
    /// a default model name.
    ///
    /// Examples:
    ///
    ///   let client = OllamaClient::new("mistral");
    ///
    pub fn new(default_model: impl Into<String>) -> Self {
        Self::with_endpoint(
            "http://localhost:11434",
            default_model,
            256,
            0.0,
            Some(Duration::from_secs(60)),
        )
    }

    /// Create a new OllamaClient with a custom endpoint, default model,
    /// default max_tokens, default temperature, and optional timeout.
    ///
    /// This keeps configuration flexible for different environments while
    /// still providing a simple constructor above for common cases.
    pub fn with_endpoint(
        endpoint: impl Into<String>,
        default_model: impl Into<String>,
        default_max_tokens: u32,
        default_temperature: f32,
        timeout: Option<Duration>,
    ) -> Self {
        let mut builder = HttpClient::builder();

        if let Some(t) = timeout {
            builder = builder.timeout(t);
        }

        let http_client = builder
            .build()
            .expect("failed to build HTTP client for OllamaClient");

        OllamaClient {
            endpoint: endpoint.into(),
            default_model: default_model.into(),
            default_max_tokens,
            default_temperature,
            http_client,
        }
    }

    /// Build the full URL to the /api/generate endpoint based on the
    /// configured endpoint.
    fn generate_url(&self) -> String {
        let base = self.endpoint.trim_end_matches('/');
        format!("{}/api/generate", base)
    }

    /// Build the full URL to the /api/chat endpoint
    fn chat_url(&self) -> String {
        let base = self.endpoint.trim_end_matches('/');
        format!("{}/api/chat", base)
    }

    /// Helper to choose the effective model for a request.
    fn pick_model(&self, request: &LlmRequest) -> String {
        match &request.model {
            Some(name) if !name.is_empty() => name.clone(),
            _ => self.default_model.clone(),
        }
    }

    /// Helper to choose max_tokens for a request.
    fn pick_max_tokens(&self, request: &LlmRequest) -> u32 {
        request.max_tokens.unwrap_or(self.default_max_tokens)
    }

    /// Helper to choose temperature for a request.
    fn pick_temperature(&self, request: &LlmRequest) -> f32 {
        request.temperature.unwrap_or(self.default_temperature)
    }

    /// Convert a high-level LlmRequest into the JSON payload expected by
    /// Ollama's /api/generate endpoint.
    fn build_generate_body<'a>(
        &self,
        request: &'a LlmRequest,
    ) -> OllamaGenerateRequest<'a> {
        let model = self.pick_model(request);
        let max_tokens = self.pick_max_tokens(request);
        let temperature = self.pick_temperature(request);

        let options = OllamaOptions {
            temperature,
            num_predict: max_tokens,
            top_p: request.top_p,
            stop: if request.stop_sequences.is_empty() {
                None
            } else {
                Some(request.stop_sequences.clone())
            },
        };

        OllamaGenerateRequest {
            model,
            prompt: &request.prompt,
            stream: false, // streaming is not yet handled by this client
            options,
        }
    }

    /// Convert an LlmRequest with messages into the JSON payload for Ollama /api/chat
    fn build_chat_body(&self, request: &LlmRequest) -> Result<OllamaChatRequest, LlmError> {
        let messages = request.messages.as_ref().ok_or_else(|| {
            LlmError::Other("build_chat_body called without messages".to_string())
        })?;

        // Validate messages before sending (returns LlmError directly)
        validate_chat_messages(messages)?;

        let model = self.pick_model(request);
        let max_tokens = self.pick_max_tokens(request);
        let temperature = self.pick_temperature(request);

        // Chat mode does not support stop sequences
        let options = OllamaOptions {
            temperature,
            num_predict: max_tokens,
            top_p: request.top_p,
            stop: None,
        };

        let ollama_messages: Vec<OllamaChatMessage> = messages
            .iter()
            .map(|m| OllamaChatMessage {
                role: m.role.clone(),
                content: m.content.clone(),
            })
            .collect();

        Ok(OllamaChatRequest {
            model,
            messages: ollama_messages,
            stream: false,
            options,
        })
    }

    /// Perform the actual HTTP POST to Ollama and decode the response into
    /// an LlmResponse.
    fn send_generate(
        &self,
        request: LlmRequest,
    ) -> Result<LlmResponse, LlmError> {
        if request.stream {
            // Streaming is not implemented yet. This explicit check avoids
            // surprising behavior if callers accidentally set stream = true.
            return Err(LlmError::Other(
                "streaming generation is not implemented in OllamaClient".to_string(),
            ));
        }

        let url = self.generate_url();
        debug!("OllamaClient sending request to {}", url);

        let body = self.build_generate_body(&request);

        let response = self
            .http_client
            .post(&url)
            .json(&body)
            .send()
            .map_err(|err| {
                if err.is_timeout() {
                    error!("OllamaClient timeout: {}", err);
                    LlmError::Timeout(format!("timeout talking to Ollama: {}", err))
                } else {
                    error!("OllamaClient transport error: {}", err);
                    LlmError::Transport(format!("error talking to Ollama: {}", err))
                }
            })?;

        let status = response.status();

        if !status.is_success() {
            let status_code = status.as_u16();
            let text = response.text().unwrap_or_default();

            error!(
                "OllamaClient non-success status {} with body: {}",
                status_code, text
            );

            // Rough categorization of common error classes.
            return if status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST {
                Err(LlmError::Model(format!(
                    "ollama reported a model or request error (status {}): {}",
                    status_code, text
                )))
            } else {
                Err(LlmError::Transport(format!(
                    "ollama HTTP error (status {}): {}",
                    status_code, text
                )))
            };
        }

        let parsed: OllamaGenerateResponse = response.json().map_err(|err| {
            error!("OllamaClient failed to parse response JSON: {}", err);
            LlmError::Protocol(format!("invalid JSON from Ollama: {}", err))
        })?;

        // Ollama durations are reported in nanoseconds. Convert to
        // milliseconds for the LlmResponse.
        let total_duration_ms = parsed.total_duration.map(|ns| ns / 1_000_000);
        let load_duration_ms = parsed.load_duration.map(|ns| ns / 1_000_000);
        let eval_duration_ms = parsed.eval_duration.map(|ns| ns / 1_000_000);

        // Compute model_used before moving fields out of request so we do not
        // borrow a partially moved value.
        let model_used = parsed
            .model
            .unwrap_or_else(|| self.pick_model(&request));

        let response = LlmResponse {
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            model_used,
            text: parsed.response.unwrap_or_default(),
            total_duration_ms,
            load_duration_ms,
            eval_duration_ms,
            eval_count: parsed.eval_count,
        };

        Ok(response)
    }

    /// Perform HTTP POST to Ollama /api/chat and decode the response
    fn send_chat(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        if request.stream {
            return Err(LlmError::Other(
                "streaming chat is not implemented in OllamaClient".to_string(),
            ));
        }

        let url = self.chat_url();
        debug!("OllamaClient sending chat request to {}", url);

        let body = self.build_chat_body(&request)?;

        let response = self
            .http_client
            .post(&url)
            .json(&body)
            .send()
            .map_err(|err| {
                if err.is_timeout() {
                    error!("OllamaClient chat timeout: {}", err);
                    LlmError::Timeout(format!("timeout talking to Ollama chat: {}", err))
                } else {
                    error!("OllamaClient chat transport error: {}", err);
                    LlmError::Transport(format!("error talking to Ollama chat: {}", err))
                }
            })?;

        let status = response.status();

        if !status.is_success() {
            let status_code = status.as_u16();
            let text = response.text().unwrap_or_default();

            error!(
                "OllamaClient chat non-success status {} with body: {}",
                status_code, text
            );

            return if status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST {
                Err(LlmError::Model(format!(
                    "ollama chat reported a model or request error (status {}): {}",
                    status_code, text
                )))
            } else {
                Err(LlmError::Transport(format!(
                    "ollama chat HTTP error (status {}): {}",
                    status_code, text
                )))
            };
        }

        let parsed: OllamaChatResponse = response.json().map_err(|err| {
            error!("OllamaClient failed to parse chat response JSON: {}", err);
            LlmError::Protocol(format!("invalid JSON from Ollama chat: {}", err))
        })?;

        // Ollama durations are reported in nanoseconds
        let total_duration_ms = parsed.total_duration.map(|ns| ns / 1_000_000);
        let load_duration_ms = parsed.load_duration.map(|ns| ns / 1_000_000);
        let eval_duration_ms = parsed.eval_duration.map(|ns| ns / 1_000_000);

        let model_used = parsed.model.unwrap_or_else(|| self.pick_model(&request));

        Ok(LlmResponse {
            request_id: request.request_id,
            conversation_id: request.conversation_id,
            model_used,
            text: parsed.message.content,
            total_duration_ms,
            load_duration_ms,
            eval_duration_ms,
            eval_count: parsed.eval_count,
        })
    }

    /// List all models available in the local Ollama instance.
    ///
    /// Returns a sorted list of model names that can be used with the
    /// OllamaClient.
    pub fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let url = format!("{}/api/tags", self.endpoint.trim_end_matches('/'));
        debug!("OllamaClient fetching model list from {}", url);

        let response = self
            .http_client
            .get(&url)
            .send()
            .map_err(|err| {
                error!("OllamaClient failed to fetch models: {}", err);
                LlmError::Transport(format!("failed to fetch models from Ollama: {}", err))
            })?;

        let status = response.status();

        if !status.is_success() {
            let status_code = status.as_u16();
            let text = response.text().unwrap_or_default();
            error!(
                "OllamaClient /api/tags returned status {} with body: {}",
                status_code, text
            );
            return Err(LlmError::Transport(format!(
                "Ollama returned status {}: {}",
                status_code, text
            )));
        }

        let parsed: OllamaTagsResponse = response.json().map_err(|err| {
            error!("OllamaClient failed to parse /api/tags JSON: {}", err);
            LlmError::Protocol(format!("invalid JSON from Ollama /api/tags: {}", err))
        })?;

        let mut models: Vec<String> = parsed.models.into_iter().map(|m| m.name).collect();
        models.sort();

        debug!("OllamaClient found {} models", models.len());
        Ok(models)
    }
}

// ============================================================================
// LlmClient Trait Implementation
// ============================================================================

impl LlmClient for OllamaClient {
    fn generate(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        // Route to chat endpoint if messages are provided
        if request.messages.is_some() {
            self.send_chat(request)
        } else {
            self.send_generate(request)
        }
    }
}

// ============================================================================
// Ollama Wire Types
// ============================================================================
//
// These structs define the JSON payloads exchanged with Ollama's
// /api/generate endpoint. They are kept private to this crate so that the
// rest of TalkOS does not depend on Ollama's exact schema.
// ============================================================================

#[derive(Debug, Serialize)]
struct OllamaGenerateRequest<'a> {
    /// Name of the model as Ollama knows it, for example "mistral".
    model: String,

    /// Prompt text to send to the model.
    prompt: &'a str,

    /// When false, Ollama returns a single JSON object; when true, it streams
    /// multiple chunks. This client currently uses non-streaming mode only.
    stream: bool,

    /// Additional sampling options for the generation.
    options: OllamaOptions,
}

#[derive(Debug, Serialize)]
struct OllamaOptions {
    /// Sampling temperature.
    temperature: f32,

    /// Maximum number of tokens to predict.
    #[serde(rename = "num_predict")]
    num_predict: u32,

    /// Optional top-p sampling threshold.
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f32>,

    /// Optional stop sequences where generation should halt.
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<Vec<String>>,
}

/// Message format for Ollama /api/chat endpoint
#[derive(Debug, Serialize)]
struct OllamaChatMessage {
    role: String,
    content: String,
}

/// Request body for Ollama /api/chat endpoint
#[derive(Debug, Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<OllamaChatMessage>,
    stream: bool,
    options: OllamaOptions,
}

#[derive(Debug, Deserialize)]
struct OllamaGenerateResponse {
    /// Name of the model that produced this response.
    #[serde(default)]
    model: Option<String>,

    /// The generated text.
    #[serde(default)]
    response: Option<String>,

    /// Total time, in nanoseconds, spent processing the request.
    #[serde(default)]
    total_duration: Option<u64>,

    /// Time spent loading the model, in nanoseconds.
    #[serde(default)]
    load_duration: Option<u64>,

    /// Time spent evaluating tokens, in nanoseconds.
    #[serde(default)]
    eval_duration: Option<u64>,

    /// Number of tokens evaluated during generation.
    #[serde(default)]
    eval_count: Option<u32>,
}

/// The message field in Ollama chat response
#[derive(Debug, Deserialize)]
struct OllamaChatResponseMessage {
    #[allow(dead_code)]
    role: String,
    content: String,
}

/// Response from Ollama /api/chat endpoint
#[derive(Debug, Deserialize)]
struct OllamaChatResponse {
    #[serde(default)]
    model: Option<String>,

    /// The assistant's response message
    message: OllamaChatResponseMessage,

    #[allow(dead_code)]
    #[serde(default)]
    done: bool,

    #[allow(dead_code)]
    #[serde(default)]
    created_at: Option<String>,

    #[allow(dead_code)]
    #[serde(default)]
    done_reason: Option<String>,

    #[serde(default)]
    total_duration: Option<u64>,

    #[serde(default)]
    load_duration: Option<u64>,

    #[allow(dead_code)]
    #[serde(default)]
    prompt_eval_count: Option<u32>,

    #[allow(dead_code)]
    #[serde(default)]
    prompt_eval_duration: Option<u64>,

    #[serde(default)]
    eval_duration: Option<u64>,

    #[serde(default)]
    eval_count: Option<u32>,
}

/// Response from Ollama's /api/tags endpoint listing available models.
#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    models: Vec<OllamaModelInfo>,
}

/// Information about a single model from /api/tags.
#[derive(Debug, Deserialize)]
struct OllamaModelInfo {
    name: String,
}

// END OF FILE
