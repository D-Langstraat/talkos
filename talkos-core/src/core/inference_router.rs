// ============================================================================
// File: talkos-core/src/core/inference_router.rs
// Module: Inference Router
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Decides what happens with a line of text in the older shell of TalkOS
// (talkos-shell): run a skill, give a fixed answer, or ask the language model.
//
// The order in which a text is looked at:
//   1. An action that waits for a "yes" or a "no"
//   2. Words that ask for an action, like "delete all files"
//   3. Canon: questions that have one fixed, true answer
//   4. Short system phrases, like "repeat that" and "open ..."
//   5. Common phrases that belong to one skill
//   6. Skills by the score of their words, together with their arguments
//   7. The language model, for everything else
//
//   - Why this order: rules come first, because they always do the same. The
//     model is only asked when no rule fits.
//   - Used by: the message bus and talkos-shell. The desktop assistant in
//     `assistant/` does not go through here.
//   - Limit: the actions of step 2 are recognized, but none is carried out.
//     The model is told to explain that.
// ============================================================================

use crate::core::ai_router::arg_extract::{extract_args, ArgExtractionResult};
use crate::core::ai_router::embedding::match_skills;
use crate::core::ai_router::{self, AiRouterBackend, AiRouterConfig};
use crate::core::canon::CanonResolver;
use crate::core::characters::CharacterRegistry;
use crate::core::memory::MemoryCache;
use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::skill::SkillResult;
use crate::interprocess_communication::messages::{CoreToShellMessage, ShellToCoreMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, Mutex};

// ============================================================================
// Internal Helpers: Math
// ============================================================================

/// Returns true if the text looks like something to calculate.
///
/// It is a rough guess: a word like "calculate" at the start, or a sign or word
/// of arithmetic anywhere in the text, is enough.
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
// Integration Points: What the Router Decides
// ============================================================================

/// Says which source gave a fixed answer, for logs and for finding mistakes.
///
/// The order is the order of trust. Only the first two are used now. The others
/// are planned, and nothing returns them yet.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CanonSource {
    /// Layer 1: What is true about TalkOS itself
    OsCanon,

    /// Layer 2: What is true about the character
    CharacterCanon,

    /// Layer 3: Something that the user has corrected (planned)
    #[allow(dead_code)]
    UserCorrection,

    /// Layer 4: Something that the user wants to be kept for good (planned)
    #[allow(dead_code)]
    PinnedMemory,

    /// Layer 5: Something remembered from a conversation (planned)
    #[allow(dead_code)]
    Memory,

    /// Layer 6: What was said just before (planned)
    #[allow(dead_code)]
    Context,
}

/// A fixed answer to a question.
///
/// The shell has to show it as it is and must not send it to the language
/// model. That is how questions about TalkOS itself get no invented answers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CanonResponse {
    /// The deterministic answer to return
    pub answer: String,

    /// Which canon layer provided this answer
    pub source: CanonSource,
}

/// What should happen with a text. This goes back to the shell, which carries
/// it out.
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

/// How sure the router was, from 0 to 1: about the skill, and about its
/// arguments.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticConfidence {
    pub skill_score: f32,
    pub arg_confidence: f32,
}

/// A skill to run, with its arguments as JSON. `semantic` is empty when a fixed
/// rule has chosen the skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCall {
    pub skill_id: String,
    pub args: Value,
    pub semantic: Option<SemanticConfidence>,
}

/// A text for the language model, and which model it is meant for.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InferenceCall {
    pub prompt: String,
    pub mode: InferenceMode,
}

/// Which model to use. With `Auto` the choice is left to the part that sends
/// the request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InferenceMode {
    Local,
    Cloud,
    Auto,
}

// ============================================================================
// Integration Points: What the Router Gets
// ============================================================================

/// A text to route. `meta` is JSON with what is known about it, such as where
/// it came from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRequest {
    pub text: String,
    pub meta: Value,
}

// ============================================================================
// InferenceRouter
// ============================================================================

/// The router. It holds what the rules need: memory, skills, canon and
/// characters.
///
/// `pending_action` has a lock, because `route` only borrows the router and
/// still has to change it.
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
// Internal Helpers: Types for Actions
// ============================================================================

/// An action that could destroy something and waits for the user's answer.
#[derive(Debug, Clone)]
struct PendingAction {
    /// The original user input that triggered this action
    original_input: String,

    /// The type of action (delete, remove, clear, etc.)
    action_type: String,

    /// Target of the action (files, folder, memory, etc.)
    action_target: String,
}

/// An action that was recognized in what the user typed.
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

