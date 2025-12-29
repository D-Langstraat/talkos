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
//   - CONVERSATION PERSISTENCE (sessions survive restarts)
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
// CONVERSATION PERSISTENCE (NEW)
// -------------------------------
// Conversations are now stored in SQLite and automatically loaded on startup.
// - On startup: loads active conversation from database
// - Every turn: saves user and assistant messages to database
// - /new: archives current conversation and starts fresh
// - /conversations: lists all conversations
// - /delete <id>: deletes a conversation
//
// This keeps the LLM wiring explicit and localized to the shell binary.
// ============================================================================

use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::env;
use chrono::Utc; // For timestamps in summarization


use talkos_core::core::ai_router::{LlmClient, LlmRequest};
use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::speech_pipeline::SpeechPipeline;
use talkos_core::core::stt::{WhisperSTTBackend, SpeechToTextBackend};
use talkos_core::core::tts::{TtsBackend, PiperTtsBackend, OpenAiTtsBackend, VoiceRouter};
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

use talkos_core::core::characters::{CharacterRegistry, CharacterSettings};
use talkos_core::core::prompt_builder::PromptBuilder;

/// A single message in conversation history
///
/// Replaces the previous (String, String) tuple format with a struct that
/// can track whether a message is original or a summary, and at what tier.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Role: "user" or "assistant"
    pub role: String,

    /// Message content
    pub content: String,

    /// Summary tier level:
    /// - 0: Original message (not a summary)
    /// - 1: First-tier summary (summarizes original messages)
    /// - 2: Second-tier summary (summarizes tier-1 summaries + messages)
    /// - 3: Third-tier summary (summarizes tier-2 summaries + messages)
    /// - etc.
    pub summary_tier: u8,
}

impl Message {
    /// Create a new original (non-summary) message
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            summary_tier: 0,
        }
    }

    /// Create a new summary message at specified tier
    pub fn new_summary(role: impl Into<String>, content: impl Into<String>, tier: u8) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
            summary_tier: tier,
        }
    }

    /// Check if this message is a summary (any tier > 0)
    pub fn is_summary(&self) -> bool {
        self.summary_tier > 0
    }

    /// Check if this is an original message
    pub fn is_original(&self) -> bool {
        self.summary_tier == 0
    }

    /// Get a display badge for this message tier
    pub fn tier_badge(&self) -> &'static str {
        match self.summary_tier {
            0 => "",        // No badge for original messages
            1 => "📝",      // Single summary
            2 => "📚",      // Super-summary
            3 => "🏛️",      // Meta-summary
            _ => "⚠️",      // Unexpected tier
        }
    }
}

/// Configuration for conversation history token limits
#[derive(Debug, Clone)]
pub struct ConversationConfig {
    /// Maximum tokens to keep in conversation history
    pub max_context_tokens: usize,
    /// Number of recent message pairs to always preserve
    pub min_recent_pairs: usize,
    /// Maximum summary tier depth (1-5, default: 3)
    pub max_summary_tier: u8,
}

