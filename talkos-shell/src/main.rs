// ============================================================================
// File: talkos-shell/src/main.rs
// Module: TalkOS Shell (Interactive Loop)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Developer-facing shell for TalkOS. Provides a simple text interface to
// exercise Core end-to-end with:
//
//   - Text REPL input
//   - IPC message round-trips
//   - Skill execution via /skill
//   - Voice pipeline dev commands (stubbed backends only)
//   - CONVERSATION MEMORY for multi-turn LLM interactions
//
// This shell exists only for early dev and debugging. It is not a final UI.
//
// LLM INTEGRATION NOTE
// --------------------
// When the router falls back to an InferenceCall, this shell now:
//
//   - Builds a concrete LlmRequest WITH CONVERSATION HISTORY
//   - Shows a debug preview of that request
//   - Sends it to the Ollama-backed LLM client (talkos-llm-ollama crate)
//   - Stores the response in conversation history
//   - Prints the returned text and basic timing metrics
//
// Flow:
//   InferenceRouter -> InferenceCall -> LlmRequest (+ history) -> OllamaClient -> LlmResponse
//
// CONVERSATION MEMORY
// -------------------
// The shell now maintains a conversation history as a vector of (role, message)
// tuples. This history is formatted into the prompt when calling the LLM,
// enabling multi-turn conversations where the assistant can reference earlier
// parts of the dialogue.
//
// History structure:
//   Vec<(String, String)> where first element is role ("user" or "assistant")
//   and second element is the message content.
//
// This keeps the LLM wiring explicit and localized to the shell binary.
// ============================================================================

use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::env;


use talkos_core::core::ai_router::{LlmClient, LlmRequest};
use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::speech_pipeline::SpeechPipeline;
use talkos_core::core::stt::{WhisperSTTBackend, SpeechToTextBackend};
use talkos_core::core::tts::{TtsBackend, PiperTtsBackend, OpenAiTtsBackend, VoiceRouter};
use talkos_core::config::VoiceConfig;
use talkos_core::core::voice_input::CpalAudioBackend;
use talkos_core::core::voice_input::cpal_backend::CpalConfig;

// Builtin skills
use talkos_core::core::skills::registry::SkillRegistry;

use talkos_core::core::skills::builtin::echo::EchoSkill;
use talkos_core::core::skills::builtin::open_app::OpenAppSkill;
use talkos_core::core::skills::builtin::sys_info::SysInfoSkill;

use talkos_core::core::skills::builtin::system_time::SystemTimeSkill;
use talkos_core::core::skills::builtin::system_list_dir::ListDirSkill;
use talkos_core::core::skills::builtin::system_calc::CalcSkill;
use talkos_core::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use talkos_core::core::skills::builtin::system_weather::WeatherSkill;

use talkos_core::core::skills::builtin::uuid::UuidSkill;
use talkos_core::core::skills::builtin::help::HelpSkill;

use talkos_core::interprocess_communication::bus::IpcBus;
use talkos_core::interprocess_communication::messages::{
    CoreToShellMessage, IpcMessage, IpcMeta, ShellToCoreMessage,
};

use talkos_llm_ollama::OllamaClient;

/// Configuration for conversation history token limits
#[derive(Debug, Clone)]
pub struct ConversationConfig {
    /// Maximum tokens to keep in conversation history
    pub max_context_tokens: usize,
    /// Number of recent message pairs to always preserve
    pub min_recent_pairs: usize,
}

impl Default for ConversationConfig {
    fn default() -> Self {
        Self {
            max_context_tokens: Self::get_max_tokens_from_env(),
            min_recent_pairs: 3, // Keep at least last 3 exchanges
        }
    }
}

impl ConversationConfig {
    /// Read max tokens from environment variable, with sensible default
    fn get_max_tokens_from_env() -> usize {
        env::var("TALKOS_MAX_CONTEXT_TOKENS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(6000) // Default: 6000 tokens (safe for 8K models)
    }
}

/// Conversation history with token management
#[derive(Clone)]
pub struct ConversationHistory {
    messages: Vec<(String, String)>, // (role, message) tuples
    config: ConversationConfig,
    last_prune_info: Option<PruneInfo>,
}

#[derive(Debug, Clone)]
struct PruneInfo {
    messages_before: usize,
    messages_after: usize,
    tokens_before: usize,
    tokens_after: usize,
}

impl ConversationHistory {
    pub fn new() -> Self {
        Self::with_config(ConversationConfig::default())
    }

    pub fn with_config(config: ConversationConfig) -> Self {
        Self {
            messages: Vec::new(),
            config,
            last_prune_info: None,
        }
    }

    /// Estimate token count for text using simple heuristic
    /// Approximation: ~4 characters per token (conservative for English)
    fn estimate_tokens(text: &str) -> usize {
        // Using 4 chars/token is conservative and works well for English
        // For more accuracy, could integrate tiktoken-rs in the future
        (text.len() + 3) / 4 // Round up division
    }

    /// Get total token count of entire conversation
    pub fn token_count(&self) -> usize {
        self.messages
            .iter()
            .map(|(role, msg)| {
                let role_tokens = Self::estimate_tokens(role);
                let msg_tokens = Self::estimate_tokens(msg);
                // Add 4 tokens for formatting overhead (role prefix, newlines, etc.)
                role_tokens + msg_tokens + 4
            })
            .sum()
    }

