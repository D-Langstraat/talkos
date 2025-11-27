// ============================================================================
// File: talkos-core/src/core/ai_router/mod.rs
// Module: AI Routing Framework
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines the AI routing subsystem for TalkOS. It provides:
//
//   • AiRouterConfig         - runtime configuration
//   • AiBackendKind          - backend implementation selector
//   • AiRouterBackend        - trait for all router backends
//   • RuleOnlyRouter         - deterministic fallback router
//   • LlmRouterStub          - placeholder for future LLM integrations
//
// The intent is to give InferenceRouter a unified, swappable interface for
// semantic routing, without tying routing logic to any specific model or
// network API.
// ============================================================================

use std::sync::Arc;
use serde_json::Value;

use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;
use crate::core::inference_router::{
    RouteDecision,
    InferenceCall,
    InferenceMode,
    UserRequest,
};

// Submodules: semantic scoring + argument extraction.
pub mod embedding;
pub mod arg_extract;

// Re-export convenience for external callers.
pub use arg_extract::{extract_args, ArgExtractionResult};

// ============================================================================
// AI Router Configuration
// ============================================================================

#[derive(Debug, Clone)]
pub struct AiRouterConfig {
    pub enabled: bool,
    pub max_tokens: u32,
    pub temperature: f32,
    pub backend: AiBackendKind,
}

#[derive(Debug, Clone)]
pub enum AiBackendKind {
    RuleOnly,
    LlmStub,
}

// ============================================================================
// Backend Trait
// ============================================================================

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

pub struct LlmRouterStub {
    pub config: AiRouterConfig,
}

impl LlmRouterStub {
    pub fn new(config: AiRouterConfig) -> Self {
        Self { config }
    }

    fn build_llm_payload(
        &self,
        req: &UserRequest,
        _skills: &SkillRegistry,
    ) -> Value {
        serde_json::json!({
            "user_text": req.text,
            "max_tokens": self.config.max_tokens,
            "temperature": self.config.temperature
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

        // Delegate to the deterministic backend for now.
        let fallback = RuleOnlyRouter;
        fallback.route(req, memory, skills)
    }
}

// ============================================================================
// Backend Builder
// ============================================================================

pub fn build_backend(config: AiRouterConfig) -> Arc<dyn AiRouterBackend> {
    match config.backend {
        AiBackendKind::RuleOnly => Arc::new(RuleOnlyRouter),
        AiBackendKind::LlmStub => Arc::new(LlmRouterStub::new(config)),
    }
}

// ============================================================================
// Default Configuration
// ============================================================================

pub fn default_config() -> AiRouterConfig {
    AiRouterConfig {
        enabled: true,
        max_tokens: 256,
        temperature: 0.0,
        backend: AiBackendKind::RuleOnly,
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
