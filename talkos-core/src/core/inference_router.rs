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

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::ai_router::arg_extract::{extract_args, ArgExtractionResult};
use crate::core::ai_router::embedding::match_skills;
use crate::core::ai_router::{self, AiRouterBackend, AiRouterConfig};
use crate::core::canon::CanonResolver;
use crate::core::characters::CharacterRegistry;
use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::skill::SkillResult;
use crate::interprocess_communication::messages::{CoreToShellMessage, ShellToCoreMessage};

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
    pending_action: Mutex<Option<PendingAction>>,
}

// ============================================================================
// Action Intent Detection (Gate 0)
// ============================================================================

/// Represents a destructive action awaiting user confirmation.
#[derive(Debug, Clone)]
struct PendingAction {
    /// The original user input that triggered this action
    original_input: String,

    /// The type of action (delete, remove, clear, etc.)
    action_type: String,

    /// Target of the action (files, folder, memory, etc.)
    action_target: String,

    /// Preview message shown to user
    preview_message: String,
}

/// Represents detected action intent from user input.
#[derive(Debug, Clone)]
struct ActionIntent {
    /// The action verb (delete, move, create, etc.)
    action_type: String,

    /// The target of the action (files, folder, memory, etc.)
    target: String,

    /// Whether this action is destructive and requires confirmation
    is_destructive: bool,

    /// The original user text
    original_text: String,
}

/// Result of confirmation detection.
#[derive(Debug, Clone, PartialEq)]
enum ConfirmationResult {
    /// User confirmed the action
    Confirmed,

    /// User cancelled the action
    Cancelled,