    /// Get token count for a specific message pair (user + assistant)
    fn pair_token_count(&self, user_idx: usize) -> usize {
        if user_idx >= self.messages.len() {
            return 0;
        }

        let mut count = 0;

        // Count user message
        let (role, msg) = &self.messages[user_idx];
        count += Self::estimate_tokens(role) + Self::estimate_tokens(msg) + 4;

        // Count assistant message if it exists
        if user_idx + 1 < self.messages.len() {
            let (role, msg) = &self.messages[user_idx + 1];
            count += Self::estimate_tokens(role) + Self::estimate_tokens(msg) + 4;
        }

        count
    }

    /// Check if history needs pruning
    pub fn needs_pruning(&self) -> bool {
        self.token_count() > self.config.max_context_tokens
    }

    /// Prune conversation history to fit within token limit
    /// Strategy: Keep first message (context) + recent messages, prune middle
    pub fn prune_to_limit(&mut self) {
        if !self.needs_pruning() {
            return;
        }

        let tokens_before = self.token_count();
        let messages_before = self.messages.len();

        // Calculate minimum messages to keep (message pairs)
        let min_messages_to_keep = self.config.min_recent_pairs * 2;

        if self.messages.len() <= min_messages_to_keep {
            // Too few messages to prune effectively
            return;
        }

        // Strategy: Smart pruning that preserves conversation structure
        // 1. Always keep first message (conversation opener/context)
        // 2. Always keep last N pairs (recent context)
        // 3. Remove oldest messages from the middle

        let max_tokens = self.config.max_context_tokens;
        let mut pruned_messages = Vec::new();

        // Step 1: Try to keep first message if it's not too large
        let first_msg_tokens = if !self.messages.is_empty() {
            let (role, msg) = &self.messages[0];
            Self::estimate_tokens(role) + Self::estimate_tokens(msg) + 4
        } else {
            0
        };

        let keep_first = first_msg_tokens < max_tokens / 10; // Only if < 10% of budget

        if keep_first && !self.messages.is_empty() {
            pruned_messages.push(self.messages[0].clone());
        }

        // Step 2: Calculate how many recent pairs we can keep
        let recent_start_idx = self.messages.len().saturating_sub(min_messages_to_keep);
        let mut recent_tokens = 0;

        for i in recent_start_idx..self.messages.len() {
            let (role, msg) = &self.messages[i];
            recent_tokens += Self::estimate_tokens(role) + Self::estimate_tokens(msg) + 4;
        }

        // Step 3: Add middle messages if budget allows
        let remaining_budget = max_tokens
            .saturating_sub(if keep_first { first_msg_tokens } else { 0 })
            .saturating_sub(recent_tokens);

        let start_idx = if keep_first { 1 } else { 0 };
        let end_idx = recent_start_idx;

        if start_idx < end_idx && remaining_budget > 0 {
            let mut middle_tokens = 0;

            // Add message pairs from the middle until we hit budget
            // Go backwards to keep more recent middle messages
            for i in (start_idx..end_idx).rev().step_by(2) {
                let pair_tokens = self.pair_token_count(i);

                if middle_tokens + pair_tokens <= remaining_budget {
                    middle_tokens += pair_tokens;
                } else {
                    break;
                }
            }

            // Now add the messages we can afford, going forward
            let mut accumulated = 0;
            for i in (start_idx..end_idx).rev().step_by(2) {
                let pair_tokens = self.pair_token_count(i);

                if accumulated + pair_tokens <= remaining_budget {
                    accumulated += pair_tokens;
                } else {
                    // Add remaining pairs from this point forward
                    for j in (i + 2)..end_idx {
                        pruned_messages.push(self.messages[j].clone());
                    }
                    break;
                }
            }

            // If we can fit all middle messages
            if accumulated < remaining_budget {
                for i in start_idx..end_idx {
                    pruned_messages.push(self.messages[i].clone());
                }
            }
        }

        // Step 4: Add recent messages
        for i in recent_start_idx..self.messages.len() {
            pruned_messages.push(self.messages[i].clone());
        }

        // Update messages and record prune info
        self.messages = pruned_messages;

        let tokens_after = self.token_count();
        let messages_after = self.messages.len();

        self.last_prune_info = Some(PruneInfo {
            messages_before,
            messages_after,
            tokens_before,
            tokens_after,
        });

        // Log pruning event
        println!("[PRUNE] Conversation history pruned:");
        println!("  Messages: {} → {}", messages_before, messages_after);
        println!("  Tokens: {} → {} (limit: {})",
                 tokens_before, tokens_after, max_tokens);
        println!("  Removed: {} messages, {} tokens",
                 messages_before - messages_after,
                 tokens_before - tokens_after);
    }

    pub fn add_user_message(&mut self, message: String) {
        self.messages.push(("user".to_string(), message));

        // Proactively prune if needed
        if self.needs_pruning() {
            self.prune_to_limit();
        }
    }

    pub fn add_assistant_message(&mut self, message: String) {
        self.messages.push(("assistant".to_string(), message));

        // Proactively prune if needed
        if self.needs_pruning() {
            self.prune_to_limit();
        }
    }

