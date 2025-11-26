// ============================================================================
// File: talkos-core/src/core/inference_router.rs
// Module: Inference Router (v1.4)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module is the central decision engine for TalkOS Core. Its job is to
// interpret user-originating text, whether typed through Shell or transcribed
// through the Speech Pipeline, and decide which subsystem should handle it.
//
// The router produces a RouteDecision, which may instruct TalkOS to:
//   - call a system or user-defined skill
//   - send text to an inference engine (local or cloud)
//   - ask the user for clarification
//
// The router is largely pure, deterministic, and side-effect free, with the
// exception of logging to the MemoryCache. Skill execution is exposed through
// a separate helper method so higher layers can decide when and how to run
// skills based on RouteDecision values.
// ============================================================================

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::skill::SkillResult;
use crate::interprocess_communication::messages::{
    CoreToShellMessage,
    ShellToCoreMessage,
};

// ============================================================================
// Routing Output Types
// ----------------------------------------------------------------------------
// These enums describe how the system should respond to an interpreted user
// request. Shell and other subsystems interpret these values to produce real
// system behavior.
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RouteDecision {
    SkillCall(SkillCall),
    InferenceCall(InferenceCall),
    Unclear {
        reason: String,
        suggested_followup: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCall {
    pub skill_id: String,
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceCall {
    pub prompt: String,
    pub mode: InferenceMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InferenceMode {
    Local,
    Cloud,
    Auto,
}

// ============================================================================
// Internal Request Shape
// ----------------------------------------------------------------------------
// The router operates on a normalized UserRequest structure. This keeps the
// routing logic independent of protocol specifics used by Shell or IPC Bus.
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: Value,
}

// ============================================================================
// Router Definition
// ----------------------------------------------------------------------------
// The router holds:
//   - MemoryCache for episodic logging and KV breadcrumbs
//   - SkillRegistry for mapping skill ids to concrete implementations
//
// MemoryCache is thread-safe. SkillRegistry is wrapped in Arc so multiple
// components can share one registry instance.
// ============================================================================

pub struct InferenceRouter {
    memory: MemoryCache,
    skills: Arc<SkillRegistry>,
}

impl InferenceRouter {
    /// Construct a new inference router.
    ///
    /// The memory handle is used for logging and context breadcrumbs.
    /// The skills registry is used to execute concrete skills when desired.
    pub fn new(memory: MemoryCache, skills: Arc<SkillRegistry>) -> Self {
        Self { memory, skills }
    }

    // ========================================================================
    // IPC to Router Entry Point
    // ----------------------------------------------------------------------------
    // ShellToCoreMessage -> CoreToShellMessage
    //
    // This function adapts Shell IPC messages into normalized UserRequest
    // values, then calls the pure `route()` method.
    // ========================================================================
    pub fn route_shell_message(&self, msg: ShellToCoreMessage) -> CoreToShellMessage {
        match msg {
            ShellToCoreMessage::UserText {
                request_id,
                conversation_id,
                text,
                meta,
                extra,
            } => {
                let mut combined = serde_json::json!({ "extra": extra });

                if let Some(ipc_meta) = &meta {
                    let meta_json = serde_json::to_value(ipc_meta)
                        .unwrap_or_else(|_| serde_json::json!({}));
                    combined["ipc_meta"] = meta_json;
                }

                let decision = self.route(UserRequest {
                    text,
                    meta: combined,
                });

                CoreToShellMessage::RouteResult {
                    request_id,
                    conversation_id,
                    decision,
                    meta,
                }
            }

            ShellToCoreMessage::Shutdown {
                conversation_id,
                meta,
            } => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: Some(conversation_id),
                message: "Shutdown routing not implemented yet.".to_string(),
                meta,
            },

            other => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: None,
                message: format!(
                    "Router received unsupported ShellToCoreMessage: {:?}",
                    other
                ),
                meta: None,
            },
        }
    }

    // ========================================================================
    // Pure Routing Logic
    // ----------------------------------------------------------------------------
    // Deterministic interpretation of UserRequest -> RouteDecision.
    //
    // This function performs:
    //   - episodic memory logging
    //   - breadcrumb KV storage
    //   - small convenience routing ("repeat that", "open that")
    //   - keyword checks
    //   - fallback to inference
    // ========================================================================
    pub fn route(&self, req: UserRequest) -> RouteDecision {
        let raw_text = req.text.trim().to_string();
        let text_lower = raw_text.to_lowercase();
        let text = text_lower.as_str();

        // -----------------------------------------------------
        // Episodic Memory Logging
        // -----------------------------------------------------
        let source = req
            .meta
            .get("extra")
            .and_then(|v| v.get("source"))
            .and_then(|v| v.as_str())
            .unwrap_or("shell");

        let _ = self
            .memory
            .remember_event(&raw_text, &["user_utterance"], source);

        // -----------------------------------------------------
        // Breadcrumb Memory
        // -----------------------------------------------------
        let _ = self.memory.set("last_user_text", &raw_text);

        // -----------------------------------------------------
        // Shortcuts
        // -----------------------------------------------------

        if text == "repeat that" || text == "say that again" {
            if let Ok(Some(last)) = self.memory.get("last_user_text") {
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: last.value,
                    mode: InferenceMode::Auto,
                });
            }
        }

        if text == "open that" || text == "open that again" {
            if let Ok(Some(last_app)) = self.memory.get("last_open_app") {
                return RouteDecision::SkillCall(SkillCall {
                    skill_id: "system.open_app".to_string(),
                    args: serde_json::json!({ "app": last_app.value }),
                });
            }
        }

        // -----------------------------------------------------
        // System-Level Intents
        // -----------------------------------------------------
        if text == "help" || text == "what can you do" {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.help".to_string(),
                args: serde_json::json!({}),
            });
        }

        if text.starts_with("open ") {
            let app_name = text.trim_start_matches("open ").trim().to_string();
            let _ = self.memory.set("last_open_app", &app_name);

            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.open_app".to_string(),
                args: serde_json::json!({ "app": app_name }),
            });
        }

        // -----------------------------------------------------
        // Simple Skill Keyword Routing
        // -----------------------------------------------------
        if text.contains("weather") {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "user.weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
            });
        }

        // -----------------------------------------------------
        // Fallback to Inference
        // -----------------------------------------------------
        RouteDecision::InferenceCall(InferenceCall {
            prompt: raw_text,
            mode: InferenceMode::Auto,
        })
    }

    // ========================================================================
    // Convenience APIs
    // ========================================================================

    /// Direct text routing for tests or diagnostics.
    pub fn route_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({}),
        })
    }

    /// Entry point for the Speech Pipeline. Accepts text produced by STT
    /// (final transcripts only).
    pub fn route_speech_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({
                "source": "speech_pipeline"
            }),
        })
    }

    /// Execute a skill by id using the internal SkillRegistry.
    ///
    /// This does not change routing behavior by itself. Higher layers are
    /// expected to:
    ///   - call `route()` to get a RouteDecision
    ///   - if it is a SkillCall, pass the id and args into this method
    pub fn execute_skill(&self, skill_id: &str, args: Value) -> SkillResult {
        self.skills.execute(skill_id, args)
    }

    /// Expose the underlying SkillRegistry for callers that want to inspect
    /// or extend skills.
    pub fn skills(&self) -> Arc<SkillRegistry> {
        Arc::clone(&self.skills)
    }

    /// Expose memory for tests.
    pub fn memory(&self) -> MemoryCache {
        self.memory.clone()
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
