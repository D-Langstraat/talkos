// ============================================================================
// File: talkos-core/src/core/inference_router.rs
// Module: Inference Router
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The Inference Router is the core decision engine of TalkOS. It receives
// normalized user input and determines what the system should do next.
//
// The router supports:
//   • Direct skill calls (rule-based)
//   • Semantic skill matching (embedding router)
//   • Semantic argument extraction
//   • Inference calls (local/cloud/auto)
//   • System shortcuts + deterministic logic
//
// THIS FILE IS THE ROUTING SPINE OF TALKOS.
// Everything else connects here.
// ============================================================================

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::ai_router::{self, AiRouterBackend, AiRouterConfig};
use crate::core::ai_router::arg_extract::{extract_args, ArgExtractionResult};
use crate::core::ai_router::embedding::match_skills;
use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::skill::SkillResult;
use crate::interprocess_communication::messages::{
    CoreToShellMessage,
    ShellToCoreMessage,
};

// ============================================================================
// Routing Output Types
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
pub struct SemanticConfidence {
    pub skill_score: f32,
    pub arg_confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCall {
    pub skill_id: String,
    pub args: Value,
    pub semantic: Option<SemanticConfidence>,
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
// Normalized UserRequest
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: Value,
}

// ============================================================================
// InferenceRouter
// ============================================================================

pub struct InferenceRouter {
    memory: MemoryCache,
    skills: Arc<SkillRegistry>,
    ai_config: AiRouterConfig,
    ai_backend: Arc<dyn AiRouterBackend>,
}

impl InferenceRouter {
    pub fn new(memory: MemoryCache, skills: Arc<SkillRegistry>) -> Self {
        let ai_config = ai_router::default_config();
        let ai_backend = ai_router::build_backend(ai_config.clone());

        Self {
            memory,
            skills,
            ai_config,
            ai_backend,
        }
    }

    // ========================================================================
    // IPC Integration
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

            ShellToCoreMessage::Shutdown { conversation_id, meta } => {
                CoreToShellMessage::Error {
                    request_id: None,
                    conversation_id: Some(conversation_id),
                    message: "Shutdown routing not implemented yet.".to_string(),
                    meta,
                }
            }

            other => CoreToShellMessage::Error {
                request_id: None,
                conversation_id: None,
                message: format!("Router received unsupported message: {:?}", other),
                meta: None,
            },
        }
    }

    // ========================================================================
    // Public API
    // ========================================================================
    pub fn route(&self, req: UserRequest) -> RouteDecision {
        let baseline = self.route_rule_based(&req);

        match baseline {
            RouteDecision::InferenceCall(_) if self.ai_config.enabled => {
                self.ai_backend.route(&req, &self.memory, &self.skills)
            }
            other => other,
        }
    }

    // ========================================================================
    // Routing Logic (Deterministic + Semantic)
    // ========================================================================
    fn route_rule_based(&self, req: &UserRequest) -> RouteDecision {
        let raw_text = req.text.trim().to_string();
        let text_lower = raw_text.to_lowercase();
        let text = text_lower.as_str();

        // Episodic Memory
        let source = req
            .meta
            .get("extra")
            .and_then(|v| v.get("source"))
            .and_then(|v| v.as_str())
            .unwrap_or("shell");

        let _ = self.memory.remember_event(&raw_text, &["user_utterance"], source);

        // Breadcrumb Memory
        let _ = self.memory.set("last_user_text", &raw_text);

        // System Shortcuts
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
                    semantic: None,
                });
            }
        }

        // Deterministic Intents
        if text == "help" || text == "what can you do" {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.help".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        if text.starts_with("open ") {
            let app_name = text.trim_start_matches("open ").trim().to_string();
            let _ = self.memory.set("last_open_app", &app_name);

            return RouteDecision::SkillCall(SkillCall {
                skill_id: "system.open_app".to_string(),
                args: serde_json::json!({ "app": app_name }),
                semantic: None,
            });
        }

        if text.contains("weather") {
            return RouteDecision::SkillCall(SkillCall {
                skill_id: "user.weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
                semantic: None,
            });
        }

        // ====================================================================
        // Semantic Skill Routing
        // ====================================================================
        let scored = match_skills(&raw_text);

        const SKILL_THRESHOLD: f32 = 0.48;
        const ARG_THRESHOLD: f32 = 0.30;

        if let Some((best_skill_id, score)) = scored.first() {
            if *score >= SKILL_THRESHOLD {
                let ArgExtractionResult { args, confidence } =
                    extract_args(best_skill_id.as_str(), &raw_text);

                let final_args = if confidence >= ARG_THRESHOLD {
                    args
                } else {
                    serde_json::json!({ "query": raw_text })
                };

                let semantic = Some(SemanticConfidence {
                    skill_score: *score,
                    arg_confidence: confidence,
                });

                return RouteDecision::SkillCall(SkillCall {
                    skill_id: best_skill_id.clone(),
                    args: final_args,
                    semantic,
                });
            }
        }

        // Fallback → inference
        RouteDecision::InferenceCall(InferenceCall {
            prompt: raw_text,
            mode: InferenceMode::Auto,
        })
    }

    // ========================================================================
    // Convenience APIs
    // ========================================================================
    pub fn route_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({}),
        })
    }

    pub fn route_speech_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({ "source": "speech_pipeline" }),
        })
    }

    pub fn execute_skill(&self, skill_id: &str, args: Value) -> SkillResult {
        self.skills.execute(skill_id, args)
    }

    pub fn skills(&self) -> Arc<SkillRegistry> {
        Arc::clone(&self.skills)
    }

    pub fn memory(&self) -> MemoryCache {
        self.memory.clone()
    }

    pub fn ai_config(&self) -> &AiRouterConfig {
        &self.ai_config
    }
}

// ============================================================================
// END OF FILE
// ============================================================================```