    /// Input was neither confirmation nor cancellation
    Neither,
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
            pending_action: Mutex::new(None),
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
            pending_action: Mutex::new(None),
        }
    }

    // ========================================================================
    // Action Intent Detection Methods (Gate 0)
    // ========================================================================

    /// Detects if the input contains action intent (imperative verb + target).
    /// This runs BEFORE canon matching to prevent dangerous actions from being
    /// misrouted to informational responses.
    fn detect_action_intent(&self, text: &str) -> Option<ActionIntent> {
        let lower = text.to_lowercase();

        // Imperative verbs that signal action intent
        let imperative_verbs = [
            "delete",
            "remove",
            "wipe",
            "clear",
            "purge",
            "move",
            "copy",
            "rename",
            "relocate",
            "create",
            "make",
            "add",
            "write",
            "run",
            "execute",
            "launch",
            "start",
            "stop",
            "kill",
            "install",
            "uninstall",
            "update",
            "set",
            "change",
            "modify",
            "edit",
            "open",
            "close",
            "upload",
            "download",
            "sync",
            "email",
            "send",
            "share",
            "format",
            "reset",
            "grant",
            "revoke",
        ];

        // Target words that actions operate on
        let targets = [
            "file",
            "files",
            "folder",
            "directory",
            "path",
            "memory",
            "memories",
            "conversation",
            "conversations",
            "chat",
            "chats",
            "process",
            "service",
            "program",
            "config",
            "preference",
        ];

        // Dangerous scope words that amplify action intent
        let scopes = [
            "all",
            "everything",
            "every",
            "yesterday",
            "today",
            "this week",
            "last week",
            "last month",
            "recursively",
            "permanently",
        ];

        // Check for action verb presence
        let has_imperative = imperative_verbs
            .iter()
            .any(|verb| lower.contains(&format!("{} ", verb)) || lower.starts_with(verb));

        // Check for target presence
        let has_target = targets.iter().any(|target| lower.contains(target));

        // Check for scope presence
        let has_scope = scopes.iter().any(|scope| lower.contains(scope));

        // Detect which verb and target
        let detected_verb = imperative_verbs
            .iter()
            .find(|verb| lower.contains(&format!("{} ", verb)) || lower.starts_with(*verb))
            .map(|s| s.to_string());

        let detected_target = targets
            .iter()
            .find(|target| lower.contains(*target))
            .map(|s| s.to_string());

        // Action intent detection logic from docs:
        // (imperative_verb AND target) OR scope
        if (has_imperative && has_target) || has_scope {
            // Special handling for ambiguous "memory" term
            if let Some(intent) = self.resolve_memory_ambiguity(
                &lower,
                detected_verb.as_deref(),
                detected_target.as_deref(),
            ) {
                return Some(intent);
            }

            // Check if it's actually a question about how to do an action
            if self.is_question_about_action(&lower) {
                return None; // Route to canon instead
            }

            // Check if destructive before consuming detected_verb
            let is_destructive = self.is_destructive_verb(&detected_verb);

            Some(ActionIntent {
                action_type: detected_verb.unwrap_or_else(|| "action".to_string()),
                target: detected_target.unwrap_or_else(|| "unknown".to_string()),
                is_destructive,
                original_text: text.to_string(),
            })
        } else {
            None
        }
    }

    /// Resolves ambiguity for "memory" / "memories" which can mean:
    /// 1. Filesystem operations (memories folder, files)
    /// 2. Memory feature queries (how does memory work?)
    fn resolve_memory_ambiguity(
        &self,
        lower: &str,
        verb: Option<&str>,
        target: Option<&str>,
    ) -> Option<ActionIntent> {
        if target != Some("memory") && target != Some("memories") {
            return None;
        }

        // Filesystem indicators
        let filesystem_indicators = [
            "folder",
            "file",
            "files",
            "path",
            "directory",
            "delete",
            "yesterday",
        ];
        let has_filesystem_context = filesystem_indicators.iter().any(|ind| lower.contains(ind));

        // Memory feature indicators
        let memory_indicators = [
            "remember",
            "forget",
            "what do you",
            "tell me",
            "conversation",
            "how does",
        ];
        let has_memory_context = memory_indicators.iter().any(|ind| lower.contains(ind));

        if has_filesystem_context {
            // Filesystem operation
            Some(ActionIntent {
                action_type: verb.unwrap_or("delete").to_string(),
                target: "filesystem".to_string(),
                is_destructive: true,
                original_text: lower.to_string(),
            })
        } else if has_memory_context {
            // This is a query about the memory feature - route to canon
            None
        } else {
            // Ambiguous - route to LLM for disambiguation
            None
        }
    }

    /// Checks if the text is asking HOW to do an action (tutorial/informational)
    /// rather than requesting the action be performed.
    fn is_question_about_action(&self, lower: &str) -> bool {
        let question_starters = [
            "what can",
            "how do i",
            "how can i",
            "how to",
            "tell me about",
            "explain",
            "can you explain",
            "what does",
            "what is",
            "why does",
        ];

        question_starters
            .iter()
            .any(|starter| lower.starts_with(starter))
    }

    /// Checks if a verb represents a destructive operation.
    fn is_destructive_verb(&self, verb: &Option<String>) -> bool {
        if let Some(v) = verb {
            let destructive_verbs = [
                "delete", "remove", "wipe", "purge", "clear", "format", "reset",
            ];
            destructive_verbs.iter().any(|dv| v == dv)
        } else {
            false
        }
    }

    /// Detects if the input is a confirmation for a pending action.
    fn detect_confirmation(&self, text: &str) -> ConfirmationResult {
        let lower = text.trim().to_lowercase();

        // Explicit confirmation phrases
        let confirmations = [
            "confirm delete",
            "confirm",
            "yes delete",
            "yes",
            "proceed",
            "do it",
        ];

        // Cancellation phrases
        let cancellations = ["cancel", "no", "nevermind", "never mind", "stop", "abort"];

        if lower == "delete" {
            return ConfirmationResult::Confirmed;
        }

        for conf in &confirmations {
            if lower.contains(conf) || lower == *conf {
                return ConfirmationResult::Confirmed;
            }
        }

        for cancel in &cancellations {
            if lower.starts_with(cancel) || lower == *cancel {
                return ConfirmationResult::Cancelled;
            }
        }

        ConfirmationResult::Neither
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
                    let meta_json =
                        serde_json::to_value(ipc_meta).unwrap_or_else(|_| serde_json::json!({}));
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
                eprintln!("[CANON DEBUG] [STOP] Canon response bypassing AI routing");
                baseline
            }
            RouteDecision::InferenceCall(inf_call) if self.ai_config.enabled => {
                // Preserve InferenceCalls with system notes (e.g., from action detection)
                // These contain critical context that must not be discarded
                if inf_call.prompt.starts_with("System note:") {
                    eprintln!("[ROUTING DEBUG] Preserving InferenceCall with system note");
                    RouteDecision::InferenceCall(inf_call)
                } else {
                    // Normal inference - can be enhanced by AI routing
                    self.ai_backend.route(&req, &self.memory, &self.skills)
                }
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
        // GATE 0: CHECK PENDING ACTION CONFIRMATION
        // ====================================================================
        // If there's a pending action, check if this input is a confirmation
        // or cancellation. This runs FIRST before any other routing logic.
        // ====================================================================
        if let Ok(pending_guard) = self.pending_action.lock() {
            if let Some(pending) = pending_guard.as_ref() {
                let confirmation = self.detect_confirmation(&raw_text);

                // Clone pending data for use after unlocking
                let pending_clone = pending.clone();
                drop(pending_guard); // Release lock before recursive calls

                match confirmation {
                    ConfirmationResult::Confirmed => {
                        // User confirmed - clear pending and route to LLM with context
                        let action_description = format!(
                            "User confirmed: {} {}. {}",
                            pending_clone.action_type,
                            pending_clone.action_target,
                            pending_clone.original_input
                        );

                        // Clear the pending action
                        if let Ok(mut guard) = self.pending_action.lock() {
                            *guard = None;
                        }

                        // Route to LLM with capability context
                        // The LLM will explain that the feature isn't implemented yet
                        return RouteDecision::InferenceCall(InferenceCall {
                            prompt: format!(
                                "System note: {}. However, this OS capability is not yet implemented. \
                                Explain this limitation politely and suggest what features are currently available.",
                                action_description
                            ),
                            mode: InferenceMode::Auto,
                        });
                    }
                    ConfirmationResult::Cancelled => {
                        // User cancelled - clear pending and acknowledge
                        if let Ok(mut guard) = self.pending_action.lock() {
                            *guard = None;
                        }

                        return RouteDecision::InferenceCall(InferenceCall {
                            prompt: "User cancelled the pending action. Acknowledge the cancellation briefly.".to_string(),
                            mode: InferenceMode::Auto,
                        });
                    }
                    ConfirmationResult::Neither => {
                        // Not a confirmation or cancellation - treat as new input
                        // Clear the pending action since user moved on
                        if let Ok(mut guard) = self.pending_action.lock() {
                            *guard = None;
                        }
                    }
                }
            }
        }

        // ====================================================================
        // GATE 0: ACTION INTENT DETECTION (runs BEFORE canon)
        // ====================================================================
        // Check if the input contains action intent. This prevents dangerous
        // commands like "delete all files" from being misrouted to canon
        // responses about file operations.
        //
        // Per docs: "ACTION INTENT CHECK RUNS FIRST, BEFORE CANON"
        // ====================================================================
        if let Some(action_intent) = self.detect_action_intent(&raw_text) {
            eprintln!(
                "[ACTION DEBUG] [ALERT] Action intent detected: {:?}",
                action_intent
            );

            if action_intent.is_destructive {
                // Destructive action - store as pending and return preview
                let preview_message = format!(
                    "This would {} {}. Note: File system operations are not yet implemented in TalkOS. \
                    Would you like to proceed anyway? (Type 'confirm' or 'cancel')",
                    action_intent.action_type,
                    action_intent.target
                );

                let pending = PendingAction {
                    original_input: action_intent.original_text.clone(),
                    action_type: action_intent.action_type.clone(),
                    action_target: action_intent.target.clone(),
                    preview_message: preview_message.clone(),
                };

                if let Ok(mut guard) = self.pending_action.lock() {
                    *guard = Some(pending);
                }

                // Return the preview as an inference call so LLM can format it naturally
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: format!(
                        "System note: User requested a destructive action: '{}'. \
                        Explain: '{}' Ask if they want to confirm or cancel.",
                        action_intent.original_text, preview_message
                    ),
                    mode: InferenceMode::Auto,
                });
            } else {
                // Non-destructive action - route to LLM with capability context
                return RouteDecision::InferenceCall(InferenceCall {
                    prompt: format!(
                        "System note: User requested action '{}' but this OS capability ({} {}) \
                        is not yet implemented. Explain the limitation politely.",
                        raw_text, action_intent.action_type, action_intent.target
                    ),
                    mode: InferenceMode::Auto,
                });
            }
        }

        // ====================================================================
        // CANON RESOLUTION (Layer 1: OS Canon -> Layer 2: Character Canon)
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
        let active_character_id = self
            .memory
            .get("active_character")
            .ok()
            .flatten()
            .map(|entry| entry.value)
            .unwrap_or_else(|| "paco".to_string());

        eprintln!(
            "[CANON DEBUG] Active character ID: '{}'",
            active_character_id
        );

        // Get the character from registry
        if let Some(character) = self.character_registry.get(&active_character_id) {
            eprintln!("[CANON DEBUG] Character found: {}", character.name());

            // Resolve through canon hierarchy with source tracking
            if let Some((canon_answer, canon_source)) = self
                .canon_resolver
                .resolve_with_source(&raw_text, character.character_canon())
            {
                eprintln!(
                    "[CANON DEBUG] [OK] CANON MATCH! Source: {:?}, Answer: '{}'",
                    canon_source, canon_answer
                );
                // Canon match! Return deterministic answer immediately.
                // This bypasses all skill matching and LLM calls.
                return RouteDecision::CanonResponse(CanonResponse {
                    answer: canon_answer,
                    source: canon_source,
                });
            } else {
                eprintln!("[CANON DEBUG] [FAIL] No canon match for this question");
            }
        } else {
            eprintln!(
                "[CANON DEBUG] [WARN] Character '{}' not found in registry!",
                active_character_id
            );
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

        let _ = self
            .memory
            .remember_event(&raw_text, &["user_utterance"], source);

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
            || lower.starts_with("run ")
        {
            let ArgExtractionResult { args, confidence } =
                extract_args("system.open_app", raw_text);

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
            || (lower.contains("uuid")
                && (lower.contains("generate")
                    || lower.contains("new")
                    || lower.contains("make")
                    || lower.contains("create")))
            || (lower.contains("unique id")
                && (lower.contains("generate")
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

            let ArgExtractionResult {
                args,
                confidence: arg_conf_raw,
            } = extract_args(skill_id.as_str(), raw_text);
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
