// ============================================================================
// File: talkos-core/src/core/inference_router.rs
// Module: Inference Router (v2 - Deterministic + Semantic Fusion)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The Inference Router is the core decision engine of TalkOS. It receives
// normalized user input and determines what the system should do next.
//
// The router supports:
//   - System shortcuts (rule-based)
//   - Deterministic multi-argument extraction
//   - Semantic skill matching (embeddings)
//   - Confidence fusion (deterministic + semantic)
//   - Inference calls (local / cloud / auto)
//
// Design goals:
//   - Deterministic when possible (skills + args)
//   - Semantic when helpful
//   - Inference as a safe fallback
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
use crate::core::canon::CanonResolver;
use crate::core::characters::CharacterRegistry;

// ============================================================================
// Helper Functions
// ============================================================================

/// Detects if text looks like a math problem or calculation request.
fn is_likely_math_expression(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    
    // Math command words
    if lower.starts_with("calc")
        || lower.starts_with("calculate")
        || lower.starts_with("compute")
        || lower.starts_with("evaluate")
        || lower.starts_with("solve")
    {
        return true;
    }
    
    // Math operator symbols
    let has_symbol_operator = text.contains('+') 
        || text.contains('-') 
        || text.contains('*') 
        || text.contains('/') 
        || text.contains('^')
        || text.contains('%')
        || text.contains('=');
    
    // Math operator words
    let has_word_operator = lower.contains(" plus ")
        || lower.contains(" minus ")
        || lower.contains(" times ")
        || lower.contains(" multiply")
        || lower.contains(" divided ")
        || lower.contains(" divide ")
        || lower.contains(" over ")
        || lower.contains(" squared")
        || lower.contains(" cubed");
    
    has_symbol_operator || has_word_operator
}

// ============================================================================
// Routing Output Types
// ============================================================================

/// Canon source identifies which layer of the canon hierarchy answered.
///
/// This enables diagnostics and future features like "why did you say that?"
/// 
/// Hierarchy (highest authority first):
///   1. OsCanon - Universal truths about TalkOS
///   2. CharacterCanon - Character-specific personality facts
///   3. UserCorrection - Explicit user corrections (future)
///   4. PinnedMemory - User-confirmed persistent facts (future)
///   5. Memory - Non-pinned conversational memory (future)
///   6. Context - Recent conversation context (future)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CanonSource {
    /// Layer 1: OS-level universal truths (highest authority)
    OsCanon,
    
    /// Layer 2: Character-specific personality facts
    CharacterCanon,
    
    /// Layer 3: Explicit user corrections (session-scoped) - FUTURE
    #[allow(dead_code)]
    UserCorrection,
    
    /// Layer 4: User-confirmed persistent (pinned) memory - FUTURE
    #[allow(dead_code)]
    PinnedMemory,
    
    /// Layer 5: Non-pinned conversational memory - FUTURE
    #[allow(dead_code)]
    Memory,
    
    /// Layer 6: Recent conversation context - FUTURE
    #[allow(dead_code)]
    Context,
}

/// Canonical response from the truth hierarchy.
///
/// When a question has a deterministic, authoritative answer in the canon
/// system, this variant is returned. The shell MUST return this answer
/// directly without calling the LLM.
///
/// This is the foundation of TalkOS's anti-hallucination system.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonResponse {
    /// The deterministic answer to return
    pub answer: String,
    
    /// Which canon layer provided this answer
    pub source: CanonSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RouteDecision {
    SkillCall(SkillCall),
    
    /// Canon response - deterministic answer from truth hierarchy.
    /// MUST be returned directly without LLM involvement.
    CanonResponse(CanonResponse),
    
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
    canon_resolver: CanonResolver,
    character_registry: Arc<CharacterRegistry>,
}

impl InferenceRouter {
    /// Create an InferenceRouter using the internal default AI configuration.
    ///
    /// This keeps TalkOS deterministic and rule-based by default. AI routing
    /// can later be upgraded by using `new_with_ai` from an external crate that
    /// owns an actual LLM client implementation.
    pub fn new(memory: MemoryCache, skills: Arc<SkillRegistry>) -> Self {
        let ai_config = ai_router::default_config();
        let ai_backend = ai_router::build_backend(ai_config.clone());

        Self {
            memory,
            skills,
            ai_config,
            ai_backend,
            canon_resolver: CanonResolver::new(),
            character_registry: Arc::new(CharacterRegistry::new()),
        }
    }

