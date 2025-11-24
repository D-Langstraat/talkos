// talkos-core/src/core/inference_router.rs
// ------------------------------------------------------------
// Inference Router
// ------------------------------------------------------------
// The router takes user requests and decides whether to:
//   1) call a skill
//   2) call an inference backend
//   3) ask for clarification
//
// v0.1 upgrade:
// - Adds MemoryCache so routing can use short-term context.
// - Stores basic conversational breadcrumbs ("last_user_text").
//
// v0.1.1 upgrade (this file):
// - Adds structured routing from ShellToCoreMessage.
// - Returns CoreToShellMessage with request/session IDs preserved.
// - Adds tiny memory-aware follow-up handling.
// ------------------------------------------------------------

use serde::{Deserialize, Serialize};

use crate::core::memory::MemoryCache;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, ShellToCoreMessage,
};

/// High-level classification of what the router decided to do.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RouteDecision {
    SkillCall(SkillCall),
    InferenceCall(InferenceCall),
    Unclear {
        reason: String,
        suggested_followup: Option<String>,
    },
}

/// Describes a request to run a specific skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCall {
    pub skill_id: String,
    pub args: serde_json::Value,
}

/// Describes a request to run an inference engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceCall {
    pub prompt: String,
    pub mode: InferenceMode,
}

/// Local vs cloud inference choice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InferenceMode {
    Local,
    Cloud,
    Auto,
}

/// Minimal request shape for internal routing.
/// IPC messages get converted into this.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: serde_json::Value,
}

/// The router, now with shared memory.
pub struct InferenceRouter {
    memory: MemoryCache,
}

impl InferenceRouter {
    /// Construct a new router with a MemoryCache handle.
    pub fn new(memory: MemoryCache) -> Self {
        Self { memory }
    }

    // --------------------------------------------------------
    // NEW: Structured routing from IPC messages
    // --------------------------------------------------------
    // Shell sends a ShellToCoreMessage.
    // Router returns a CoreToShellMessage with matching IDs.
    pub fn route_shell_message(&self, msg: ShellToCoreMessage) -> CoreToShellMessage {
        match msg {
            ShellToCoreMessage::UserText {
                request_id,
                conversation_id,
                text,
                meta,
            } => {
                let decision = self.route(UserRequest { text, meta });

                CoreToShellMessage::RouteResult {
                    request_id,
                    conversation_id,
                    decision,
                }
            }

            ShellToCoreMessage::Shutdown { conversation_id } => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: Some(conversation_id),
                message: "Shutdown routing not implemented yet.".to_string(),
            },
        }
    }

    /// Main routing entry point for internal requests.
    ///
    /// This function stays "pure": request in → decision out.
    pub fn route(&self, req: UserRequest) -> RouteDecision {
        let raw_text = req.text.trim().to_string();
        let mut text = raw_text.to_lowercase();

        // --------------------------------------------------------
        // Memory breadcrumbs (v0.1)
        // --------------------------------------------------------
        // Save last user text for follow-up handling.
        self.memory.set("last_user_text", &raw_text);

        // --------------------------------------------------------
        // Tiny follow-up handling (memory-aware but simple)
        // --------------------------------------------------------
        // Example follow-ups:
        //   "repeat that" → returns last user text as prompt
        //   "open that again" → replays last_open_app (if stored)
        //
        // We keep this light until intent parsing improves.
        if text == "repeat that" || text == "say that again" {
            if let Some(last) = self.memory.get("last_user_text") {
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: last,
                    mode: InferenceMode::Auto,
                });
            }
        }

        if text == "open that again" || text == "open that" {
            if let Some(last_app) = self.memory.get("last_open_app") {
                return RouteDecision::SkillCall(SkillCall {
                    skill_id: "system.open_app".to_string(),
                    args: serde_json::json!({ "app": last_app }),
                });
            }
        }

        // --------------------------------------------------------
        // 1) ultra-simple system intent detection
        // --------------------------------------------------------
        if text == "help" || text == "what can you do" {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.help".to_string(),
                args: serde_json::json!({}),
            });
        }

        if text.starts_with("open ") {
            let app_name = text.trim_start_matches("open ").trim().to_string();

            // Store last-opened app for follow-ups like "open that again".
            self.memory.set("last_open_app", &app_name);

            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.open_app".to_string(),
                args: serde_json::json!({ "app": app_name }),
            });
        }

        // --------------------------------------------------------
        // 2) placeholder skill keyword routing
        // --------------------------------------------------------
        if text.contains("weather") {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "user.weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
            });
        }

        // --------------------------------------------------------
        // 3) inference fallback
        // --------------------------------------------------------
        RouteDecision::InferenceCall(InferenceCall {
            prompt: raw_text,
            mode: InferenceMode::Auto,
        })
    }

    /// Convenience route function for plain text.
    pub fn route_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({}),
        })
    }

    /// Expose memory handle for debugging/tests if needed.
    pub fn memory(&self) -> MemoryCache {
        self.memory.clone()
    }
}