impl Default for ConversationConfig {
    fn default() -> Self {
        Self {
            max_context_tokens: Self::get_max_tokens_from_env(),
            min_recent_pairs: 3, // Keep at least last 3 exchanges
            max_summary_tier: Self::get_max_tier_from_env(),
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

    fn get_max_tier_from_env() -> u8 {
        env::var("TALKOS_MAX_SUMMARY_TIER")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(3)
            .clamp(1, 5)  // Enforce reasonable limits
    }
}

/// Conversation history with multi-tier token management
#[derive(Clone)]
pub struct ConversationHistory {
    messages: Vec<Message>,  // Changed from Vec<(String, String)>
    config: ConversationConfig,
    last_prune_info: Option<PruneInfo>,
}

#[derive(Debug, Clone)]
pub struct PruneInfo {
    messages_before: usize,
    messages_after: usize,
    tokens_before: usize,
    tokens_after: usize,
    tier_created: Option<u8>,  // NEW: Track which tier was created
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
            .map(|msg| {
                let role_tokens = Self::estimate_tokens(&msg.role);
                let content_tokens = Self::estimate_tokens(&msg.content);
                role_tokens + content_tokens + 4
            })
            .sum()
    }

    /// Get token count for a specific message pair (user + assistant)
    fn pair_token_count(&self, user_idx: usize) -> usize {
        if user_idx >= self.messages.len() {
            return 0;
        }

        let mut count = 0;
        let msg = &self.messages[user_idx];
        count += Self::estimate_tokens(&msg.role) + Self::estimate_tokens(&msg.content) + 4;

        if user_idx + 1 < self.messages.len() {
            let msg = &self.messages[user_idx + 1];
            count += Self::estimate_tokens(&msg.role) + Self::estimate_tokens(&msg.content) + 4;
        }

        count
    }

    /// Check if history needs pruning
    pub fn needs_pruning(&self) -> bool {
        self.token_count() > self.config.max_context_tokens
    }

    /// Create a summary at specified tier
    ///
    /// This method is tier-aware and adjusts the prompt based on whether
    /// it's summarizing original messages or existing summaries.
    fn summarize_messages_multi_tier(
        &self,
        start_idx: usize,
        end_idx: usize,
        llm_client: &dyn LlmClient,
        tier: u8,
    ) -> Result<String, Box<dyn std::error::Error>> {
        if start_idx >= end_idx || end_idx > self.messages.len() {
            return Err("Invalid message range for summarization".into());
        }

        let messages_to_summarize = &self.messages[start_idx..end_idx];
        if messages_to_summarize.is_empty() {
            return Err("No messages to summarize".into());
        }

        // Analyze what we're summarizing
        let summary_count = messages_to_summarize.iter().filter(|m| m.is_summary()).count();
        let original_count = messages_to_summarize.len() - summary_count;
        let max_tier = messages_to_summarize.iter().map(|m| m.summary_tier).max().unwrap_or(0);

        // Format messages for LLM
        let mut formatted_messages = String::new();
        for msg in messages_to_summarize {
            let prefix = if msg.is_summary() {
                format!("[Previously Summarized - Tier {}]", msg.summary_tier)
            } else {
                if msg.role == "user" { "User".to_string() } else { "Assistant".to_string() }
            };
            formatted_messages.push_str(&format!("{}: {}\n\n", prefix, msg.content));
        }

        // Tier-aware prompt
        let prompt = if tier > 1 {
            // Higher-tier summary: more aggressive compression
            format!(
                "Create a BRIEF meta-summary of this conversation.\n\n\
                 Context: This includes {} previously summarized segments (up to tier {}) \
                 and {} original messages.\n\n\
                 Task: Condense ALL of this into 2-3 concise sentences that capture \
                 the essential context. Focus on key decisions, topics, and information \
                 that would be important to remember.\n\n\
                 Conversation:\n\n{}",
                summary_count,
                max_tier,
                original_count,
                formatted_messages
            )
        } else {
            // Tier-1 summary: standard compression
            format!(
                "Please provide a concise summary of the following conversation. \
                 Focus on key information, decisions, and context that would be \
                 important to remember. Keep the summary brief (2-4 sentences).\n\n\
                 Conversation to summarize:\n\n{}",
                formatted_messages
            )
        };

        // Token budget: decrease for higher tiers
        let max_tokens = match tier {
            1 => 200,
            2 => 150,
            _ => 120,
        };

        let request = LlmRequest {
            request_id: format!("summarize-tier{}-{}", tier, Utc::now().timestamp()),
            conversation_id: "summarization".to_string(),
            model: None,
            prompt,
            max_tokens: Some(max_tokens),
            temperature: Some(0.3),
            top_p: None,
            stop_sequences: Vec::new(),
            stream: false,
        };

        log_info(&format!("Generating tier-{} summary...", tier));
        let response = llm_client.generate(request)
            .map_err(|e| format!("LLM tier-{} summarization failed: {}", tier, e))?;

        log_info(&format!(
            "Tier-{} summary generated ({} tokens estimated)",
            tier,
            Self::estimate_tokens(&response.text)
        ));

        Ok(response.text)
    }

    /// Main pruning entry point with multi-tier support
    ///
    /// Strategy:
    /// 1. Determine if we're pruning any existing summaries
    /// 2. If yes → create higher-tier summary (multi-tier path)
    /// 3. If no → create tier-1 summary (single-tier path)
    /// 4. If no LLM → delete (fallback path)
    pub fn prune_to_limit_with_summary(
        &mut self,
        llm_client: Option<&dyn LlmClient>,
    ) {
        if !self.needs_pruning() {
            return;
        }

        let tokens_before = self.token_count();
        let messages_before = self.messages.len();
        let min_messages_to_keep = self.config.min_recent_pairs * 2;

        if self.messages.len() <= min_messages_to_keep {
            return;
        }

        let max_tokens = self.config.max_context_tokens;
        let mut pruned_messages = Vec::new();

        // Step 1: Analyze first message
        let first_msg_tokens = if !self.messages.is_empty() {
            let msg = &self.messages[0];
            Self::estimate_tokens(&msg.role) + Self::estimate_tokens(&msg.content) + 4
        } else {
            0
        };
        let keep_first = first_msg_tokens < max_tokens / 10;

        if keep_first && !self.messages.is_empty() {
            pruned_messages.push(self.messages[0].clone());
        }

        // Step 2: Calculate recent messages
        let recent_start_idx = self.messages.len().saturating_sub(min_messages_to_keep);
        let mut recent_tokens = 0;
        for i in recent_start_idx..self.messages.len() {
            let msg = &self.messages[i];
            recent_tokens += Self::estimate_tokens(&msg.role) + Self::estimate_tokens(&msg.content) + 4;
        }

        // Step 3: Handle middle messages
        let start_idx = if keep_first { 1 } else { 0 };
        let end_idx = recent_start_idx;

        if start_idx < end_idx {
            if let Some(llm) = llm_client {
                // Check if we're pruning any summaries (multi-tier trigger)
                let has_summaries = self.messages[start_idx..end_idx]
                    .iter()
                    .any(|m| m.is_summary());

                if has_summaries {
                    // MULTI-TIER PATH
                    self.create_multi_tier_summary(
                        &mut pruned_messages,
                        start_idx,
                        end_idx,
                        llm,
                        max_tokens,
                        if keep_first { first_msg_tokens } else { 0 },
                        recent_tokens,
                    );
                } else {
                    // SINGLE-TIER PATH
                    self.create_single_tier_summary(
                        &mut pruned_messages,
                        start_idx,
                        end_idx,
                        llm,
                        max_tokens,
                        if keep_first { first_msg_tokens } else { 0 },
                        recent_tokens,
                    );
                }
            } else {
                // NO LLM - Deletion fallback
                self.add_middle_messages_by_budget(
                    &mut pruned_messages,
                    start_idx,
                    end_idx,
                    max_tokens
                        .saturating_sub(if keep_first { first_msg_tokens } else { 0 })
                        .saturating_sub(recent_tokens),
                );
            }
        }

        // Step 4: Add recent messages
        for i in recent_start_idx..self.messages.len() {
            pruned_messages.push(self.messages[i].clone());
        }

        // Update and log
        self.messages = pruned_messages;
        let tokens_after = self.token_count();
        let messages_after = self.messages.len();

        let tier_created = self.messages.iter()
            .filter(|m| m.is_summary())
            .map(|m| m.summary_tier)
            .max();

        self.last_prune_info = Some(PruneInfo {
            messages_before,
            messages_after,
            tokens_before,
            tokens_after,
            tier_created,
        });

        let prune_type = if llm_client.is_some() {
            if let Some(tier) = tier_created {
                format!("SMART PRUNE (tier-{} summarization)", tier)
            } else {
                "SMART PRUNE (with summarization)".to_string()
            }
        } else {
            "PRUNE (deletion)".to_string()
        };

        println!("[{}] Conversation history pruned:", prune_type);
        println!("  Messages: {} → {}", messages_before, messages_after);
        println!("  Tokens: {} → {} (limit: {})", tokens_before, tokens_after, max_tokens);
        println!("  Removed: {} messages, {} tokens",
                 messages_before - messages_after,
                 tokens_before - tokens_after);
    }

    /// Create a single-tier (tier-1) summary
    fn create_single_tier_summary(
        &self,
        pruned_messages: &mut Vec<Message>,
        start_idx: usize,
        end_idx: usize,
        llm: &dyn LlmClient,
        max_tokens: usize,
        first_tokens: usize,
        recent_tokens: usize,
    ) {
        log_info(&format!("Summarizing {} middle messages to preserve context...", end_idx - start_idx));

        match self.summarize_messages_multi_tier(start_idx, end_idx, llm, 1) {
            Ok(summary_text) => {
                let summary_msg = Message::new_summary(
                    "assistant",
                    format!("[Summary: {}]", summary_text.trim()),
                    1
                );

                let summary_tokens = Self::estimate_tokens(&summary_msg.role)
                    + Self::estimate_tokens(&summary_msg.content) + 4;

                let total_kept = first_tokens + summary_tokens + recent_tokens;

                if total_kept <= max_tokens {
                    pruned_messages.push(summary_msg);
                    log_info(&format!(
                        "Tier-1 summary added ({} tokens), replaced {} messages",
                        summary_tokens,
                        end_idx - start_idx
                    ));
                } else {
                    log_warn("Summary too large for budget, falling back to deletion");
                    self.add_middle_messages_by_budget(
                        pruned_messages,
                        start_idx,
                        end_idx,
                        max_tokens.saturating_sub(first_tokens).saturating_sub(recent_tokens),
                    );
                }
            }
            Err(e) => {
                log_warn(&format!("Summarization failed: {}. Falling back to deletion.", e));
                self.add_middle_messages_by_budget(
                    pruned_messages,
                    start_idx,
                    end_idx,
                    max_tokens.saturating_sub(first_tokens).saturating_sub(recent_tokens),
                );
            }
        }
    }

    /// Create a multi-tier (tier 2+) summary
    fn create_multi_tier_summary(
        &self,
        pruned_messages: &mut Vec<Message>,
        start_idx: usize,
        end_idx: usize,
        llm: &dyn LlmClient,
        max_tokens: usize,
        first_tokens: usize,
        recent_tokens: usize,
    ) {
        // Find the highest tier in the range
        let max_tier = self.messages[start_idx..end_idx]
            .iter()
            .map(|m| m.summary_tier)
            .max()
            .unwrap_or(0);

        let new_tier = max_tier + 1;

        // Check tier limit
        if new_tier > self.config.max_summary_tier {
            log_warn(&format!(
                "Maximum summary tier reached ({}), falling back to deletion",
                self.config.max_summary_tier
            ));
            self.add_middle_messages_by_budget(
                pruned_messages,
                start_idx,
                end_idx,
                max_tokens.saturating_sub(first_tokens).saturating_sub(recent_tokens),
            );
            return;
        }

        log_info(&format!(
            "Creating tier-{} summary from {} messages (includes tier-{} summaries)...",
            new_tier,
            end_idx - start_idx,
            max_tier
        ));

        match self.summarize_messages_multi_tier(start_idx, end_idx, llm, new_tier) {
            Ok(summary_text) => {
                let summary_msg = Message::new_summary(
                    "assistant",
                    format!("[Tier-{} Summary: {}]", new_tier, summary_text.trim()),
                    new_tier
                );

                let summary_tokens = Self::estimate_tokens(&summary_msg.role)
                    + Self::estimate_tokens(&summary_msg.content) + 4;

                let total_kept = first_tokens + summary_tokens + recent_tokens;

                if total_kept <= max_tokens {
                    pruned_messages.push(summary_msg);
                    log_info(&format!(
                        "Tier-{} summary added ({} tokens), replaced {} messages",
                        new_tier,
                        summary_tokens,
                        end_idx - start_idx
                    ));
                } else {
                    log_warn("Multi-tier summary too large, falling back to deletion");
                    self.add_middle_messages_by_budget(
                        pruned_messages,
                        start_idx,
                        end_idx,
                        max_tokens.saturating_sub(first_tokens).saturating_sub(recent_tokens),
                    );
                }
            }
            Err(e) => {
                log_warn(&format!("Multi-tier summarization failed: {}. Falling back to deletion.", e));
                self.add_middle_messages_by_budget(
                    pruned_messages,
                    start_idx,
                    end_idx,
                    max_tokens.saturating_sub(first_tokens).saturating_sub(recent_tokens),
                );
            }
        }
    }

    /// Helper: Add middle messages that fit within remaining budget (deletion fallback)
    fn add_middle_messages_by_budget(
        &self,
        pruned_messages: &mut Vec<Message>,
        start_idx: usize,
        end_idx: usize,
        remaining_budget: usize,
    ) {
        if start_idx >= end_idx || remaining_budget == 0 {
            return;
        }

        let mut accumulated = 0;
        let mut messages_to_add = Vec::new();

        for i in (start_idx..end_idx).rev().step_by(2) {
            let pair_tokens = self.pair_token_count(i);

            if accumulated + pair_tokens <= remaining_budget {
                accumulated += pair_tokens;
                if i + 1 < end_idx {
                    messages_to_add.push(self.messages[i + 1].clone());
                }
                messages_to_add.push(self.messages[i].clone());
            } else {
                break;
            }
        }

        messages_to_add.reverse();
        pruned_messages.extend(messages_to_add);
    }

    /// Convenience method that uses old deletion-only behavior
    /// (for backward compatibility)
    pub fn prune_to_limit(&mut self) {
        self.prune_to_limit_with_summary(None);
    }

    pub fn add_user_message_with_llm(
        &mut self,
        message: String,
        llm_client: Option<&dyn LlmClient>,
    ) {
        self.messages.push(Message::new("user", message));

        if self.needs_pruning() {
            self.prune_to_limit_with_summary(llm_client);
        }
    }

    pub fn add_assistant_message_with_llm(
        &mut self,
        message: String,
        llm_client: Option<&dyn LlmClient>,
    ) {
        self.messages.push(Message::new("assistant", message));

        if self.needs_pruning() {
            self.prune_to_limit_with_summary(llm_client);
        }
    }

    pub fn add_user_message(&mut self, message: String) {
        self.messages.push(Message::new("user", message));

        if self.needs_pruning() {
            self.prune_to_limit();
        }
    }

    pub fn add_assistant_message(&mut self, message: String) {
        self.messages.push(Message::new("assistant", message));

        if self.needs_pruning() {
            self.prune_to_limit();
        }
    }

    pub fn format_as_prompt(&self) -> String {
        if self.messages.is_empty() {
            return String::new();
        }

        let mut prompt = String::from("Previous conversation:\n\n");
        for msg in &self.messages {
            prompt.push_str(&format!(
                "{}: {}\n\n",
                if msg.role == "user" { "User" } else { "Assistant" },
                msg.content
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

    // ========================================================================
    // DATABASE PERSISTENCE METHODS (NEW)
    // ========================================================================

    /// Load conversation from database
    pub fn load_from_db(
        memory: &MemoryCache,
        conversation_id: i64,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let messages_from_db = memory.load_conversation_messages(conversation_id)?;

        let mut history = ConversationHistory::new();

        for msg in messages_from_db {
            history.messages.push(Message::new(msg.role, msg.message));
        }

        println!("[INFO] Loaded {} messages from conversation #{}",
                 history.messages.len(), conversation_id);

        Ok(history)
    }

    /// Save a single message to database
    pub fn save_message_to_db(
        &self,
        memory: &MemoryCache,
        conversation_id: i64,
        role: &str,
        message: &str,
    ) -> Result<i64, Box<dyn std::error::Error>> {
        let token_count = Self::estimate_tokens(role) + Self::estimate_tokens(message) + 4;

        memory.add_conversation_message(
            conversation_id,
            role,
            message,
            token_count as usize,
        ).map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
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
            max_summary_tier: 3,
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
            max_summary_tier: 3,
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
        let last_user_msg = &history.messages[history.messages.len() - 2].content;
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
                RouteDecision::CanonResponse(canon) => {
                    println!("decision:        CanonResponse");
                    println!("  source:        {:?}", canon.source);
                    println!("  answer:        {}", canon.answer);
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
    character_registry: &CharacterRegistry,
    character_settings: &CharacterSettings,
) -> LlmRequest {
    // Get the active character
    let character = character_registry
        .get(&character_settings.active_character)
        .expect("Active character not found in registry");

    // Build the layered system prompt
    let prompt_builder = PromptBuilder::new(&*character, character_settings);
    let system_prompt = prompt_builder.build();

    // Format conversation history
    let history_prompt = if history.len() > 0 {
        history.format_as_prompt()
    } else {
        String::new()
    };

    // Assemble final prompt: system + history + current input
    let full_prompt = format!("{}\n\n{}{}", system_prompt, history_prompt, prompt);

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
    log_info("Conversation memory enabled - LLM will remember context across sessions");

    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");

    // ========================================================================
    // CONVERSATION PERSISTENCE: Load or Create Active Conversation
    // ========================================================================
    let mut conversation_id_db = match memory.get_or_create_active_conversation() {
        Ok(id) => {
            log_info(&format!("Using conversation #{}", id));
            id
        }
        Err(e) => {
            log_error(&format!("Failed to get active conversation: {}", e));
            log_error("Conversation persistence disabled for this session");
            0 // Fallback to non-persistent mode
        }
    };

    // Load existing conversation history from database
    let mut conversation_history = if conversation_id_db > 0 {
        match ConversationHistory::load_from_db(&memory, conversation_id_db) {
            Ok(history) => {
                if !history.is_empty() {
                    log_info(&format!("Restored previous conversation with {} messages", history.len()));
                }
                history
            }
            Err(e) => {
                log_warn(&format!("Could not load conversation history: {}. Starting fresh.", e));
                ConversationHistory::new()
            }
        }
    } else {
        ConversationHistory::new()
    };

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
    // Character System
    // ------------------------------------------------------------------------
    let character_registry = Arc::new(CharacterRegistry::new());

    // Load character settings from database
    let mut character_settings = match memory.load_character_settings() {
        Ok(settings) => {
            settings
        }
        Err(e) => {
            log_warn(&format!("Could not load character settings: {}. Using defaults.", e));
            CharacterSettings::default()
        }
    };

    // Get character name from registry to show friendly messages
    let character_name = character_registry
        .get(&character_settings.active_character)
        .map(|c| c.name().to_string())
        .unwrap_or_else(|| character_settings.active_character.clone());
    
    log_info(&format!("Waking {}", character_name));
    log_info(&format!("Giving {} coffee", character_name));
    log_info(&format!("{} is here", character_name));

    // Show boot greeting
    if let Some(character) = character_registry.get(&character_settings.active_character) {
        if let Some(greeting) = character.boot_greeting() {
            println!();
            println!("{}", greeting);
            println!();
        }
    }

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
    // Use cross-platform relative paths (works from project root)
    #[cfg(target_os = "windows")]
    let piper_exe = "models/piper/piper.exe";
    #[cfg(not(target_os = "windows"))]
    let piper_exe = "models/piper/piper";
    let piper_model = "models/piper/en_US-lessac-low.onnx";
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
    log_info("  /tokens - show token usage");
    log_info("  /conversations - list all conversations");
    log_info("  /new - start new conversation");
    log_info("  /clear - clear conversation history");
    log_info("  /fork [name] - fork current conversation");
    log_info("  /load <id> - load a conversation");
    log_info("  /branches - show branches of current conversation");
    log_info("  /tree - show conversation tree");
    log_info("  /character - show current character");
    log_info("  /character list - list available characters");
    log_info("  /character set <id> - switch character");
    log_info("  /no-jokes - toggle humor on/off");
    log_info("  /serious - toggle serious mode");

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
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let cmd = parts[0].to_lowercase();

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
                    if let Some(tier) = prune.tier_created {
                        println!("  Tier: {} created", tier);
                    }
                }

                if info.message_count > 0 {
                    println!();
                    println!("Messages:");
                    for (i, msg) in conversation_history.messages.iter().enumerate() {
                        let tokens = ConversationHistory::estimate_tokens(&msg.content);
                        let tier_badge = msg.tier_badge();
                        println!("  [{}] {} {} ({} tokens): {}",
                                 i + 1,
                                 tier_badge,
                                 if msg.role == "user" { "User" } else { "Assistant" },
                                 tokens,
                                 if msg.content.len() > 60 {
                                     format!("{}...", &msg.content[..60])
                                 } else {
                                     msg.content.clone()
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
                println!("[INFO] Cleared in-memory conversation history");
                println!("[NOTE] Database history preserved. Use /new to start a fresh conversation.");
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
            // NEW: Conversation Management Commands
            // ----------------------------------------------------------------
            if cmd == "/conversations" {
                match memory.list_conversations(10) {
                    Ok(convos) => {
                        println!();
                        println!("=== Recent Conversations ===");
                        if convos.is_empty() {
                            println!("  No conversations yet.");
                        } else {
                            for conv in convos {
                                let status = if conv.is_active { "ACTIVE" } else { "archived" };
                                let title = conv.title.unwrap_or_else(|| "<untitled>".to_string());
                                println!("  [{}] {} ({}) - {} messages",
                                         conv.id, title, status, conv.message_count);
                                println!("      Created: {}", conv.created_at);
                                println!("      Updated: {}", conv.updated_at);
                                println!();
                            }
                        }
                        println!("============================");
                        println!();
                    }
                    Err(e) => eprintln!("[ERROR] Failed to list conversations: {}", e),
                }
                continue;
            }

            if cmd == "/new" {
                // Archive current conversation and start fresh
                match memory.archive_active_conversation() {
                    Ok(new_id) => {
                        conversation_id_db = new_id;
                        conversation_history.clear();
                        log_info(&format!("Started new conversation #{}", conversation_id_db));
                    }
                    Err(e) => eprintln!("[ERROR] Failed to start new conversation: {}", e),
                }
                continue;
            }

            if cmd == "/delete" {
                if parts.len() < 2 {
                    println!("[ERROR] Usage: /delete <conversation_id>");
                    continue;
                }

                if let Ok(id) = parts[1].parse::<i64>() {
                    match memory.delete_conversation(id) {
                        Ok(_) => {
                            println!("[INFO] Deleted conversation #{}", id);
                            // If we deleted the current conversation, start a new one
                            if id == conversation_id_db {
                                match memory.get_or_create_active_conversation() {
                                    Ok(new_id) => {
                                        conversation_id_db = new_id;
                                        conversation_history.clear();
                                        log_info(&format!("Started new conversation #{}", conversation_id_db));
                                    }
                                    Err(e) => eprintln!("[ERROR] Failed to create new conversation: {}", e),
                                }
                            }
                        }
                        Err(e) => eprintln!("[ERROR] Failed to delete conversation: {}", e),
                    }
                } else {
                    println!("[ERROR] Invalid conversation ID. Usage: /delete <id>");
                }
                continue;
            }


            // ----------------------------------------------------------------
            // CONVERSATION BRANCHING COMMANDS (NEW in v3.0)
            // ----------------------------------------------------------------

            if cmd == "/fork" {
                let branch_name = if parts.len() > 1 {
                    Some(parts[1..].join(" "))
                } else {
                    None
                };

                match memory.fork_conversation(conversation_id_db, None, branch_name) {
                    Ok(new_id) => {
                        conversation_id_db = new_id;

                        // Reload history from new branch
                        conversation_history =
                            match ConversationHistory::load_from_db(&memory, new_id) {
                                Ok(history) => history,
                                Err(e) => {
                                    log_warn(&format!(
                                        "Could not load forked conversation: {}",
                                        e
                                    ));
                                    ConversationHistory::new()
                                }
                            };

                        log_info(&format!("Forked to new conversation #{}", new_id));
                        println!(
                            "[INFO] You can continue from this point in a new direction."
                        );
                    }
                    Err(e) => eprintln!("[ERROR] Failed to fork conversation: {}", e),
                }
                continue;
            }

            if cmd == "/load" {
                if parts.len() < 2 {
                    println!("[ERROR] Usage: /load <conversation_id>");
                    continue;
                }

                if let Ok(id) = parts[1].parse::<i64>() {
                    match memory.switch_to_conversation(id) {
                        Ok(()) => {
                            conversation_id_db = id;

                            // Load history from target conversation
                            conversation_history =
                                match ConversationHistory::load_from_db(&memory, id) {
                                    Ok(history) => {
                                        log_info(&format!(
                                            "Loaded conversation #{} with {} messages",
                                            id,
                                            history.len()
                                        ));
                                        history
                                    }
                                    Err(e) => {
                                        log_warn(&format!(
                                            "Could not load conversation history: {}",
                                            e
                                        ));
                                        ConversationHistory::new()
                                    }
                                };
                        }
                        Err(e) => eprintln!("[ERROR] Failed to load conversation: {}", e),
                    }
                } else {
                    println!("[ERROR] Invalid conversation ID");
                }
                continue;
            }

            if cmd == "/branches" {
                match memory.get_conversation_branches(conversation_id_db) {
                    Ok(branches) => {
                        println!();
                        println!("=== Branches of Conversation #{} ===", conversation_id_db);
                        if branches.is_empty() {
                            println!("  No branches yet.");
                            println!("  Use /fork to create a branch from this conversation.");
                        } else {
                            for branch in branches {
                                let name = branch
                                    .branch_name
                                    .clone()
                                    .or_else(|| branch.title.clone())
                                    .unwrap_or_else(|| "<untitled>".to_string());
                                let status = if branch.is_active { "ACTIVE" } else { "inactive" };
                                println!(
                                    "  [{}] {} ({}) - {} messages",
                                    branch.id, name, status, branch.message_count
                                );
                                println!("      Created: {}", branch.created_at);
                            }
                            println!();
                            println!("  Use /load <id> to switch to a branch.");
                        }
                        println!("=====================================");
                        println!();
                    }
                    Err(e) => eprintln!("[ERROR] Failed to get branches: {}", e),
                }
                continue;
            }

            if cmd == "/tree" {
                // Get root conversation
                let root_id = match memory.get_root_conversation(conversation_id_db) {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("[ERROR] Failed to find root conversation: {}", e);
                        continue;
                    }
                };

                match memory.get_conversation_tree(root_id) {
                    Ok(tree) => {
                        println!();
                        println!("=== Conversation Tree (Root: #{}) ===", tree.root_id);

                        for branch in &tree.branches {
                            let indent = "  ".repeat(branch.branch_depth);
                            let marker = if branch.conversation.id == conversation_id_db {
                                "→ " // Current conversation
                            } else if branch.conversation.is_active {
                                "* " // Active
                            } else {
                                "  "
                            };

                            let name = branch
                                .conversation
                                .branch_name
                                .clone()
                                .or_else(|| branch.conversation.title.clone())
                                .unwrap_or_else(|| "<untitled>".to_string());

                            println!(
                                "{}{}[{}] {} ({} msgs)",
                                indent, marker, branch.conversation.id, name, branch.conversation.message_count
                            );

                            if !branch.children.is_empty() {
                                println!(
                                    "{}  └─ {} branch(es)",
                                    indent,
                                    branch.children.len()
                                );
                            }
                        }

                        println!("======================================");
                        println!();
                        println!("Legend: → = current, * = active");
                        println!("Use /load <id> to switch conversations");
                    }
                    Err(e) => eprintln!("[ERROR] Failed to get conversation tree: {}", e),
                }
                continue;
            }

            // ----------------------------------------------------------------
            // Character Commands
            // ----------------------------------------------------------------
            if cmd == "/character" {
                if parts.len() == 1 {
                    // Show current character
                    if let Some(character) = character_registry.get(&character_settings.active_character) {
                        println!();
                        println!("=== Current Character ===");
                        println!("Name: {}", character.name());
                        println!("ID: {}", character.id());
                        println!("Description: {}", character.description());
                        println!();
                        println!("Settings:");
                        println!("  Humor: {}/5", character_settings.effective_humor(&*character));
                        println!("  Verbosity: {}/5", character_settings.effective_verbosity(&*character));
                        println!("  Directness: {}/5", character_settings.effective_directness(&*character));
                        println!("  Energy: {}/5", character_settings.effective_energy(&*character));
                        println!("  Proactivity: {}/5", character_settings.effective_proactivity(&*character));
                        println!();
                        println!("Modes:");
                        println!("  No Jokes: {}", if character_settings.no_jokes { "ON" } else { "OFF" });
                        println!("  Serious Mode: {}", if character_settings.serious_mode { "ON" } else { "OFF" });
                        println!("========================");
                        println!();
                    }
                } else {
                    match parts[1] {
                        "list" => {
                            println!();
                            println!("=== Available Characters ===");
                            for id in character_registry.list_all() {
                                if let Some(character) = character_registry.get(&id) {
                                    let marker = if id == character_settings.active_character { "→ " } else { "  " };
                                    println!("{}{} - {}", marker, character.name(), character.description());
                                }
                            }
                            println!("===========================");
                            println!();
                            println!("Use '/character set <id>' to switch characters");
                        }
                        "set" => {
                            if parts.len() < 3 {
                                println!("[ERROR] Usage: /character set <character_id>");
                            } else {
                                let new_id = parts[2];
                                if character_registry.contains(new_id) {
                                    character_settings.active_character = new_id.to_string();
                                    match memory.set_active_character(new_id) {
                                        Ok(()) => {
                                            println!("[INFO] Switched to character: {}", new_id);
                                            if let Some(character) = character_registry.get(new_id) {
                                                if let Some(greeting) = character.boot_greeting() {
                                                    println!("{}", greeting);
                                                }
                                            }
                                        }
                                        Err(e) => println!("[ERROR] Failed to save character setting: {}", e),
                                    }
                                } else {
                                    println!("[ERROR] Character '{}' not found. Use '/character list' to see available characters.", new_id);
                                }
                            }
                        }
                        _ => println!("[ERROR] Unknown character command. Try: /character, /character list, /character set <id>"),
                    }
                }
                continue;
            }

            if cmd == "/no-jokes" {
                match memory.toggle_no_jokes() {
                    Ok(new_state) => {
                        character_settings.no_jokes = new_state;
                        println!("[INFO] No jokes mode: {}", if new_state { "ON" } else { "OFF" });
                    }
                    Err(e) => println!("[ERROR] Failed to toggle no jokes mode: {}", e),
                }
                continue;
            }

            if cmd == "/serious" {
                match memory.toggle_serious_mode() {
                    Ok(new_state) => {
                        character_settings.serious_mode = new_state;
                        println!("[INFO] Serious mode: {}", if new_state { "ON" } else { "OFF" });
                    }
                    Err(e) => println!("[ERROR] Failed to toggle serious mode: {}", e),
                }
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

                let mut parts_skill = rest.splitn(2, ' ');
                let skill_id = parts_skill.next().unwrap().to_string();
                let arg_text = parts_skill.next().unwrap_or("").to_string();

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
                "/voice" => {
                    if parts.len() < 2 {
                        log_warn("Usage: /voice on|off|status");
                        continue;
                    }

                    match parts[1] {
                        "on" => {
                            if speech_pipeline.is_running() {
                                log_warn("Voice pipeline already running.");
                            } else {
                                log_info("Starting voice pipeline...");
                                log_info("Speak your command, then say 'voice off' to execute and stop.");
                                let router_clone = Arc::clone(&router);
                                let llm_client_clone = Arc::clone(&llm_client);
                                let tts_clone = Arc::clone(&tts);
                                let voice_history = Arc::new(Mutex::new(ConversationHistory::new()));
                                let character_registry_clone = Arc::clone(&character_registry);
                                let character_settings_clone = character_settings.clone();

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
                                                RouteDecision::CanonResponse(canon) => {
                                                    println!("[VOICE] Canon: {:?} -> {}\n", canon.source, canon.answer);
                                                    
                                                    // Add canon answer to voice history
                                                    voice_history.lock().unwrap().add_assistant_message(canon.answer.clone());
                                                    
                                                    // TTS: Speak the canon answer in voice mode
                                                    if tts_clone.is_initialized() {
                                                        match tts_clone.speak(&canon.answer) {
                                                            Ok(()) => { /* TTS completed */ }
                                                            Err(e) => eprintln!("TTS error: {}", e),
                                                        }
                                                    }
                                                }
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
                                                    let history_snapshot = voice_history.lock().unwrap().clone();
                                                    let request = build_llm_request(
                                                        "voice-req",
                                                        "voice-conv",
                                                        &inf.prompt,
                                                        &history_snapshot,
                                                        &character_registry_clone,
                                                        &character_settings_clone,
                                                    );
                                                    match llm_client_clone.generate(request) {
                                                        Ok(response) => {
                                                            println!("[VOICE] LLM Response: {}\n", response.text);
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
                        "off" => {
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
                        "status" => {
                            if speech_pipeline.is_running() {
                                log_info("Voice pipeline status: RUNNING");
                            } else {
                                log_info("Voice pipeline status: STOPPED");
                            }
                        }
                        _ => log_warn("Unknown voice command. Try: /voice on|off|status"),
                    }
                }
                _ => log_warn("Unknown command. Try '/skill list', '/voice on', '/history', '/tokens', '/conversations', '/new', '/fork', '/load', '/branches', '/tree', or '/clear'."),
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

        // Add user message to conversation history (in-memory) with smart pruning
        conversation_history.add_user_message_with_llm(
            trimmed.to_string(),
            Some(&*llm_client as &dyn LlmClient)
        );

        // Save user message to database
        if conversation_id_db > 0 {
            if let Err(e) = conversation_history.save_message_to_db(
                &memory,
                conversation_id_db,
                "user",
                trimmed,
            ) {
                log_warn(&format!("Failed to save user message to DB: {}", e));
            }
        }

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
                // First, show the routing decision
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
                    RouteDecision::CanonResponse(canon) => {
                        println!("decision:        CanonResponse");
                        println!("  source:        {:?}", canon.source);
                        println!("  answer:        {}", canon.answer);
                        println!();
                        
                        // CRITICAL: Canon responses bypass LLM entirely!
                        // Add to conversation history and database, then return.
                        conversation_history.add_assistant_message_with_llm(
                            canon.answer.clone(),
                            Some(&*llm_client as &dyn LlmClient)
                        );

                        // Save to database
                        if conversation_id_db > 0 {
                            if let Err(e) = conversation_history.save_message_to_db(
                                &memory,
                                conversation_id_db,
                                "assistant",
                                &canon.answer,
                            ) {
                                log_warn(&format!("Failed to save canon response to DB: {}", e));
                            }
                        }

                        // TTS: Speak the canon answer
                        if tts.is_initialized() {
                            match tts.speak(&canon.answer) {
                                Ok(()) => { /* TTS completed */ }
                                Err(e) => log_error(&format!("TTS failed: {}", e)),
                            }
                        }
                        
                        println!("====================");
                        println!();
                        
                        // IMPORTANT: Skip all LLM processing - canon is the final answer!
                        continue;
                    }
                    RouteDecision::InferenceCall(inf) => {
                        println!("decision:        InferenceCall");
                        println!("  mode:          {:?}", inf.mode);
                        println!("  prompt:        {}", inf.prompt);

                        // Ensure we're within token limits before LLM call
                        if conversation_history.needs_pruning() {
                            println!("[INFO] Pruning conversation history before LLM call...");
                            conversation_history.prune_to_limit_with_summary(
                                Some(&*llm_client as &dyn LlmClient)
                            );
                        }

                        // Build the LlmRequest WITH CONVERSATION HISTORY
                        let llm_request = build_llm_request(
                            &request_id,
                            &conversation_id,
                            &inf.prompt,
                            &conversation_history,
                            &character_registry,
                            &character_settings,
                        );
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

                                // Add assistant response to conversation history (in-memory) with smart pruning
                                conversation_history.add_assistant_message_with_llm(
                                    llm_response.text.clone(),
                                    Some(&*llm_client as &dyn LlmClient)
                                );

                                // Save assistant message to database
                                if conversation_id_db > 0 {
                                    if let Err(e) = conversation_history.save_message_to_db(
                                        &memory,
                                        conversation_id_db,
                                        "assistant",
                                        &llm_response.text,
                                    ) {
                                        log_warn(&format!("Failed to save assistant message to DB: {}", e));
                                    }
                                }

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

                // ============================================================
                // Skill Execution with LLM Fallback Logic
                // ============================================================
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
                        let response_text = if let Some(speech) = &result.speech_text {
                            speech.clone()
                        } else {
                            result.message.clone()
                        };

                        conversation_history.add_assistant_message_with_llm(
                            response_text.clone(),
                            Some(&*llm_client as &dyn LlmClient)
                        );

                        // Save assistant message to database
                        if conversation_id_db > 0 {
                            if let Err(e) = conversation_history.save_message_to_db(
                                &memory,
                                conversation_id_db,
                                "assistant",
                                &response_text,
                            ) {
                                log_warn(&format!("Failed to save assistant message to DB: {}", e));
                            }
                        }
                    }

                    // TTS: Speak the result if available
                    speak_if_present(&*tts, &result.speech_text);

                    // ========================================================
                    // LLM Fallback Logic
                    // ========================================================
                    if !result.success {
                        log_warn(&format!(
                            "Skill '{}' failed to execute. Attempting LLM fallback...",
                            skill.skill_id
                        ));

                        // Ensure we're within token limits before fallback LLM call
                        if conversation_history.needs_pruning() {
                            println!("[INFO] Pruning conversation history before fallback LLM call...");
                            conversation_history.prune_to_limit_with_summary(
                                Some(&*llm_client as &dyn LlmClient)
                            );
                        }

                        // Build LLM request with the original user input
                        let llm_request = build_llm_request(
                            &request_id,
                            &conversation_id,
                            trimmed,
                            &conversation_history,
                            &character_registry,
                            &character_settings,
                        );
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

                                // Add assistant response to conversation history (in-memory) with smart pruning
                                conversation_history.add_assistant_message_with_llm(
                                    llm_response.text.clone(),
                                    Some(&*llm_client as &dyn LlmClient)
                                );

                                // Save assistant message to database
                                if conversation_id_db > 0 {
                                    if let Err(e) = conversation_history.save_message_to_db(
                                        &memory,
                                        conversation_id_db,
                                        "assistant",
                                        &llm_response.text,
                                    ) {
                                        log_warn(&format!("Failed to save assistant message to DB: {}", e));
                                    }
                                }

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
