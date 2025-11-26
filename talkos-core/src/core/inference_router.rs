// -------------------------------------------------------------
// File: talkos-core/src/core/inference_router.rs
// -------------------------------------------------------------
// Inference Router
// -------------------------------------------------------------
// The router takes user requests and decides whether to:
//
//   1) Call a skill
//   2) Call an inference backend
//   3) Ask for clarification
//
// v1.1 upgrades:
// - Compatible with timestamped KV memory (KvEntry).
// - Fixes type mismatches caused by upgraded MemoryCache.
// - Ensures routing never panics on missing or corrupt memory.
// - Maintains stable request/session ID preservation.
// - Episodic memory logging remains fully operational.
// -------------------------------------------------------------

use serde::{Deserialize, Serialize};

use crate::core::memory::MemoryCache;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, ShellToCoreMessage,
};

// -------------------------------------------------------------
// Route Decision Types
// -------------------------------------------------------------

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
    pub args: serde_json::Value,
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

// -------------------------------------------------------------
// Internal Request Shape
// -------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: serde_json::Value,
}

// -------------------------------------------------------------
// Router Definition
// -------------------------------------------------------------

pub struct InferenceRouter {
    memory: MemoryCache,
}

impl InferenceRouter {
    pub fn new(memory: MemoryCache) -> Self {
        Self { memory }
    }

    // ---------------------------------------------------------
    // Shell Message Routing (IPC → Router)
    // ---------------------------------------------------------
    pub fn route_shell_message(&self, msg: ShellToCoreMessage) -> CoreToShellMessage {
        match msg {
            ShellToCoreMessage::UserText {
                request_id,
                conversation_id,
                text,
                meta,
                extra,
            } => {
                // Combine IPC meta + extra into a single JSON object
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

            // Reject any direct router bypasses; IPC bus owns other types.
            other => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: None,
                message: format!("Router received unsupported message: {:?}", other),
                meta: None,
            },
        }
    }

    // ---------------------------------------------------------
    // Pure Routing Function
    // ---------------------------------------------------------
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
        // Short-Term KV Memory Breadcrumbs
        // -----------------------------------------------------
        let _ = self.memory.set("last_user_text", &raw_text);

        // -----------------------------------------------------
        // Special Case: "repeat that"
        // -----------------------------------------------------
        if text == "repeat that" || text == "say that again" {
            if let Ok(Some(last)) = self.memory.get("last_user_text") {
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: last.value, // last is KvEntry
                    mode: InferenceMode::Auto,
                });
            }
        }

        // -----------------------------------------------------
        // Special Case: "open that"
        // -----------------------------------------------------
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
        // Placeholder Skill Routing (v1.0)
        // -----------------------------------------------------
        if text.contains("weather") {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "user.weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
            });
        }

        // -----------------------------------------------------
        // Default: LLM Inference Fallback
        // -----------------------------------------------------
        RouteDecision::InferenceCall(InferenceCall {
            prompt: raw_text,
            mode: InferenceMode::Auto,
        })
    }

    // ---------------------------------------------------------
    // Convenience API
    // ---------------------------------------------------------
    pub fn route_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({}),
        })
    }

    pub fn memory(&self) -> MemoryCache {
        self.memory.clone()
    }
}
