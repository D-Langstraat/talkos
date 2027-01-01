// ============================================================================
// File: talkos-core/src/core/ai_router/mod.rs
// Module: AI Routing Framework
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the AI routing subsystem for TalkOS. It provides:
//
//   - AiRouterConfig      : runtime configuration for AI routing
//   - AiBackendKind       : backend implementation selector
//   - AiRouterBackend     : trait for all router backends
//   - LlmClient           : trait for external LLM client crates
//   - LlmRequest/Response : typed request/response for LLM calls
//   - RuleOnlyRouter      : deterministic fallback router
//   - LlmRouterStub       : placeholder for future LLM integrations
//   - LlmLocalRouter      : router for local LLM clients
//   - LlmCloudRouter      : router for cloud LLM clients
//
// DESIGN PRINCIPLES
// -----------------
//   - talkos-core stays pure: no HTTP, no vendor SDKs, no network I/O.
//   - External crates implement LlmClient (local or cloud).
//   - This module only defines traits and routing behavior.
//   - InferenceRouter can swap backends without changing its public API.
// ============================================================================

use serde_json::Value;
use std::sync::Arc;

use crate::core::inference_router::{InferenceCall, InferenceMode, RouteDecision, UserRequest};
use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;

// Submodules: semantic scoring and argument extraction.
// These are used by InferenceRouter, not by the LLM backends directly.
pub mod arg_extract;
pub mod embedding;

// LLM client abstractions (request/response, error, trait).
pub mod llm_client;

// What really went out with a question, so that a person can look at it.
pub mod sent;

// Re-export convenience for external callers.
// Commented out - currently unused
// pub use arg_extract::{extract_args, ArgExtractionResult};
pub use llm_client::{
    messages_to_prompt, validate_chat_messages, LlmChatMessage, LlmClient, LlmError, LlmRequest,
    LlmResponse, Tool, ToolCall,
};

// ============================================================================
// AI Router Configuration
// ============================================================================

#[derive(Debug, Clone)]
pub struct AiRouterConfig {
    /// Master switch for AI routing. If false, InferenceRouter will not
    /// delegate to any AI backend and will rely only on rule-based logic.
    pub enabled: bool,

    /// Maximum tokens that an LLM backend should generate in a single call.
    pub max_tokens: u32,

    /// Sampling temperature for LLM-style backends (0.0 = deterministic).
    pub temperature: f32,

    /// Which backend implementation to use (rule-only, local, cloud, stub).
    pub backend: AiBackendKind,

    /// Optional model identifier for LLM backends. This is purely advisory
    /// and interpreted by the external LlmClient implementation.
    pub model: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AiBackendKind {
    /// Do not perform any advanced AI routing. Simply echo the user text
    /// back into an InferenceCall and let higher layers decide.
    RuleOnly,

    /// Use a local LLM client (for example Ollama, LM Studio, or a custom
    /// daemon) provided by an external crate that implements LlmClient.
    LlmLocal,

    /// Use a cloud LLM client (for example OpenAI or other vendors) provided
    /// by an external crate that implements LlmClient.
    LlmCloud,

    /// Placeholder for experiments and tests. Does not perform real LLM calls.
    LlmStub,
}

// ============================================================================
// Backend Trait
// ============================================================================

/// All AI router backends conform to this trait. Each backend may:
///
///   - inspect the user request
///   - read from MemoryCache
///   - inspect the SkillRegistry
///   - return a RouteDecision
///
/// This provides a stable contract regardless of future routing engines.
pub trait AiRouterBackend: Send + Sync {
    fn route(
        &self,
        req: &UserRequest,
        memory: &MemoryCache,
        skills: &SkillRegistry,
    ) -> RouteDecision;
}

// ============================================================================
// Rule-Only Backend
// ============================================================================
//
// This backend does not perform any semantic work beyond what the
// InferenceRouter has already done. It simply returns an InferenceCall with
// the raw user text and mode = Auto.
// ============================================================================

pub struct RuleOnlyRouter;

impl AiRouterBackend for RuleOnlyRouter {
    fn route(
        &self,
        req: &UserRequest,
        _memory: &MemoryCache,
        _skills: &SkillRegistry,
    ) -> RouteDecision {
        RouteDecision::InferenceCall(InferenceCall {
            prompt: req.text.clone(),
            mode: InferenceMode::Auto,
        })
    }
}

// ============================================================================
// LLM Stub Backend
// ============================================================================
//
// This backend represents a future integration point for local or cloud
// LLMs. Right now, it simply builds a JSON payload (for debugging or
// logging) and then delegates to the RuleOnlyRouter. No real LLM calls are
// performed.
// ============================================================================

pub struct LlmRouterStub {
    pub config: AiRouterConfig,
}

impl LlmRouterStub {
    pub fn new(config: AiRouterConfig) -> Self {
        Self { config }
    }