    pub fn format_as_prompt(&self) -> String {
        if self.messages.is_empty() {
            return String::new();
        }

        let mut prompt = String::from("Previous conversation:\n\n");
        for (role, message) in &self.messages {
            prompt.push_str(&format!(
                "{}: {}\n\n",
                if role == "user" { "User" } else { "Assistant" },
                message
            ));
        }
        prompt.push_str("Current query:\n");
        prompt
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub fn clear(&mut self) {
        self.messages.clear();
        self.last_prune_info = None;
    }

    /// Get detailed history information for display
    pub fn get_info(&self) -> HistoryInfo {
        let total_tokens = self.token_count();
        let max_tokens = self.config.max_context_tokens;
        let usage_percent = if max_tokens > 0 {
            (total_tokens * 100) / max_tokens
        } else {
            0
        };

        HistoryInfo {
            message_count: self.messages.len(),
            token_count: total_tokens,
            max_tokens,
            usage_percent,
            needs_pruning: self.needs_pruning(),
            last_prune: self.last_prune_info.clone(),
        }
    }
}

#[derive(Debug)]
pub struct HistoryInfo {
    pub message_count: usize,
    pub token_count: usize,
    pub max_tokens: usize,
    pub usage_percent: usize,
    pub needs_pruning: bool,
    pub last_prune: Option<PruneInfo>,
}

// Example integration into shell commands
// Add this to your shell command handler in main.rs:

/*
EXAMPLE USAGE IN SHELL COMMANDS:

// In your command handler, replace the /history command with:

"/history" => {
    let info = conversation_history.get_info();

    println!("\n=== Conversation History ===");
    println!("Messages: {}", info.message_count);
    println!("Tokens: {} / {} ({}%)",
             info.token_count, info.max_tokens, info.usage_percent);

    if info.needs_pruning {
        println!("⚠️  WARNING: Approaching token limit! Will prune on next message.");
    }

    if let Some(ref prune) = info.last_prune {
        println!("\nLast Prune:");
        println!("  Messages: {} → {}", prune.messages_before, prune.messages_after);
        println!("  Tokens: {} → {}", prune.tokens_before, prune.tokens_after);
    }

    println!("\nMessages:");
    for (i, (role, msg)) in conversation_history.messages.iter().enumerate() {
        let tokens = ConversationHistory::estimate_tokens(msg);
        println!("  [{}] {} ({} tokens): {}",
                 i + 1,
                 if role == "user" { "User" } else { "Assistant" },
                 tokens,
                 if msg.len() > 60 {
                     format!("{}...", &msg[..60])
                 } else {
                     msg.clone()
                 });
    }
    println!("============================\n");
}

// Add a new /tokens command:

"/tokens" => {
    let info = conversation_history.get_info();
    println!("\n=== Token Usage ===");
    println!("Current: {} tokens", info.token_count);
    println!("Limit: {} tokens", info.max_tokens);
    println!("Usage: {}%", info.usage_percent);
    println!("Status: {}", if info.needs_pruning {
        "⚠️  WILL PRUNE"
    } else {
        "✓ OK"
    });
    println!("===================\n");
}

// Before calling build_llm_request(), add:

// Ensure we're within token limits before calling LLM
if conversation_history.needs_pruning() {
    println!("[INFO] Pruning conversation history before LLM call...");
    conversation_history.prune_to_limit();
}

*/

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_estimation() {
        // Test basic token estimation
        assert_eq!(ConversationHistory::estimate_tokens(""), 0);
        assert_eq!(ConversationHistory::estimate_tokens("test"), 1);
        assert_eq!(ConversationHistory::estimate_tokens("hello world"), 3);

        // ~4 chars per token
        let long_text = "a".repeat(400);
        assert_eq!(ConversationHistory::estimate_tokens(&long_text), 100);
    }

    #[test]
    fn test_conversation_token_count() {
        let mut history = ConversationHistory::new();
        assert_eq!(history.token_count(), 0);

        history.add_user_message("Hello".to_string());
        assert!(history.token_count() > 0);

        history.add_assistant_message("Hi there!".to_string());
        assert!(history.token_count() > 5);
    }

    #[test]
    fn test_pruning_trigger() {
        let config = ConversationConfig {
            max_context_tokens: 100,
            min_recent_pairs: 2,
        };
        let mut history = ConversationHistory::with_config(config);

        // Add messages until we exceed limit
        for i in 0..20 {
            history.add_user_message(format!("User message {}", i));
            history.add_assistant_message(format!("Assistant response {}", i));
        }

        // Should have pruned
        assert!(history.token_count() <= 100);
        assert!(history.last_prune_info.is_some());
    }

