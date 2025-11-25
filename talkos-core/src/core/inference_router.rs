// -------------------------------------------------------------
// File: talkos-core/src/core/inference_router.rs
// -------------------------------------------------------------
// Inference Router
// -------------------------------------------------------------
// The router takes user requests and decides whether to:
//   1) call a skill
//   2) call an inference backend
//   3) ask for clarification
//
// v1.0 upgrades:
// - Works with IPC Protocol v1.0 message shapes.
// - Preserves request/session IDs AND meta fields.
// - Logs every user message as episodic memory.
// - Breadcrumb KV memory uses Result-safe calls.
// - Router never fails because memory fails.
// -------------------------------------------------------------

use serde::{Deserialize, Serialize};

use crate::core::memory::MemoryCache;
use crate::interprocess_communication::messages::{
    CoreToShellMessage, IpcMeta, ShellToCoreMessage,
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
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: serde_json::Value,
}

/// The router, with shared persistent memory.
pub struct InferenceRouter {
    memory: MemoryCache,
}

impl InferenceRouter {
    /// Construct a new router with a MemoryCache handle.
    pub fn new(memory: MemoryCache) -> Self {
        Self { memory }
    }

    // --------------------------------------------------------
    // Structured routing from IPC messages
    // --------------------------------------------------------
    // Shell sends a ShellToCoreMessage.
    // Router returns a CoreToShellMessage with matching IDs + meta.
    pub fn route_shell_message(&self, msg: ShellToCoreMessage) -> CoreToShellMessage {
        match msg {
            ShellToCoreMessage::UserText {
                request_id,
                conversation_id,
                text,
                meta,
                extra,
            } => {
                // Merge IPC meta + extra into a single JSON-like blob
                // for internal routing. This keeps UserRequest stable
                // while letting IPC evolve.
                let mut combined = serde_json::json!({ "extra": extra });

                if let Some(ipc_meta) = &meta {
                    // ipc_meta is Serialize, so to_value is safe.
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
                    meta, // preserve original meta back to shell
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

            // Any new Shell→Core messages that reach the router directly
            // are rejected here. The IPC Bus handles those.
            other => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: None,
                message: format!("Router received unsupported message: {:?}", other),
                meta: None,
            },
        }
    }

    /// Main routing entry point for internal requests.
    ///
    /// This function stays "pure": request in → decision out.
    /// Memory failures must NOT break routing.
    pub fn route(&self, req: UserRequest) -> RouteDecision {
        let raw_text = req.text.trim().to_string();
        let text_lower = raw_text.to_lowercase();
        let text = text_lower.as_str();

        // --------------------------------------------------------
        // Episodic memory logging (v1.0)
        // --------------------------------------------------------
        // Every user message becomes an episodic event.
        //
        // We try to extract a "source" field if present in meta.
        let source = req
            .meta
            .get("extra")
            .and_then(|v| v.get("source"))
            .and_then(|v| v.as_str())
            .unwrap_or("shell");

        let _ = self
            .memory
            .remember_event(&raw_text, &["user_utterance"], source);

        // --------------------------------------------------------
        // Memory breadcrumbs (short-term context)
        // --------------------------------------------------------
        let _ = self.memory.set("last_user_text", &raw_text);

        // --------------------------------------------------------
        // Tiny follow-up handling
        // --------------------------------------------------------
        if text == "repeat that" || text == "say that again" {
            if let Ok(Some(last)) = self.memory.get("last_user_text") {
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: last,
                    mode: InferenceMode::Auto,
                });
            }
        }

        if text == "open that again" || text == "open that" {
            if let Ok(Some(last_app)) = self.memory.get("last_open_app") {
                return RouteDecision::SkillCall(SkillCall {
                    skill_id: "system.open_app".to_string(),
                    args: serde_json::json!({ "app": last_app }),
                });
            }
        }

        // --------------------------------------------------------
        // 1) Simple system intents
        // --------------------------------------------------------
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

        // --------------------------------------------------------
        // 2) Placeholder skill keyword routing
        // --------------------------------------------------------
        if text.contains("weather") {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "user.weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
            });
        }

        // --------------------------------------------------------
        // 3) Inference fallback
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