/// What an answer to a waiting action means.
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
    // ============================================================================
    // Initialization
    // ============================================================================

    /// Makes a router with the default AI settings, which only use rules.
    ///
    /// A program that has a language model can use `new_with_ai` instead.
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

    /// Makes a router with AI settings and a backend from the caller.
    ///
    /// This is how a local or cloud model is connected from another crate, because
    /// talkos-core has no client of its own. The backend is asked for the texts
    /// that no rule has decided.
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
    // Internal Helpers: Finding Actions
    // ========================================================================

    /// Looks for an action in a text: a verb like "delete" together with a target
    /// like "folder", or a word like "all" or "yesterday".
    ///
    /// Returns `None` for no action, and for a question about how to do one. It
    /// runs before canon, so that a command is not answered like a question.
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

        // Words for how much is meant. One of them alone counts as an action.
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

        // An action needs a verb and a target, or one of the scope words.
        if (has_imperative && has_target) || has_scope {
            // Special handling for ambiguous "memory" term
            if let Some(intent) = self.resolve_memory_ambiguity(
                &lower,
                detected_verb.as_deref(),
                detected_target.as_deref(),
            ) {
                return Some(intent);
            }

            // A question about how to do it is no action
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

    /// Decides what "memory" or "memories" means: files with that name, or what
    /// TalkOS remembers.
    ///
    /// `lower` is the text in small letters, and `verb` and `target` are what was
    /// found in it. Returns an action on files if words like "folder" are there. In
    /// any other case it returns `None`, and the caller goes on with its own checks.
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
            // It is about files
            Some(ActionIntent {
                action_type: verb.unwrap_or("delete").to_string(),
                target: "filesystem".to_string(),
                is_destructive: true,
                original_text: lower.to_string(),
            })
        } else if has_memory_context {
            // It is about what TalkOS remembers: the caller decides
            None
        } else {
            // Nobody can tell: the caller decides
            None
        }
    }

    /// Returns true if the text asks how something is done and does not ask to do
    /// it. `lower` is the text in small letters.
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

    /// Returns true for a verb that can destroy something. No verb gives false.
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

    /// Reads an answer to a waiting action: yes, no, or something else.
    fn detect_confirmation(&self, text: &str) -> ConfirmationResult {
        let lower = text.trim().trim_end_matches(['.', '!']).to_lowercase();

        // A no is read first, wherever it stands.
        if crate::core::assistant::has_a_no(&lower) || lower.starts_with("never mind") {
            return ConfirmationResult::Cancelled;
        }
        // Only an answer that is exactly one of these is a yes. Anything longer
        // is treated as something new.
        let confirmations = [
            "confirm delete",
            "confirm",
            "yes delete",
            "yes",
            "yes please",
            "proceed",
            "do it",
            "delete",
        ];
        if confirmations.contains(&lower.as_str()) {
            return ConfirmationResult::Confirmed;
        }

        ConfirmationResult::Neither
    }

    // ========================================================================
    // Integration Points: Messages
    // ========================================================================
    /// Routes a message from the shell and returns the message to send back.
    ///
    /// Only `UserText` is routed. Any other message gives an error message.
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
    // Public API: Routing
    // ========================================================================
    /// Decides what should happen with a text.
    ///
    /// The rules go first. What they leave for the language model is given to
    /// the AI backend, if that is turned on, and the backend may decide
    /// something else.
    pub fn route(&self, req: UserRequest) -> RouteDecision {
        let baseline = self.route_rule_based(&req);

        // Canon responses are deterministic and MUST NOT be re-routed!
        // Only InferenceCall decisions can be enhanced by AI routing.
        match baseline {
            RouteDecision::CanonResponse(_) => {
                // Canon response - return immediately, never re-route
                log::debug!("[CANON DEBUG] [STOP] Canon response bypassing AI routing");
                baseline
            }
            RouteDecision::InferenceCall(inf_call) if self.ai_config.enabled => {
                // Preserve InferenceCalls with system notes (e.g., from action detection)
                // These contain critical context that must not be discarded
                if inf_call.prompt.starts_with("System note:") {
                    log::debug!("[ROUTING DEBUG] Preserving InferenceCall with system note");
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
    // Internal Helpers: The Rules in Their Order
    // ========================================================================

    /// Goes through all the rules and returns the first decision. This is the
    /// order from the file header. An empty text gives an empty request to the
    /// model.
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
                drop(pending_guard); // The lock is taken again below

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
        // GATE 0: LOOK FOR AN ACTION (runs BEFORE canon)
        // ====================================================================
        // This keeps a command like "delete all files" from being answered like
        // a question about files.
        // ====================================================================
        if let Some(action_intent) = self.detect_action_intent(&raw_text) {
            log::debug!(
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
        // Some questions have one true answer, and that is given without the
        // model, so that nothing about TalkOS or the character is invented.
        // What is true about TalkOS goes before what the character says.
        // ====================================================================

        log::debug!("[CANON DEBUG] Checking canon for: '{}'", raw_text);

        // Get active character ID from memory (default to "paco" if not set)
        let active_character_id = self
            .memory
            .get("active_character")
            .ok()
            .flatten()
            .map(|entry| entry.value)
            .unwrap_or_else(|| "paco".to_string());

        log::debug!(
            "[CANON DEBUG] Active character ID: '{}'",
            active_character_id
        );

        // Get the character from registry
        if let Some(character) = self.character_registry.get(&active_character_id) {
            log::debug!("[CANON DEBUG] Character found: {}", character.name());

            // Resolve through canon hierarchy with source tracking
            if let Some((canon_answer, canon_source)) = self
                .canon_resolver
                .resolve_with_source(&raw_text, character.character_canon())
            {
                log::debug!(
                    "[CANON DEBUG] [OK] CANON MATCH! Source: {:?}, Answer: '{}'",
                    canon_source,
                    canon_answer
                );
                // Everything below is skipped, the skills and the model too.
                return RouteDecision::CanonResponse(CanonResponse {
                    answer: canon_answer,
                    source: canon_source,
                });
            } else {
                log::debug!("[CANON DEBUG] [FAIL] No canon match for this question");
            }
        } else {
            log::debug!(
                "[CANON DEBUG] [WARN] Character '{}' not found in registry!",
                active_character_id
            );
        }

        // No canon match - proceed with normal routing logic
        log::debug!("[CANON DEBUG] Proceeding to normal routing\n");

        // Write down what was said, and where it came from.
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

        // Remember the text for a later "repeat that".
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

    /// Tries the short system phrases: repeat the last text, open the last app
    /// again, or open an app by name. `lower` is `raw_text` in small letters.
    /// Returns `None` if it is none of them.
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

    /// Finds the skill for a very common phrase, and returns it with its
    /// arguments. `lower` is `raw_text` in small letters. The first rule that
    /// fits wins, so their order matters.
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

    /// Chooses a skill by the score of its words and by how well its arguments
    /// could be read. If none is good enough, the text goes to the model.
    fn route_semantic(&self, raw_text: &str) -> RouteDecision {
        let scored = match_skills(raw_text);

        // If we have no semantic candidates at all, fall back directly.
        if scored.is_empty() {
            return RouteDecision::InferenceCall(InferenceCall {
                prompt: raw_text.to_string(),
                mode: InferenceMode::Auto,
            });
        }

        // These were set by hand. The first is for the skill alone, the second
        // for skill and arguments together, and below the third the arguments
        // are not trusted.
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

            // Without good arguments the skill gets the whole text and has to
            // find out by itself.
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
    // Public API: Shortcuts
    // ========================================================================
    /// Routes a text about which nothing else is known.
    pub fn route_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({}),
        })
    }

    /// Routes a text that was spoken. The only difference is the source that is
    /// written down with it.
    pub fn route_speech_text(&self, text: &str) -> RouteDecision {
        self.route(UserRequest {
            text: text.to_string(),
            meta: serde_json::json!({ "source": "speech_pipeline" }),
        })
    }

    /// Runs a skill by its id and returns its result.
    pub fn execute_skill(&self, skill_id: &str, args: Value) -> SkillResult {
        self.skills.execute(skill_id, args)
    }

    /// Returns the list of skills. It is shared and not copied.
    pub fn skills(&self) -> Arc<SkillRegistry> {
        Arc::clone(&self.skills)
    }

    /// Returns a handle to the memory that the router uses.
    pub fn memory(&self) -> MemoryCache {
        self.memory.clone()
    }

    /// Returns the AI settings that the router was made with.
    pub fn ai_config(&self) -> &AiRouterConfig {
        &self.ai_config
    }
}

// ============================================================================
// Internal Helpers: Scores
// ============================================================================

/// Returns the number, moved into the range from 0 to 1.
fn clamp_01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Returns one score from the score of a skill and the trust in its arguments,
/// both from 0 to 1.
fn fuse_scores(skill_score: f32, arg_confidence: f32) -> f32 {
    // The skill counts about twice as much as the arguments.
    let s = clamp_01(skill_score);
    let a = clamp_01(arg_confidence);

    0.65 * s + 0.35 * a
}

// END OF FILE