    #[test]
    fn test_preserve_recent_messages() {
        let config = ConversationConfig {
            max_context_tokens: 200,
            min_recent_pairs: 3,
        };
        let mut history = ConversationHistory::with_config(config);

        // Add many messages
        for i in 0..15 {
            history.add_user_message(format!("Message {}", i));
            history.add_assistant_message(format!("Response {}", i));
        }

        let msg_count = history.len();

        // Should keep at least min_recent_pairs * 2 messages
        assert!(msg_count >= config.min_recent_pairs * 2);

        // Last messages should be the most recent ones
        let last_user_msg = &history.messages[history.messages.len() - 2].1;
        assert!(last_user_msg.contains("Message 14"));
    }
}


// ============================================================================
// Lightweight Logging Utilities
// ============================================================================

fn timestamp() -> String {
    use chrono::Local;
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn log_info(msg: &str) {
    println!("[{}][INFO]  {}", timestamp(), msg);
}

fn log_warn(msg: &str) {
    println!("[{}][WARN]  {}", timestamp(), msg);
}

fn log_error(msg: &str) {
    println!("[{}][ERROR] {}", timestamp(), msg);
}

fn log_debug(msg: &str) {
    println!("[{}][DEBUG] {}", timestamp(), msg);
}

// ============================================================================
// Core -> Shell Output Handler
// ----------------------------------------------------------------------------
// Used for non-routing messages (memory responses, logs, errors).
// RouteResult with skills is handled inline in main so we can execute skills.
// ============================================================================

fn handle_core_message(msg: CoreToShellMessage) {
    match msg {
        CoreToShellMessage::RouteResult {
            request_id,
            conversation_id,
            decision,
            ..
        } => {
            println!();
            println!("=== Route Result ===");
            println!("request_id:      {}", request_id);
            println!("conversation_id: {}", conversation_id);

            match decision {
                RouteDecision::SkillCall(skill) => {
                    println!("decision:        SkillCall");
                    println!("  skill_id:      {}", skill.skill_id);
                    println!("  args:          {}", skill.args);
                }
                RouteDecision::InferenceCall(inf) => {
                    println!("decision:        InferenceCall");
                    println!("  mode:          {:?}", inf.mode);
                    println!("  prompt:        {}", inf.prompt);
                }
                RouteDecision::Unclear {
                    reason,
                    suggested_followup,
                } => {
                    println!("decision:        Unclear");
                    println!("  reason:        {}", reason);
                    if let Some(fu) = suggested_followup {
                        println!("  suggestion:    {}", fu);
                    }
                }
            }

            println!("====================");
            println!();
        }

        CoreToShellMessage::MemoryResponse {
            request_id,
            conversation_id,
            value,
            events_json,
            ..
        } => {
            println!();
            println!("=== Memory Response ===");
            println!("request_id:      {}", request_id);
            println!("conversation_id: {}", conversation_id);
            println!("value:           {:?}", value);
            println!("events_json:     {:?}", events_json);
            println!("=======================");
            println!();
        }

        CoreToShellMessage::LogEvent { level, message, .. } => {
            println!();
            println!("=== Log Event from Core ===");
            println!("level:    {:?}", level);
            println!("message:  {}", message);
            println!("===========================");
            println!();
        }

        CoreToShellMessage::Error {
            message,
            request_id,
            conversation_id,
            ..
        } => {
            println!();
            println!("=== Core Error ===");
            println!("message:         {}", message);
            println!("request_id:      {:?}", request_id);
            println!("conversation_id: {:?}", conversation_id);
            println!("==================");
            println!();
        }

        other => {
            log_debug(&format!("Unhandled CoreToShellMessage: {:?}", other));
        }
    }
}

// ============================================================================
// Voice Path Output Handler
// ============================================================================

fn handle_voice_route_decision(decision: RouteDecision) {
    println!();
    println!("=== Voice Route Result ===");

    match decision {
        RouteDecision::SkillCall(skill) => {
            println!("decision:        SkillCall");
            println!("  skill_id:      {}", skill.skill_id);
            println!("  args:          {}", skill.args);
        }
        RouteDecision::InferenceCall(inf) => {
            println!("decision:        InferenceCall");
            println!("  mode:          {:?}", inf.mode);
            println!("  prompt:        {}", inf.prompt);
        }
        RouteDecision::Unclear {
            reason,
            suggested_followup,
        } => {
            println!("decision:        Unclear");
            println!("  reason:        {}", reason);
            if let Some(fu) = suggested_followup {
                println!("  suggestion:    {}", fu);
            }
        }
    }

    println!("==========================");
    println!();
}

// ============================================================================
// LLM Request Helpers
// ----------------------------------------------------------------------------
// build_llm_request: construct the LlmRequest object from routing metadata
//                    and conversation history.
// preview_llm_request: pretty-print the request for debugging.
// ============================================================================

fn build_llm_request(
    request_id: &str,
    conversation_id: &str,
    prompt: &str,
    history: &ConversationHistory,
) -> LlmRequest {
    // Format the full prompt with conversation history
    let full_prompt = if history.len() > 0 {
        format!("{}{}", history.format_as_prompt(), prompt)
    } else {
        prompt.to_string()
    };

    LlmRequest {
        request_id: request_id.to_string(),
        conversation_id: conversation_id.to_string(),
        model: None,
        prompt: full_prompt,
        max_tokens: None,
        temperature: None,
        top_p: None,
        stop_sequences: Vec::new(),
        stream: false,
    }
}

fn preview_llm_request(req: &LlmRequest) {
    println!("--- LLM Request Preview ---");
    println!("{:#?}", req);
    println!("---------------------------");
}

// ============================================================================
// TTS Helper Function
// ============================================================================

/// Speak text using TTS if speech_text is present and TTS is initialized.
fn speak_if_present<T: TtsBackend>(tts: &T, speech_text: &Option<String>) {
    if let Some(text) = speech_text {
        if tts.is_initialized() {
            match tts.speak(text) {
                Ok(()) => { /* TTS completed successfully */ }
                Err(e) => log_error(&format!("TTS failed: {}", e)),
            }
        }
    }
}

// ============================================================================
// Shell Entrypoint
// ============================================================================

fn main() {
    log_info("TalkOS Shell starting...");
    log_info("Conversation memory enabled - LLM will remember context within this session");

    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");

    // ------------------------------------------------------------------------
    // Conversation History Initialization
    // ------------------------------------------------------------------------
    let mut conversation_history = ConversationHistory::new();
    log_info("Conversation history initialized");

    // ------------------------------------------------------------------------
    // Register ALL built-in skills (MUST match Core IDs exactly)
    // ------------------------------------------------------------------------
    let mut skills = SkillRegistry::new();

    skills.register("echo", Arc::new(EchoSkill));
    skills.register("open_app", Arc::new(OpenAppSkill));
    skills.register("sys_info", Arc::new(SysInfoSkill));

    skills.register("system_time", Arc::new(SystemTimeSkill));
    skills.register("list_dir", Arc::new(ListDirSkill));
    skills.register("calc", Arc::new(CalcSkill));
    skills.register(
        "memory_dump",
        Arc::new(MemoryDumpSkill {
            memory: memory.clone(),
        }),
    );
    skills.register("weather", Arc::new(WeatherSkill));

    skills.register("uuid", Arc::new(UuidSkill));
    skills.register("help", Arc::new(HelpSkill));

    let skills = Arc::new(skills);

    // ------------------------------------------------------------------------
    // Routers
    // ------------------------------------------------------------------------
    let router = Arc::new(InferenceRouter::new(memory.clone(), Arc::clone(&skills)));

   // ------------------------------------------------------------------------
    // Voice Configuration & TTS Backend
    // ------------------------------------------------------------------------
    log_info("Loading voice/TTS configuration...");

    let voice_config = talkos_core::config::VoiceConfig::from_env();
    voice_config.print_summary();

    // Validate config and show warnings
    let config_warnings = voice_config.validate();
    for warning in &config_warnings {
        log_warn(warning);
    }

    // Initialize Local TTS Backend (Piper - always available)
    log_info("Initializing local TTS backend (Piper)...");
    let piper_exe = r"E:\TalkOSrepo\talkos\models\piper\piper.exe";
    let piper_model = r"E:\TalkOSrepo\talkos\models\piper\en_US-lessac-low.onnx";
    let piper_backend = Arc::new(talkos_core::core::tts::PiperTtsBackend::new(
        piper_exe,
        piper_model,
    )) as Arc<dyn talkos_core::core::tts::TtsBackend>;

    // Initialize Cloud TTS Backend (OpenAI - conditional)
    let cloud_backend: Option<Arc<dyn talkos_core::core::tts::TtsBackend>> =
        if let Some(api_key) = &voice_config.openai_api_key {
            if !voice_config.privacy_never_send_to_cloud {
                log_info("Initializing cloud TTS backend (OpenAI)...");
                Some(Arc::new(talkos_core::core::tts::OpenAiTtsBackend::new(
                    api_key.clone(),
                    voice_config.openai_model.clone(),
                    voice_config.openai_voice.clone(),
                    voice_config.openai_speed,
                )))
            } else {
                log_info("Cloud TTS disabled (privacy setting)");
                None
            }
        } else {
            if voice_config.should_use_cloud() {
                log_warn("Cloud TTS requested but OPENAI_API_KEY not set");
            }
            None
        };

    // Create VoiceRouter (smart backend selector)
    log_info("Creating voice router...");
    let tts = Arc::new(talkos_core::core::tts::VoiceRouter::new(
        voice_config,
        piper_backend,
        cloud_backend,
    ));

    // Initialize the router (initializes both backends)
    match tts.initialize() {
        Ok(()) => log_info("Voice router initialized successfully"),
        Err(e) => {
            log_error(&format!("Voice router initialization failed: {}", e));
            log_warn("TTS may not function correctly");
        }
    }

    // ------------------------------------------------------------------------
    // Voice Pipeline
    // ------------------------------------------------------------------------
    // Initialize real audio backend (Blue Snowball: 48kHz stereo)
let audio_config = CpalConfig {
    sample_rate: 48000,
    channels: 2,
    frame_size: 1440,
};
let audio_backend = CpalAudioBackend::new(audio_config)
    .expect("Failed to initialize microphone");

// Initialize Whisper STT backend
let whisper_backend = WhisperSTTBackend::with_defaults();
whisper_backend.initialize()
    .expect("Failed to initialize Whisper (check whisper-models/ggml-base.en.bin)");

let speech_pipeline = SpeechPipeline::new(
    audio_backend,
    whisper_backend,
);

    // ------------------------------------------------------------------------
    // LLM Client (Ollama-backed)
    // ------------------------------------------------------------------------
    let llm_client = Arc::new(OllamaClient::new("mistral"));
    log_info("Initialized Ollama LLM client with model 'mistral'.");

    // ------------------------------------------------------------------------
    // IPC Bus
    // ------------------------------------------------------------------------
    let mut bus = IpcBus::new();

    let mut request_counter: u64 = 1;
    let conversation_id = "conv-shell-1".to_string();

    log_info("Interactive shell ready. Try:");
    log_info("  /skill list");
    log_info("  /skill echo hello world");
    log_info("  /voice on");
    log_info("  /history - show conversation history");
    log_info("  /clear - clear conversation history");

    // ------------------------------------------------------------------------
    // REPL
    // ------------------------------------------------------------------------
    loop {
        print!("talkos> ");
        io::stdout().flush().expect("stdout flush failed");

        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            log_error("Failed to read stdin.");
            continue;
        }

        let trimmed = input.trim();

        if trimmed.is_empty() {
            continue;
        }

        if trimmed.eq_ignore_ascii_case("exit") || trimmed.eq_ignore_ascii_case("quit") {
            log_info("Exiting TalkOS Shell.");
            break;
        }

        // ====================================================================
        // Shell Commands
        // ====================================================================
        if trimmed.starts_with('/') {
            let cmd = trimmed.to_lowercase();

            // ----------------------------------------------------------------
            // Conversation History Commands
            // ----------------------------------------------------------------
            if cmd == "/history" {
    let info = conversation_history.get_info();

    println!();
    println!("=== Conversation History ===");
    println!("Messages: {}", info.message_count);
    println!("Tokens: {} / {} ({}% used)",
             info.token_count, info.max_tokens, info.usage_percent);

    if info.needs_pruning {
        println!("⚠️  WARNING: Approaching token limit! Will prune on next message.");
    }

    if let Some(ref prune) = info.last_prune {
        println!();
        println!("Last Prune:");
        println!("  Messages: {} → {}", prune.messages_before, prune.messages_after);
        println!("  Tokens: {} → {}", prune.tokens_before, prune.tokens_after);
    }

    if info.message_count > 0 {
        println!();
        println!("Messages:");
        for (i, (role, msg)) in conversation_history.messages.iter().enumerate() {
            let tokens = ConversationHistory::estimate_tokens(msg);
            println!("  [{}] {} ({} tokens): {}",
                     i + 1,
                     if role == "user" { "User" } else { "Assistant" },
                     tokens,
                     if msg.len() > 60 {
                         format!("{}...", &msg[..60])
                     } else {
                         msg.clone()
                     });
                }
            } else {
                println!("(empty)");
            }
            println!("============================");
            println!();
            continue;
        }

            if cmd == "/clear" {
                conversation_history.clear();
                log_info("Conversation history cleared");
                println!();
                continue;
            }
            if cmd == "/tokens" {
    let info = conversation_history.get_info();
    println!();
    println!("=== Token Usage ===");
    println!("Current: {} tokens", info.token_count);
    println!("Limit: {} tokens", info.max_tokens);
    println!("Usage: {}%", info.usage_percent);
    println!("Status: {}", if info.needs_pruning {
        "⚠️  WILL PRUNE"
    } else {
        "✓ OK"
    });

    // Visual progress bar
    let bar_width = 40;
    let filled = (info.usage_percent * bar_width) / 100;
    let empty = bar_width.saturating_sub(filled);
    println!("Progress: [{}{}]",
             "█".repeat(filled),
             "░".repeat(empty));
    println!("===================");
    println!();
    continue;
}

            // ----------------------------------------------------------------
            // Skill Commands
            // ----------------------------------------------------------------
            if trimmed == "/skill list" {
                println!();
                println!("=== Registered Skills ===");
                for id in skills.list_all() {
                    println!("{}", id);
                }
                println!("=========================");
                println!();
                continue;
            }

            if trimmed.starts_with("/skill ") {
                let rest = trimmed.trim_start_matches("/skill").trim();

                if rest.is_empty() {
                    log_warn("Usage: /skill <skill_id> [args]");
                    continue;
                }

                let mut parts = rest.splitn(2, ' ');
                let skill_id = parts.next().unwrap().to_string();
                let arg_text = parts.next().unwrap_or("").to_string();

                let args = serde_json::json!({ "raw": arg_text });

                let result = router.execute_skill(&skill_id, args);

                println!();
                println!("=== Skill Execution ===");
                println!("skill_id:      {}", skill_id);
                println!("success:       {}", result.success);
                println!("message:       {}", result.message);
                println!("data:          {}", result.data);
                if let Some(speech) = &result.speech_text {
                println!("speech_text:   {}", speech);
                }
                println!("=======================");
                println!();
                // TTS: Speak the result if available
                speak_if_present(&*tts, &result.speech_text);
                continue;
            }

            // ----------------------------------------------------------------
            // Voice Commands
            // ----------------------------------------------------------------
            match cmd.as_str() {
                "/voice on" => {
    if speech_pipeline.is_running() {
        log_warn("Voice pipeline already running.");
    } else {
        log_info("Starting voice pipeline...");
        log_info("Speak your command, then say 'voice off' to execute and stop.");
        let router_clone = Arc::clone(&router);
        let llm_client_clone = Arc::clone(&llm_client);
        let tts_clone = Arc::clone(&tts);
        let voice_history = Arc::new(Mutex::new(ConversationHistory::new())); // Use Arc<Mutex> for thread safety

        match speech_pipeline.start(move |transcribed_text| {
            println!("\n[VOICE] Transcribed: {}", transcribed_text);

            // Check for trigger phrase "voice off"
            let text_lower = transcribed_text.to_lowercase();
            if text_lower.contains("voice off") {
                let command_text = text_lower
                    .replace("voice off", "")
                    .trim()
                    .to_string();

                if !command_text.is_empty() {
                    println!("[VOICE] Executing command: {}", command_text);
                    voice_history.lock().unwrap().add_user_message(command_text.clone());
                    let decision = router_clone.route_text(&command_text);

                    match decision {
                        RouteDecision::SkillCall(skill) => {
                            let result = router_clone.execute_skill(&skill.skill_id, skill.args);
                            println!("[VOICE] Skill: {} -> {}", skill.skill_id, result.message);
                            println!("[VOICE] Result: {}\n", result.data);

                            // Add to voice history
                            if let Some(speech) = &result.speech_text {
                                voice_history.lock().unwrap().add_assistant_message(speech.clone());
                            }

                            // TTS: Speak the result in voice mode
                            speak_if_present(&*tts_clone, &result.speech_text);
                        }
                        RouteDecision::InferenceCall(inf) => {
                            println!("[VOICE] Calling LLM with conversation context...");
                            // Lock, read history, then release lock before calling LLM
                            let history_snapshot = voice_history.lock().unwrap().clone();
                            let request = build_llm_request("voice-req", "voice-conv", &inf.prompt, &history_snapshot);
                            match llm_client_clone.generate(request) {
                                Ok(response) => {
                                    println!("[VOICE] LLM Response: {}\n", response.text);

                                    // Add to voice history
                                    voice_history.lock().unwrap().add_assistant_message(response.text.clone());

                                    // TTS: Speak LLM response in voice mode
                                    if tts_clone.is_initialized() {
                                        match tts_clone.speak(&response.text) {
                                            Ok(()) => { /* TTS completed */ }
                                            Err(e) => eprintln!("TTS error: {}", e),
                                        }
                                    }
                                }
                                Err(e) => {
                                    println!("[VOICE] LLM Error: {:?}\n", e);
                                }
                            }
                        }
                        RouteDecision::Unclear { reason, .. } => {
                            println!("[VOICE] Unclear: {}\n", reason);
                        }
                    }
                }

                println!("[VOICE] Stopping pipeline...\n");
                return false; // STOP listening
            } else {
                println!("[VOICE] Waiting for 'voice off'...\n");
                return true; // KEEP listening
            }
        }) {
            Ok(()) => log_info("Voice pipeline started and completed."),
            Err(e) => log_error(&format!("Voice start error: {:?}", e)),
        }
    }
}
                "/voice off" => {
                    if !speech_pipeline.is_running() {
                        log_warn("Voice pipeline not running.");
                    } else {
                        log_info("Stopping voice pipeline...");
                        match speech_pipeline.stop() {
                            Ok(()) => log_info("Voice pipeline stopped."),
                            Err(e) => log_error(&format!("Voice stop error: {:?}", e)),
                        }
                    }
                }
                "/voice status" => {
                    if speech_pipeline.is_running() {
                        log_info("Voice pipeline status: RUNNING");
                    } else {
                        log_info("Voice pipeline status: STOPPED");
                    }
                }
                _ => log_warn("Unknown command. Try '/skill list', '/voice on', '/history', '/tokens', or '/clear'."),
            }

            continue;
        }

        // ====================================================================
        // Normal user text -> Core routing
        // ====================================================================
        let request_id = format!("req-{}", request_counter);
        request_counter += 1;

        log_debug(&format!(
            "Preparing user text '{}' (request_id={})",
            trimmed, request_id
        ));

        // Add user message to conversation history
        conversation_history.add_user_message(trimmed.to_string());

        let msg = ShellToCoreMessage::UserText {
            request_id: request_id.clone(),
            conversation_id: conversation_id.clone(),
            text: trimmed.to_string(),
            meta: Some(IpcMeta {
                timestamp_utc: None,
                source: Some("shell".into()),
                input_mode: Some("text".into()),
                device: None,
                locale: None,
            }),
            extra: serde_json::json!({
                "build": "dev",
                "ui_surface": "shell-cli",
            }),
        };

        let wrapped = IpcMessage::ShellToCore(msg);

        log_info("Sending message to Core...");
        log_debug(&format!("Shell -> Core: {:?}", wrapped));

        let response = bus.process_ipc_message(wrapped, &router);

        log_info("Received Core -> Shell response.");

        match response {
            IpcMessage::CoreToShell(CoreToShellMessage::RouteResult {
                request_id,
                conversation_id,
                decision,
                meta: _meta,
            }) => {
                // First, show the routing decision (same style as handle_core_message)
                println!();
                println!("=== Route Result ===");
                println!("request_id:      {}", request_id);
                println!("conversation_id: {}", conversation_id);

                match &decision {
                    RouteDecision::SkillCall(skill) => {
                        println!("decision:        SkillCall");
                        println!("  skill_id:      {}", skill.skill_id);
                        println!("  args:          {}", skill.args);
                    }
                    RouteDecision::InferenceCall(inf) => {
    println!("decision:        InferenceCall");
    println!("  mode:          {:?}", inf.mode);
    println!("  prompt:        {}", inf.prompt);

    // *** NEW: Ensure we're within token limits before LLM call ***
    if conversation_history.needs_pruning() {
        println!("[INFO] Pruning conversation history before LLM call...");
        conversation_history.prune_to_limit();
    }

    // Build the LlmRequest WITH CONVERSATION HISTORY, preview it, then call Ollama.
    let llm_request =
        build_llm_request(&request_id, &conversation_id, &inf.prompt, &conversation_history);
                        preview_llm_request(&llm_request);

                        log_info("Calling Ollama LLM via talkos-llm-ollama (with conversation context)...");

                        match llm_client.generate(llm_request) {
                            Ok(llm_response) => {
                                println!("--- LLM Response (Ollama) ---");
                                println!("model_used:      {}", llm_response.model_used);
                                println!("text:            {}", llm_response.text);
                                if let Some(d) = llm_response.total_duration_ms {
                                    println!("total_duration:  {} ms", d);
                                }
                                if let Some(d) = llm_response.load_duration_ms {
                                    println!("load_duration:   {} ms", d);
                                }
                                if let Some(d) = llm_response.eval_duration_ms {
                                    println!("eval_duration:   {} ms", d);
                                }
                                if let Some(count) = llm_response.eval_count {
                                    println!("eval_count:      {}", count);
                                }
                                println!("-----------------------------");
                                println!();

                                // Add assistant response to conversation history
                                conversation_history.add_assistant_message(llm_response.text.clone());

                                // TTS: Speak LLM response
                                if tts.is_initialized() {
                                    match tts.speak(&llm_response.text) {
                                        Ok(()) => { /* TTS completed */ }
                                        Err(e) => log_error(&format!("TTS failed: {}", e)),
                                    }
                                }
                            }
                            Err(err) => {
                                println!("--- LLM Error (Ollama) ---");
                                println!("error:           {:?}", err);
                                println!("--------------------------");
                                println!();
                            }
                        }
                    }
                    RouteDecision::Unclear {
                        reason,
                        suggested_followup,
                    } => {
                        println!("decision:        Unclear");
                        println!("  reason:        {}", reason);
                        if let Some(fu) = suggested_followup {
                            println!("  suggestion:    {}", fu);
                        }
                    }
                }

                println!("====================");
                println!();

// ============================================================================
// Skill Execution with LLM Fallback Logic
// ============================================================================


if let RouteDecision::SkillCall(skill) = decision {
    log_info(&format!("Executing routed skill '{}'...", skill.skill_id));

    let result = router.execute_skill(&skill.skill_id, skill.args.clone());

    println!("=== Skill Execution (routed) ===");
    println!("skill_id:      {}", skill.skill_id);
    println!("success:       {}", result.success);
    println!("message:       {}", result.message);
    println!("data:          {}", result.data);
    if let Some(speech) = &result.speech_text {
    println!("speech_text:   {}", speech);
    }
    println!("================================");
    println!();

    // Add skill result to conversation history if successful
    if result.success {
        if let Some(speech) = &result.speech_text {
            conversation_history.add_assistant_message(speech.clone());
        } else {
            conversation_history.add_assistant_message(result.message.clone());
        }
    }

    // TTS: Speak the result if available
    speak_if_present(&*tts, &result.speech_text);

    // ========================================================================
    // LLM Fallback Logic
    // ========================================================================
    // If the skill failed to execute successfully, fall back to LLM.
    // This handles cases where the router was confident it should be a skill
    // (e.g., "what's the square root of 2 plus 2" looks like math)
    // but the skill couldn't actually parse or handle it.
    //
    // The LLM gets the ORIGINAL user text WITH CONVERSATION HISTORY.
    // ========================================================================
    if !result.success {
        log_warn(&format!(
    "Skill '{}' failed to execute. Attempting LLM fallback...",
    skill.skill_id
));

//Ensure we're within token limits before fallback LLM call
if conversation_history.needs_pruning() {
    println!("[INFO] Pruning conversation history before fallback LLM call...");
    conversation_history.prune_to_limit();
}

        // Build LLM request with the original user input and conversation history
        // Note: `trimmed` is the original user text from earlier in the loop
        let llm_request = build_llm_request(&request_id, &conversation_id, trimmed, &conversation_history);

        preview_llm_request(&llm_request);

        log_info("Calling Ollama LLM for fallback resolution (with conversation context)...");

        match llm_client.generate(llm_request) {
            Ok(llm_response) => {
                println!("--- LLM Fallback Response ---");
                println!("model_used:      {}", llm_response.model_used);
                println!("text:            {}", llm_response.text);
                if let Some(d) = llm_response.total_duration_ms {
                    println!("total_duration:  {} ms", d);
                }
                println!("-----------------------------");
                println!();

                // Add assistant response to conversation history
                conversation_history.add_assistant_message(llm_response.text.clone());

                 // TTS: Speak LLM fallback response
                if tts.is_initialized() {
                    match tts.speak(&llm_response.text) {
                        Ok(()) => { /* TTS completed */ }
                        Err(e) => log_error(&format!("TTS failed: {}", e)),
                    }
                }
                log_info("LLM fallback succeeded.");
            }
            Err(err) => {
                println!("--- LLM Fallback Failed ---");
                println!("error:           {:?}", err);
                println!("---------------------------");
                println!();
                log_error("Both skill execution and LLM fallback failed.");
            }
        }
    }
}
    }
            IpcMessage::CoreToShell(core_msg) => {
                // Fallback for memory responses, log events, errors, etc.
                handle_core_message(core_msg);
            }

            other => log_error(&format!("Unexpected IPC direction: {:?}", other)),
        }
    }

    log_info("TalkOS Shell shut down cleanly.");
}

// END OF FILE