    /// Create an InferenceRouter with a caller-provided AI configuration and
    /// backend. This is the main entry point for wiring in local or cloud LLMs
    /// from outside talkos-core.
    ///
    /// Typical usage (in another crate):
    ///
    ///   let ai_config = AiRouterConfig { backend: AiBackendKind::LlmLocal, ... };
    ///   let backend = build_llm_backend_with_client(ai_config.clone(), client);
    ///   let router = InferenceRouter::new_with_ai(memory, skills, ai_config, backend);
    pub fn new_with_ai(
        memory: MemoryCache,
        skills: Arc<SkillRegistry>,
        ai_config: AiRouterConfig,
        ai_backend: Arc<dyn AiRouterBackend>,
    ) -> Self {
        Self {
            memory,
            skills,
            ai_config,
            ai_backend,
            canon_resolver: CanonResolver::new(),
            character_registry: Arc::new(CharacterRegistry::new()),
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

        // Canon responses are deterministic and MUST NOT be re-routed!
        // Only InferenceCall decisions can be enhanced by AI routing.
        match baseline {
            RouteDecision::CanonResponse(_) => {
                // Canon response - return immediately, never re-route
                eprintln!("[CANON DEBUG] 🛑 Canon response bypassing AI routing");
                baseline
            }
            RouteDecision::InferenceCall(_) if self.ai_config.enabled => {
                // Normal inference request - route through AI backend
                self.ai_backend.route(&req, &self.memory, &self.skills)
            }
            other => other,
        }
    }

    // ========================================================================
    // Routing Logic (Deterministic + Semantic Fusion)
    // ========================================================================

    fn route_rule_based(&self, req: &UserRequest) -> RouteDecision {
        let raw_text = req.text.trim().to_string();
        if raw_text.is_empty() {
            return RouteDecision::InferenceCall(InferenceCall {
                prompt: String::new(),
                mode: InferenceMode::Auto,
            });
        }

        let text_lower = raw_text.to_lowercase();

        // ====================================================================
        // CANON RESOLUTION (Layer 1: OS Canon → Layer 2: Character Canon)
        // ====================================================================
        // Certain questions must return deterministic, authoritative answers
        // without LLM involvement. This prevents hallucination of foundational
        // truths about TalkOS and character identity.
        //
        // Resolution order:
        //   1. OS Canon (universal truths, highest authority)
        //   2. Character Canon (personality-specific facts)
        //   3. None (continue to normal routing)
        // ====================================================================

        eprintln!("[CANON DEBUG] Checking canon for: '{}'", raw_text);

        // Get active character ID from memory (default to "paco" if not set)
        let active_character_id = self.memory
            .get("active_character")
            .ok()
            .flatten()
            .map(|entry| entry.value)
            .unwrap_or_else(|| "paco".to_string());

        eprintln!("[CANON DEBUG] Active character ID: '{}'", active_character_id);

        // Get the character from registry
        if let Some(character) = self.character_registry.get(&active_character_id) {
            eprintln!("[CANON DEBUG] Character found: {}", character.name());
            
            // Resolve through canon hierarchy with source tracking
            if let Some((canon_answer, canon_source)) = self.canon_resolver.resolve_with_source(
                &raw_text,
                character.character_canon(),
            ) {
                eprintln!("[CANON DEBUG] ✅ CANON MATCH! Source: {:?}, Answer: '{}'", canon_source, canon_answer);
                // Canon match! Return deterministic answer immediately.
                // This bypasses all skill matching and LLM calls.
                return RouteDecision::CanonResponse(CanonResponse {
                    answer: canon_answer,
                    source: canon_source,
                });
            } else {
                eprintln!("[CANON DEBUG] ❌ No canon match for this question");
            }
        } else {
            eprintln!("[CANON DEBUG] ⚠️ Character '{}' not found in registry!", active_character_id);
        }

        // No canon match - proceed with normal routing logic
        eprintln!("[CANON DEBUG] Proceeding to normal routing\n");

        // Episodic Memory
        let source = req
            .meta
            .get("extra")
            .and_then(|v| v.get("source"))
            .and_then(|v| v.as_str())
            .or_else(|| req.meta.get("source").and_then(|v| v.as_str()))
            .unwrap_or("shell");

        let _ = self.memory.remember_event(&raw_text, &["user_utterance"], source);

        // System shortcuts and explicit deterministic intents.
        // Note: we do this BEFORE updating last_user_text so that
        // shortcuts like "repeat that" refer to the previous utterance.
        if let Some(shortcut) = self.try_system_shortcuts(&raw_text, &text_lower) {
            return shortcut;
        }

        // Breadcrumb Memory for non-shortcut inputs.
        let _ = self.memory.set("last_user_text", &raw_text);

        // Deterministic natural-language skill mapping
        if let Some(skill_call) = self.match_skill_from_text(&raw_text, &text_lower) {
            return RouteDecision::SkillCall(skill_call);
        }

        // Semantic skill routing with deterministic argument fusion
        self.route_semantic(&raw_text)
    }

    // ------------------------------------------------------------------------
    // System Shortcuts
    // ------------------------------------------------------------------------

    fn try_system_shortcuts(&self, raw_text: &str, lower: &str) -> Option<RouteDecision> {
        // Repeat last user text as inference prompt
        if lower == "repeat that" || lower == "say that again" {
            if let Ok(Some(last)) = self.memory.get("last_user_text") {
                return Some(RouteDecision::InferenceCall(InferenceCall {
                    prompt: last.value,
                    mode: InferenceMode::Auto,
                }));
            }
        }

        // Re-open last application
        if lower == "open that" || lower == "open that again" {
            if let Ok(Some(last_app)) = self.memory.get("last_open_app") {
                return Some(RouteDecision::SkillCall(SkillCall {
                    skill_id: "open_app".to_string(),
                    args: serde_json::json!({ "app": last_app.value }),
                    semantic: None,
                }));
            }
        }

        // Explicit "open ..." phrases get a dedicated deterministic route
        if lower.starts_with("open ")
            || lower.starts_with("launch ")
            || lower.starts_with("start ")
        {
            let ArgExtractionResult { args, confidence } =
                extract_args("open_app", raw_text);

            if confidence >= 0.30 {
                if let Some(app_name) = args.get("app").and_then(|v| v.as_str()) {
                    let app_name_str = app_name.to_string();
                    let _ = self.memory.set("last_open_app", &app_name_str);

                    return Some(RouteDecision::SkillCall(SkillCall {
                        skill_id: "open_app".to_string(),
                        args,
                        semantic: Some(SemanticConfidence {
                            skill_score: 1.0,
                            arg_confidence: confidence,
                        }),
                    }));
                }
            }
        }

        None
    }

    // ------------------------------------------------------------------------
    // Deterministic Natural-Language Skill Mapping
    // ------------------------------------------------------------------------
    // This layer handles very common phrases and maps them directly to
    // concrete skills with simple argument construction. It runs before
    // semantic routing so that obvious requests feel snappy and predictable.
    // ------------------------------------------------------------------------

    fn match_skill_from_text(&self, raw_text: &str, lower: &str) -> Option<SkillCall> {
        // Math expressions: catches ANYTHING that looks like math
        if is_likely_math_expression(raw_text) {
            return Some(SkillCall {
                skill_id: "calc".to_string(),
                args: serde_json::json!({ "expr": raw_text }),
                semantic: None,
            });
        }

        // echo: "echo hello world"
        if lower.starts_with("echo ") {
            let msg = raw_text[5..].trim().to_string();
            if !msg.is_empty() {
                return Some(SkillCall {
                    skill_id: "echo".to_string(),
                    args: serde_json::json!({ "text": msg }),
                    semantic: None,
                });
            }
        }

        // sys_info: "show system info", "system info", "show my system"
        if lower.contains("system info")
            || lower.contains("system information")
            || lower.contains("show my system")
            || lower.contains("show system")
            || lower.contains("your specs")
        {
            return Some(SkillCall {
                skill_id: "sys_info".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        // list_dir: "list my files", "list files", "show my files"
        if lower.starts_with("list my files")
            || lower.starts_with("list files")
            || lower.contains("list the files")
            || lower.contains("show my files")
            || lower.contains("show files")
            || lower.contains("list directory")
            || lower.contains("list dir")
            || lower.contains("directory")
            || lower.contains("dir")
        {
            return Some(SkillCall {
                skill_id: "list_dir".to_string(),
                args: serde_json::json!({ "path": "." }),
                semantic: None,
            });
        }

        // system_time: "what time is it", "time now", "current time"
        if lower.contains("what time is it")
            || lower.contains("current time")
            || lower.starts_with("time now")
            || lower.starts_with("show time")
            || lower == "time"
        {
            return Some(SkillCall {
                skill_id: "system_time".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        // weather: any phrase mentioning "weather"
        if lower.contains("weather") {
            return Some(SkillCall {
                skill_id: "weather".to_string(),
                args: serde_json::json!({ "query": raw_text }),
                semantic: None,
            });
        }

        // uuid: "generate uuid", "new uuid", "make a uuid"
        if lower == "uuid" 
    || lower == "unique id"
    || (lower.contains("uuid") && (lower.contains("generate")
        || lower.contains("new")
        || lower.contains("make")
        || lower.contains("create")))
    || (lower.contains("unique id") && (lower.contains("generate")
        || lower.contains("new")
        || lower.contains("make")
        || lower.contains("create")))
        {
            return Some(SkillCall {
                skill_id: "uuid".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        // memory_dump: "memory dump", "dump memory"
        if lower.contains("memory dump") || lower.contains("dump memory") {
            return Some(SkillCall {
                skill_id: "memory_dump".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        // help: "help", "show skills", "what can you do"
        if lower == "help" 
            || lower.contains("what can you do")
            || lower.contains("show skills")
            || lower.contains("list skills")
            || lower.contains("available skills")
        {
            return Some(SkillCall {
                skill_id: "help".to_string(),
                args: serde_json::json!({}),
                semantic: None,
            });
        }

        None
    }

    // ------------------------------------------------------------------------
    // Semantic Skill Routing + Deterministic Argument Fusion
    // ------------------------------------------------------------------------

    fn route_semantic(&self, raw_text: &str) -> RouteDecision {
        let scored = match_skills(raw_text);

        // If we have no semantic candidates at all, fall back directly.
        if scored.is_empty() {
            return RouteDecision::InferenceCall(InferenceCall {
                prompt: raw_text.to_string(),
                mode: InferenceMode::Auto,
            });
        }

        const SKILL_MIN: f32 = 0.30;
        const FUSED_MIN: f32 = 0.45;
        const ARG_TRUST_MIN: f32 = 0.45;

        let mut best_skill_id: Option<String> = None;
        let mut best_args: Option<Value> = None;
        let mut best_semantic: Option<SemanticConfidence> = None;
        let mut best_fused: f32 = 0.0;

        for (skill_id, skill_score_raw) in scored.iter() {
            let skill_score = clamp_01(*skill_score_raw);
            if skill_score < SKILL_MIN {
                continue;
            }

            let ArgExtractionResult { args, confidence: arg_conf_raw } =
                extract_args(skill_id.as_str(), raw_text);
            let arg_conf = clamp_01(arg_conf_raw);

            let fused = fuse_scores(skill_score, arg_conf);
            if fused < FUSED_MIN {
                continue;
            }

            let final_args = if arg_conf >= ARG_TRUST_MIN {
                args
            } else {
                serde_json::json!({ "query": raw_text })
            };

            if fused > best_fused {
                best_fused = fused;
                best_skill_id = Some(skill_id.clone());
                best_args = Some(final_args);
                best_semantic = Some(SemanticConfidence {
                    skill_score,
                    arg_confidence: arg_conf,
                });
            }
        }

        if let (Some(skill_id), Some(args), Some(semantic)) =
            (best_skill_id, best_args, best_semantic)
        {
            return RouteDecision::SkillCall(SkillCall {
                skill_id,
                args,
                semantic: Some(semantic),
            });
        }

        // No candidate cleared thresholds, route to inference.
        RouteDecision::InferenceCall(InferenceCall {
            prompt: raw_text.to_string(),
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
// Score Helpers
// ----------------------------------------------------------------------------
// These helpers keep score handling predictable and explicit.
// ============================================================================

fn clamp_01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

fn fuse_scores(skill_score: f32, arg_confidence: f32) -> f32 {
    // Weighted blend:
    //   - skill_score carries most of the weight
    //   - arg_confidence provides an additional boost when arguments are solid
    let s = clamp_01(skill_score);
    let a = clamp_01(arg_confidence);

    0.65 * s + 0.35 * a
}

// ============================================================================
// END OF FILE
// ============================================================================