    fn build_llm_payload(&self, req: &UserRequest, _skills: &SkillRegistry) -> Value {
        serde_json::json!({
            "user_text": req.text,
            "max_tokens": self.config.max_tokens,
            "temperature": self.config.temperature,
            "model": self.config.model,
        })
    }
}

impl AiRouterBackend for LlmRouterStub {
    fn route(
        &self,
        req: &UserRequest,
        memory: &MemoryCache,
        skills: &SkillRegistry,
    ) -> RouteDecision {
        let _payload = self.build_llm_payload(req, skills);

        let fallback = RuleOnlyRouter;
        fallback.route(req, memory, skills)
    }
}

// ============================================================================
// Local LLM Backend
// ============================================================================
//
// Uses an external LlmClient implementation that talks to a local model
// server (for example, over HTTP). talkos-core never opens sockets itself;
// the network details live entirely in the external client crate.
// ============================================================================

pub struct LlmLocalRouter {
    pub config: AiRouterConfig,
    pub client: Arc<dyn LlmClient>,
}

impl LlmLocalRouter {
    /// Build an LlmRequest from the current AiRouterConfig and UserRequest.
    ///
    /// Right now, request_id and conversation_id are placeholder strings
    /// because AiRouterBackend::route does not receive those IDs. A future
    /// refactor can thread real IDs through from InferenceRouter.
    fn build_request(&self, req: &UserRequest) -> LlmRequest {
        LlmRequest {
            request_id: "router-generated-request".to_string(),
            conversation_id: "router-conversation-unknown".to_string(),
            model: self.config.model.clone(),
            prompt: req.text.clone(),
            max_tokens: Some(self.config.max_tokens),
            temperature: Some(self.config.temperature),
            top_p: None,
            stop_sequences: Vec::new(),
            messages: None,
            stream: false,
            ..Default::default()
        }
    }

    fn call_llm(&self, req: &UserRequest) -> Result<LlmResponse, LlmError> {
        let request = self.build_request(req);
        self.client.generate(request)
    }
}

impl AiRouterBackend for LlmLocalRouter {
    fn route(
        &self,
        req: &UserRequest,
        _memory: &MemoryCache,
        _skills: &SkillRegistry,
    ) -> RouteDecision {
        match self.call_llm(req) {
            Ok(response) => RouteDecision::InferenceCall(InferenceCall {
                prompt: response.text,
                mode: InferenceMode::Local,
            }),
            Err(_err) => {
                // On any failure, fall back to a simple Auto-mode inference
                // using the original user text. Higher layers can log or
                // surface the failure over IPC if desired.
                RouteDecision::InferenceCall(InferenceCall {
                    prompt: req.text.clone(),
                    mode: InferenceMode::Auto,
                })
            }
        }
    }
}

// ============================================================================
// Cloud LLM Backend
// ============================================================================
//
// Uses an external LlmClient implementation that talks to a cloud provider.
// Again, talkos-core has no HTTP or vendor SDK logic; it only calls LlmClient.
// ============================================================================

pub struct LlmCloudRouter {
    pub config: AiRouterConfig,
    pub client: Arc<dyn LlmClient>,
}

impl LlmCloudRouter {
    fn build_request(&self, req: &UserRequest) -> LlmRequest {
        LlmRequest {
            request_id: "router-generated-request".to_string(),
            conversation_id: "router-conversation-unknown".to_string(),
            model: self.config.model.clone(),
            prompt: req.text.clone(),
            max_tokens: Some(self.config.max_tokens),
            temperature: Some(self.config.temperature),
            top_p: None,
            stop_sequences: Vec::new(),
            messages: None,
            stream: false,
            ..Default::default()
        }
    }

    fn call_llm(&self, mut request: LlmRequest) -> Result<LlmResponse, LlmError> {
        // Cloud router only supports prompt-mode; convert messages if present
        if let Some(ref messages) = request.messages {
            use crate::core::ai_router::llm_client::messages_to_prompt;
            request.prompt = messages_to_prompt(messages);
            request.messages = None;
        }
        self.client.generate(request)
    }
}

impl AiRouterBackend for LlmCloudRouter {
    fn route(
        &self,
        req: &UserRequest,
        _memory: &MemoryCache,
        _skills: &SkillRegistry,
    ) -> RouteDecision {
        let request = self.build_request(req);
        match self.call_llm(request) {
            Ok(response) => RouteDecision::InferenceCall(InferenceCall {
                prompt: response.text,
                mode: InferenceMode::Cloud,
            }),
            Err(_err) => RouteDecision::InferenceCall(InferenceCall {
                prompt: req.text.clone(),
                mode: InferenceMode::Auto,
            }),
        }
    }
}

// ============================================================================
// Backend Builders
// ============================================================================
//
// There are two builders:
//
//   - build_backend(config)
//       Used inside talkos-core (InferenceRouter::new) to construct only
//       non-LLM backends (RuleOnly, Stub).
//
//   - build_llm_backend_with_client(config, client)
//       Used by external crates that want local or cloud LLMs. These crates
//       own the LlmClient implementation and pass it into Core.
// ============================================================================

pub fn build_backend(config: AiRouterConfig) -> Arc<dyn AiRouterBackend> {
    match config.backend {
        AiBackendKind::RuleOnly => Arc::new(RuleOnlyRouter),
        AiBackendKind::LlmStub => Arc::new(LlmRouterStub::new(config)),

        // For LlmLocal and LlmCloud we fall back to RuleOnly here, because
        // talkos-core does not own any LlmClient. External crates that want
        // to enable local or cloud LLMs should call
        // build_llm_backend_with_client instead.
        AiBackendKind::LlmLocal | AiBackendKind::LlmCloud => Arc::new(RuleOnlyRouter),
    }
}

/// Build a backend that uses an external LlmClient. This is the main entry
/// point for local and cloud integrations from outside talkos-core.
///
/// Typical usage (in another crate):
///
///   let cfg = AiRouterConfig { backend: AiBackendKind::LlmLocal, ... };
///   let client: Arc<dyn LlmClient> = Arc::new(MyLocalClient::new(...));
///   let backend = build_llm_backend_with_client(cfg, client);
///
pub fn build_llm_backend_with_client(
    config: AiRouterConfig,
    client: Arc<dyn LlmClient>,
) -> Arc<dyn AiRouterBackend> {
    match config.backend {
        AiBackendKind::LlmLocal => Arc::new(LlmLocalRouter { config, client }),
        AiBackendKind::LlmCloud => Arc::new(LlmCloudRouter { config, client }),
        AiBackendKind::RuleOnly => Arc::new(RuleOnlyRouter),
        AiBackendKind::LlmStub => Arc::new(LlmRouterStub::new(config)),
    }
}

// ============================================================================
// Default Configuration
// ============================================================================
//
// Provides a conservative default: AI routing enabled, but using only the
// rule-based backend. This keeps TalkOS deterministic until a real LLM
// integration is wired in from an external crate.
// ============================================================================

pub fn default_config() -> AiRouterConfig {
    AiRouterConfig {
        enabled: true,
        max_tokens: 256,
        temperature: 0.0,
        backend: AiBackendKind::RuleOnly,
        model: None,
    }
}

// END OF FILE
