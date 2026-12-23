// TalkOS Shell - Interactive REPL for development and debugging
// Features: Text REPL, IPC, skills, voice pipeline, conversation memory/persistence
// Flow: InferenceRouter -> InferenceCall -> LlmRequest -> OllamaClient -> LlmResponse

use chrono::Utc; // For timestamps in summarization
use clap::Parser;
use std::env;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use talkos_core::core::ai_router::{LlmChatMessage, LlmClient, LlmRequest};
use talkos_core::core::inference_router::{InferenceRouter, RouteDecision};
use talkos_core::core::memory::MemoryCache;
use talkos_core::core::speech_pipeline::SpeechPipeline;
use talkos_core::core::stt::{SpeechToTextBackend, WhisperSTTBackend};
use talkos_core::core::tts::{OpenAiTtsBackend, PiperTtsBackend, TtsBackend, VoiceRouter};
use talkos_core::core::voice_input::cpal_backend::CpalConfig;
use talkos_core::core::voice_input::CpalAudioBackend;

// Builtin skills
use talkos_core::core::skills::registry::SkillRegistry;

use talkos_core::core::skills::builtin::echo::EchoSkill;
use talkos_core::core::skills::builtin::open_app::OpenAppSkill;
use talkos_core::core::skills::builtin::sys_info::SysInfoSkill;

use talkos_core::core::skills::builtin::system_calc::CalcSkill;
use talkos_core::core::skills::builtin::system_list_dir::ListDirSkill;
use talkos_core::core::skills::builtin::system_memory_dump::MemoryDumpSkill;
use talkos_core::core::skills::builtin::system_time::SystemTimeSkill;
use talkos_core::core::skills::builtin::system_weather::WeatherSkill;

use talkos_core::core::skills::builtin::help::HelpSkill;
use talkos_core::core::skills::builtin::uuid::UuidSkill;

use talkos_core::interprocess_communication::bus::IpcBus;
use talkos_core::interprocess_communication::messages::{
    CoreToShellMessage, IndexStatus, IpcMessage, IpcMeta, SearchOptions, SearchResult, SearchScope,
    SearchSource, ShellToCoreMessage,
};

use talkos_llm_ollama::OllamaClient;

mod speech_controller;
use speech_controller::SpeechController;

use talkos_core::core::capture::history::HistoryCapture;
use talkos_core::core::capture::runtime_log::RuntimeLogCapture;
use talkos_core::core::characters::{CharacterRegistry, CharacterSettings};
use talkos_core::core::prompt_builder::PromptBuilder;
use talkos_core::{repo_root, resolve_repo_path};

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
            0 => "",   // No badge for original messages
            1 => "📝", // Single summary
            2 => "📚", // Super-summary
            3 => "🏛️", // Meta-summary
            _ => "⚠️", // Unexpected tier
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
            .clamp(1, 5) // Enforce reasonable limits
    }
}

/// Conversation history with multi-tier token management
#[derive(Clone)]
pub struct ConversationHistory {
    messages: Vec<Message>, // Changed from Vec<(String, String)>
    config: ConversationConfig,
    last_prune_info: Option<PruneInfo>,
}

#[derive(Debug, Clone)]
pub struct PruneInfo {
    messages_before: usize,
    messages_after: usize,
    tokens_before: usize,
    tokens_after: usize,
    tier_created: Option<u8>, // NEW: Track which tier was created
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
        let summary_count = messages_to_summarize
            .iter()
            .filter(|m| m.is_summary())
            .count();
        let original_count = messages_to_summarize.len() - summary_count;
        let max_tier = messages_to_summarize
            .iter()
            .map(|m| m.summary_tier)
            .max()
            .unwrap_or(0);

        // Format messages for LLM
        let mut formatted_messages = String::new();
        for msg in messages_to_summarize {
            let prefix = if msg.is_summary() {
                format!("[Previously Summarized - Tier {}]", msg.summary_tier)
            } else {
                if msg.role == "user" {
                    "User".to_string()
                } else {
                    "Assistant".to_string()
                }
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
                summary_count, max_tier, original_count, formatted_messages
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
            messages: None,
            stream: false,
        };

        log_info(&format!("Generating tier-{} summary...", tier));
        log_debug(&format!(
            "LLM call: mode=prompt, model={:?}, request_id={}, conversation_id={}, prompt_len={}",
            request.model,
            request.request_id,
            request.conversation_id,
            request.prompt.len()
        ));
        let response = llm_client
            .generate(request)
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
    pub fn prune_to_limit_with_summary(&mut self, llm_client: Option<&dyn LlmClient>) {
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
            recent_tokens +=
                Self::estimate_tokens(&msg.role) + Self::estimate_tokens(&msg.content) + 4;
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

        let tier_created = self
            .messages
            .iter()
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
        println!(
            "  Tokens: {} → {} (limit: {})",
            tokens_before, tokens_after, max_tokens
        );
        println!(
            "  Removed: {} messages, {} tokens",
            messages_before - messages_after,
            tokens_before - tokens_after
        );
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
        log_info(&format!(
            "Summarizing {} middle messages to preserve context...",
            end_idx - start_idx
        ));

        match self.summarize_messages_multi_tier(start_idx, end_idx, llm, 1) {
            Ok(summary_text) => {
                let summary_msg = Message::new_summary(
                    "assistant",
                    format!("[Summary: {}]", summary_text.trim()),
                    1,
                );

                let summary_tokens = Self::estimate_tokens(&summary_msg.role)
                    + Self::estimate_tokens(&summary_msg.content)
                    + 4;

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
                        max_tokens
                            .saturating_sub(first_tokens)
                            .saturating_sub(recent_tokens),
                    );
                }
            }
            Err(e) => {
                log_warn(&format!(
                    "Summarization failed: {}. Falling back to deletion.",
                    e
                ));
                self.add_middle_messages_by_budget(
                    pruned_messages,
                    start_idx,
                    end_idx,
                    max_tokens
                        .saturating_sub(first_tokens)
                        .saturating_sub(recent_tokens),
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
                max_tokens
                    .saturating_sub(first_tokens)
                    .saturating_sub(recent_tokens),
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
                    new_tier,
                );

                let summary_tokens = Self::estimate_tokens(&summary_msg.role)
                    + Self::estimate_tokens(&summary_msg.content)
                    + 4;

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
                        max_tokens
                            .saturating_sub(first_tokens)
                            .saturating_sub(recent_tokens),
                    );
                }
            }
            Err(e) => {
                log_warn(&format!(
                    "Multi-tier summarization failed: {}. Falling back to deletion.",
                    e
                ));
                self.add_middle_messages_by_budget(
                    pruned_messages,
                    start_idx,
                    end_idx,
                    max_tokens
                        .saturating_sub(first_tokens)
                        .saturating_sub(recent_tokens),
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
                if msg.role == "user" {
                    "User"
                } else {
                    "Assistant"
                },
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

    /// Returns a slice of all messages in the history.
    ///
    /// This returns the same underlying slice that format_as_prompt() iterates,
    /// including any summaries that replaced original messages during pruning.
    pub fn messages(&self) -> &[Message] {
        &self.messages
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

    // --- Database Persistence ---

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

        memory
            .add_conversation_message(conversation_id, role, message, token_count as usize)
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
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

// --- Semantic Search ---

/// Local search result (shell-specific, includes search_time_ms)
/// This is a shell-local type that extends the IPC SearchResult with timing info.
#[derive(Debug, Clone)]
pub struct LocalSearchResult {
    pub file_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub snippet: String,
    pub relevance: f32,
    pub search_time_ms: u64,
}

/// Error types for search operations
#[derive(Debug)]
pub enum SearchError {
    IndexNotFound,
    IndexCorrupted,
    BackendError(String),
}

impl std::fmt::Display for SearchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SearchError::IndexNotFound => write!(f, "search index not found"),
            SearchError::IndexCorrupted => write!(f, "search index corrupted"),
            SearchError::BackendError(msg) => write!(f, "{}", msg),
        }
    }
}

/// Index statistics
#[derive(Debug)]
pub struct IndexStats {
    pub files_indexed: usize,
    pub chunks_created: usize,
    pub build_time_ms: u64,
    pub last_updated: String,
}

/// Check if search index exists
///
/// M1 Implementation: Returns false (placeholder), unless TALKOS_MOCK_INDEX=1
/// Future: Check for index file in .talkos/search-index/
fn search_index_exists() -> bool {
    // TODO(M1): Implement actual index existence check
    // M1 Testing: Allow mock index for testing
    if std::env::var("TALKOS_MOCK_INDEX").unwrap_or_default() == "1" {
        return true;
    }
    // For now, return false to trigger the friendly prompt
    false
}

/// Perform semantic search
///
/// M1 Implementation: Returns mock results for testing if query contains "mock"
/// Future: Use embeddings + similarity search
fn perform_semantic_search(query: &str) -> Result<Vec<LocalSearchResult>, SearchError> {
    // TODO(M1): Implement actual semantic search
    log_debug(&format!("Search query: {}", query));

    // M1 Testing: Return mock results if query contains "mock"
    if query.contains("mock") {
        return Ok(vec![
            LocalSearchResult {
                file_path: "talkos-shell/src/main.rs".to_string(),
                start_line: 100,
                end_line: 110,
                snippet: "// Example code snippet for testing\nfn main() {\n    println!(\"Hello, TalkOS!\");\n}".to_string(),
                relevance: 0.95,
                search_time_ms: 42,
            },
            LocalSearchResult {
                file_path: "talkos-core/src/core/ai_router/inference_router.rs".to_string(),
                start_line: 234,
                end_line: 245,
                snippet: "// TTS routing logic\npub fn route_tts_request(&self, text: &str) -> RouteResult {\n    // Implementation here\n}".to_string(),
                relevance: 0.87,
                search_time_ms: 42,
            },
        ]);
    }

    // For now, return empty results to test the "no results" flow
    Ok(vec![])
}

/// Parsed search query with optional scope filter (ST-0601, ST-0602, ST-0603)
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSearchQuery {
    query: String,
    sources: Option<Vec<SearchSource>>,
    workspace: Option<String>,
    path_prefix: Option<String>,
    min_time_utc_ms: Option<i64>,
}

/// Parse `/search` command into query text + optional sources + optional workspace + optional path.
///
/// Supports:
/// - `/search docs:"query text"` → sources=[Docs], query="query text", workspace=None, path=None
/// - `/search code+docs:"query"` → sources=[Code, Docs], query="query", workspace=None, path=None
/// - `/search in:talkos-core "query"` → sources=None, query="query", workspace=Some("talkos-core"), path=None
/// - `/search workspace:talkos-shell "query"` → sources=None, query="query", workspace=Some("talkos-shell"), path=None
/// - `/search code:in:talkos-core "query"` → sources=[Code], query="query", workspace=Some("talkos-core"), path=None
/// - `/search path:src/core "query"` → sources=None, workspace=None, path=Some("src/core"), query="query"
/// - `/search code:path:src "query"` → sources=[Code], workspace=None, path=Some("src"), query="query"
/// - `/search in:talkos-core path:src "query"` → sources=None, workspace=Some("talkos-core"), path=Some("src"), query="query"
/// - `/search code:in:talkos-core path:src/core "query"` → all three filters
/// - `/search "query"` → sources=None, workspace=None, path=None (defaults applied later)
/// - `/search query` → sources=None, workspace=None, path=None
fn parse_search_command(line: &str) -> Result<ParsedSearchQuery, String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("/search") {
        return Err("not a search command".to_string());
    }

    let rest_original = trimmed.trim_start_matches("/search").trim_start();
    if rest_original.is_empty() {
        return Err("empty search query".to_string());
    }

    // ST-0804: Parse since: modifier (pre-query modifier only)
    // Helper to extract and parse since: token
    fn parse_since_modifier(rest: &str) -> Result<(Option<i64>, String), String> {
        use chrono::{Local, TimeZone, Utc};

        // Define quote_pos = rest.find('"')
        let quote_pos = rest.find('"');

        // Define modifier_region: if quote_pos.is_some(): &rest[..quote_pos] else: rest
        let modifier_region = if let Some(qp) = quote_pos {
            &rest[..qp]
        } else {
            rest
        };

        // Scan modifier_region tokens split by ASCII whitespace
        let tokens: Vec<&str> = modifier_region.split_ascii_whitespace().collect();

        // Find first since: token
        let mut since_value: Option<i64> = None;
        let mut since_token_idx: Option<usize> = None;

        for (idx, token) in tokens.iter().enumerate() {
            if token.starts_with("since:") {
                let spec = &token[6..]; // "since:" is 6 chars

                // Parse the spec
                let utc_ms = if spec == "today" {
                    // since:today => local midnight of current local date -> convert to UTC -> millis
                    let now_local = Local::now();
                    let local_midnight = now_local
                        .date_naive()
                        .and_hms_opt(0, 0, 0)
                        .ok_or_else(|| "failed to create local midnight".to_string())?;
                    let local_dt = Local
                        .from_local_datetime(&local_midnight)
                        .earliest()
                        .ok_or_else(|| "ambiguous local midnight (DST)".to_string())?;
                    local_dt.with_timezone(&Utc).timestamp_millis()
                } else if spec.len() > 1 && spec.ends_with('h') {
                    // since:<N>h where N >= 1
                    let n_str = &spec[..spec.len() - 1];
                    let n: u64 = n_str.parse().map_err(|_| {
                        format!(
                            "invalid since: spec \"{}\" (expected <N>h where N >= 1)",
                            spec
                        )
                    })?;
                    if n < 1 {
                        return Err(format!("invalid since: spec \"{}\" (N must be >= 1)", spec));
                    }
                    let now_utc_ms = Utc::now().timestamp_millis();
                    now_utc_ms.saturating_sub(n as i64 * 3_600_000)
                } else if spec.len() > 1 && spec.ends_with('m') {
                    // since:<N>m where N >= 1
                    let n_str = &spec[..spec.len() - 1];
                    let n: u64 = n_str.parse().map_err(|_| {
                        format!(
                            "invalid since: spec \"{}\" (expected <N>m where N >= 1)",
                            spec
                        )
                    })?;
                    if n < 1 {
                        return Err(format!("invalid since: spec \"{}\" (N must be >= 1)", spec));
                    }
                    let now_utc_ms = Utc::now().timestamp_millis();
                    now_utc_ms.saturating_sub(n as i64 * 60_000)
                } else if spec.len() == 10 && spec.matches('-').count() == 2 {
                    // YYYY-MM-DD format
                    let parts: Vec<&str> = spec.split('-').collect();
                    if parts.len() != 3 {
                        return Err(format!(
                            "invalid since: spec \"{}\" (expected YYYY-MM-DD)",
                            spec
                        ));
                    }
                    let year: i32 = parts[0]
                        .parse()
                        .map_err(|_| format!("invalid year in \"{}\"", spec))?;
                    let month: u32 = parts[1]
                        .parse()
                        .map_err(|_| format!("invalid month in \"{}\"", spec))?;
                    let day: u32 = parts[2]
                        .parse()
                        .map_err(|_| format!("invalid day in \"{}\"", spec))?;

                    let local_midnight = chrono::NaiveDate::from_ymd_opt(year, month, day)
                        .ok_or_else(|| format!("invalid date \"{}\"", spec))?
                        .and_hms_opt(0, 0, 0)
                        .ok_or_else(|| format!("failed to create midnight for \"{}\"", spec))?;
                    let local_dt = Local
                        .from_local_datetime(&local_midnight)
                        .earliest()
                        .ok_or_else(|| {
                            format!("ambiguous local midnight for \"{}\" (DST)", spec)
                        })?;
                    local_dt.with_timezone(&Utc).timestamp_millis()
                } else {
                    return Err(format!(
                        "invalid since: spec \"{}\" (expected: today, YYYY-MM-DD, <N>h, or <N>m)",
                        spec
                    ));
                };

                since_value = Some(utc_ms);
                since_token_idx = Some(idx);
                break; // Parse only the first since token
            }
        }

        // Remove all since: tokens from the modifier_region before continuing parsing
        // Remove the token plus any single adjacent whitespace on either side
        let mut cleaned_rest = rest.to_string();
        if let Some(idx) = since_token_idx {
            if let Some(token) = tokens.get(idx) {
                // Find the token in the original string (in modifier_region)
                if let Some(pos) = modifier_region.find(token) {
                    // Remove token and surrounding whitespace
                    let before = &cleaned_rest[..pos];
                    let after_start = pos + token.len();
                    let after = if after_start < cleaned_rest.len() {
                        &cleaned_rest[after_start..]
                    } else {
                        ""
                    };
                    // Trim whitespace on both sides
                    cleaned_rest = format!("{}{}", before.trim_end(), after.trim_start());
                }
            }
        }

        Ok((since_value, cleaned_rest))
    }

    // Extract since: modifier before other parsing
    let (min_time_utc_ms, rest_after_since) = parse_since_modifier(rest_original)?;
    let rest = rest_after_since.as_str();

    // Helper to parse the query text (quoted or unquoted)
    fn parse_query_text(raw: &str) -> Result<String, String> {
        let candidate = raw.trim();
        if candidate.is_empty() {
            return Err("empty search query".to_string());
        }

        if candidate.starts_with('"') {
            if let Some(end) = candidate[1..].find('"') {
                let inner = candidate[1..1 + end].trim();
                if inner.is_empty() {
                    return Err("empty search query".to_string());
                }
                Ok(inner.to_string())
            } else {
                Err("unclosed quote in search query".to_string())
            }
        } else {
            // Reject unquoted queries that include ':' to avoid scope ambiguity
            if candidate.contains(':') {
                return Err(
                    "colon in query requires quotes (e.g., /search docs:\"path:src\")".to_string(),
                );
            }
            Ok(candidate.to_string())
        }
    }

    // Helper to parse scope prefix into sources vector
    fn parse_scope_prefix(prefix: &str) -> Result<Vec<SearchSource>, String> {
        if prefix.is_empty() {
            return Err("missing source scope before ':'".to_string());
        }

        let mut sources: Vec<SearchSource> = Vec::new();

        for token in prefix.split('+') {
            let name = token.trim();
            if name.is_empty() {
                return Err("invalid source scope syntax".to_string());
            }

            let source = match name.to_ascii_lowercase().as_str() {
                "code" => SearchSource::Code,
                "docs" => SearchSource::Docs,
                "logs" => SearchSource::Logs,
                "history" => SearchSource::History,
                other => return Err(format!("invalid source \"{}\"", other)),
            };

            if !sources.contains(&source) {
                sources.push(source);
            }
        }

        if sources.is_empty() {
            return Err("no valid sources provided".to_string());
        }

        Ok(sources)
    }

    // Helper to validate workspace name
    fn validate_workspace_name(name: &str) -> Result<(), String> {
        if name.is_empty() {
            return Err("workspace name required".to_string());
        }
        if name.contains('/') || name.contains('\\') {
            return Err(format!(
                "invalid workspace \"{}\" (must not contain / or \\)",
                name
            ));
        }
        if name.contains("..") {
            return Err(format!(
                "invalid workspace \"{}\" (must not contain ..)",
                name
            ));
        }
        Ok(())
    }

    // Helper to validate and normalize path prefix (ST-0603)
    fn validate_path_prefix(prefix: &str) -> Result<String, String> {
        if prefix.is_empty() {
            return Err("path prefix required".to_string());
        }

        // Reject dangerous patterns
        if prefix.contains("..") {
            return Err("path prefix must not contain '..'".to_string());
        }

        // Normalize slashes to forward slashes
        let normalized = prefix.replace('\\', "/");

        // Reject empty segments (e.g., path:///foo) - check before trimming
        if normalized.contains("//") {
            return Err("path prefix must not contain empty segments (//)".to_string());
        }

        // Remove leading ./ or /
        let trimmed = normalized.trim_start_matches("./").trim_start_matches('/');

        if trimmed.is_empty() {
            return Err(
                "path prefix required after normalization (e.g., path:/ or path:./ are invalid)"
                    .to_string(),
            );
        }

        // Return normalized path (backend will add trailing / if needed)
        // Backend handles SQL LIKE escaping (%, _, \)
        Ok(trimmed.to_string())
    }

    // ST-0603: Check for path modifiers first (path comes after sources/workspace)
    // Look for "path:" in the prefix (before query)
    // IMPORTANT: Only detect "path:" in the modifier prefix, not inside quoted query text
    // If rest starts with a quote, skip path parsing (no modifiers)
    if !rest.starts_with('"') {
        // Count "path:" occurrences, but only before the first quote
        let quote_pos = rest.find('"');
        let search_range = if let Some(qp) = quote_pos {
            &rest[..qp]
        } else {
            rest
        };

        let path_count = search_range.matches("path:").count();

        // Check for duplicate path modifiers
        if path_count > 1 {
            return Err("duplicate path modifier (use only one 'path:' modifier)".to_string());
        }

        // If path modifier found, parse it
        if let Some(path_pos) = search_range.find("path:") {
            // Split into: [sources_and_workspace_part, path_and_query]
            let before_path = &rest[..path_pos].trim();
            let after_path_keyword = &rest[path_pos + 5..]; // "path:" is 5 chars
                                                            // Parse sources and workspace from before_path (if any)
            let (sources, workspace) = if before_path.is_empty() {
                (None, None)
            } else {
                // Recursively parse the part before "path:" for sources and workspace
                // We can reuse the workspace parsing logic
                let in_count = before_path.matches("in:").count();
                let workspace_count = before_path.matches("workspace:").count();

                // Check for duplicate workspace modifiers
                if (in_count > 0 && workspace_count > 0) || in_count > 1 || workspace_count > 1 {
                    return Err(
                        "duplicate workspace modifier (use only 'in:' or 'workspace:', not both)"
                            .to_string(),
                    );
                }

                let (parsed_sources, parsed_workspace) = if let Some(pos) = before_path
                    .find("in:")
                    .or_else(|| before_path.find("workspace:"))
                {
                    // Has workspace modifier
                    let before_workspace = &before_path[..pos].trim();
                    let after_workspace_keyword = &before_path[pos..];

                    let (_workspace_keyword, workspace_and_rest) =
                        if after_workspace_keyword.starts_with("in:") {
                            ("in:", &after_workspace_keyword[3..])
                        } else if after_workspace_keyword.starts_with("workspace:") {
                            ("workspace:", &after_workspace_keyword[10..])
                        } else {
                            return Err("malformed workspace modifier".to_string());
                        };

                    // Parse sources (if any) before workspace
                    let srcs = if before_workspace.is_empty() {
                        None
                    } else {
                        if before_workspace.ends_with(':') {
                            let prefix = before_workspace.trim_end_matches(':');
                            Some(parse_scope_prefix(prefix)?)
                        } else {
                            return Err("wrong order: use [sources:]in:workspace:path:prefix \"query\" (sources must come before workspace)".to_string());
                        }
                    };

                    // Parse workspace name (everything after workspace keyword, up to end)
                    let workspace_name = workspace_and_rest.trim();
                    if workspace_name.is_empty() {
                        return Err("workspace name required".to_string());
                    }
                    validate_workspace_name(workspace_name)?;

                    (srcs, Some(workspace_name.to_string()))
                } else {
                    // No workspace, check for sources only
                    if let Some(colon_idx) = before_path.find(':') {
                        let prefix = before_path[..colon_idx].trim();
                        let sources = parse_scope_prefix(prefix)?;
                        (Some(sources), None)
                    } else {
                        // No modifiers before path
                        (None, None)
                    }
                };

                (parsed_sources, parsed_workspace)
            };

            // Parse path prefix and query from after_path_keyword
            let path_and_query = after_path_keyword.trim();
            if path_and_query.is_empty() {
                return Err("path prefix required".to_string());
            }

            // Find where path prefix ends (space or quote or colon for query)
            let mut path_end = path_and_query.len();
            let mut found_separator = false;
            for (i, ch) in path_and_query.char_indices() {
                if ch.is_whitespace() || ch == '"' {
                    path_end = i;
                    found_separator = true;
                    break;
                }
            }

            let (path_prefix_raw, query_part) = if found_separator {
                let path_raw = path_and_query[..path_end].trim();
                let q_part = path_and_query[path_end..].trim_start();
                (path_raw, q_part)
            } else {
                // No space: try colon-separated format (path:prefix:query)
                if let Some(colon_idx) = path_and_query.find(':') {
                    let path_raw = path_and_query[..colon_idx].trim();
                    let q_part = path_and_query[colon_idx + 1..].trim_start();
                    (path_raw, q_part)
                } else {
                    // No separator - entire thing is path (invalid, need query)
                    return Err("empty search query".to_string());
                }
            };

            // Validate and normalize path prefix
            let path_prefix = validate_path_prefix(path_prefix_raw)?;

            // Check for wrong order - if query starts with source/workspace scope, reject
            let query_part_lower = query_part.to_ascii_lowercase();
            if query_part_lower.starts_with("code:")
                || query_part_lower.starts_with("docs:")
                || query_part_lower.starts_with("in:")
                || query_part_lower.starts_with("workspace:")
            {
                return Err("wrong order: use [sources:][in:workspace:]path:prefix \"query\" (path must come after sources and workspace)".to_string());
            }

            let query = parse_query_text(query_part)?;

            return Ok(ParsedSearchQuery {
                query,
                sources,
                workspace,
                path_prefix: Some(path_prefix),
                min_time_utc_ms,
            });
        }
    }

    // ST-0602: Check for workspace modifiers (in: or workspace:)
    // Look for "in:" or "workspace:" patterns
    let in_count = rest.matches("in:").count();
    let workspace_count = rest.matches("workspace:").count();

    // Check for duplicate workspace modifiers
    if (in_count > 0 && workspace_count > 0) || in_count > 1 || workspace_count > 1 {
        return Err(
            "duplicate workspace modifier (use only 'in:' or 'workspace:', not both)".to_string(),
        );
    }

    // If workspace modifier found, parse it
    if let Some(pos) = rest.find("in:").or_else(|| rest.find("workspace:")) {
        // Split into: [sources_part, workspace_and_query]
        let before_workspace = &rest[..pos].trim();
        let after_workspace_keyword = &rest[pos..];

        // Determine which keyword was found
        let (_workspace_keyword, workspace_and_query) =
            if after_workspace_keyword.starts_with("in:") {
                ("in:", &after_workspace_keyword[3..])
            } else if after_workspace_keyword.starts_with("workspace:") {
                ("workspace:", &after_workspace_keyword[10..])
            } else {
                // Should not happen, but handle gracefully
                return Err("malformed workspace modifier".to_string());
            };

        // Phase 1: Order-dependent - check if there's a source scope after workspace (wrong order)
        // After parsing workspace, if the query part starts with "code:" or "docs:", it's wrong order
        // We'll check this after we extract the workspace name

        // Parse sources part (if any) - before workspace modifier
        let sources = if before_workspace.is_empty() {
            None
        } else {
            // Check if it ends with ':' (source:in:workspace format)
            if before_workspace.ends_with(':') {
                let prefix = before_workspace.trim_end_matches(':');
                Some(parse_scope_prefix(prefix)?)
            } else {
                // Phase 1: Order-dependent only - sources must come before workspace
                // If there's text before workspace but no ':', it's malformed
                return Err("wrong order: use [sources:]in:workspace:\"query\" (sources must come before workspace)".to_string());
            }
        };

        // Parse workspace name and query
        // Format: workspace_name "query" (space-separated) or workspace_name:query (colon-separated)
        let workspace_and_query = workspace_and_query.trim();
        if workspace_and_query.is_empty() {
            return Err("workspace name required".to_string());
        }

        // Try space-separated format first (in:workspace "query")
        // Find first whitespace or quote
        let mut workspace_end = workspace_and_query.len();
        let mut found_space = false;
        for (i, ch) in workspace_and_query.char_indices() {
            if ch.is_whitespace() || ch == '"' {
                workspace_end = i;
                found_space = true;
                break;
            }
        }

        let (workspace_name, query_part) = if found_space {
            // Space-separated format
            let ws_name = workspace_and_query[..workspace_end].trim();
            if ws_name.is_empty() {
                return Err("workspace name required".to_string());
            }
            validate_workspace_name(ws_name)?;

            let q_part = workspace_and_query[workspace_end..].trim_start();
            if q_part.is_empty() {
                return Err("empty search query".to_string());
            }

            // Phase 1: Check for wrong order - if query starts with source scope, reject
            let q_part_lower = q_part.to_ascii_lowercase();
            if q_part_lower.starts_with("code:") || q_part_lower.starts_with("docs:") {
                return Err("wrong order: use [sources:]in:workspace \"query\" (sources must come before workspace)".to_string());
            }

            (ws_name, q_part)
        } else {
            // No space: try colon-separated format (in:workspace:query)
            // But only if there's exactly one colon after the workspace name
            if let Some(colon_idx) = workspace_and_query.find(':') {
                let ws_name = workspace_and_query[..colon_idx].trim();
                if ws_name.is_empty() {
                    return Err("workspace name required".to_string());
                }
                validate_workspace_name(ws_name)?;

                let q_part = workspace_and_query[colon_idx + 1..].trim_start();

                // Phase 1: Check for wrong order - if query starts with source scope, reject
                let q_part_lower = q_part.to_ascii_lowercase();
                if q_part_lower.starts_with("code:") || q_part_lower.starts_with("docs:") {
                    return Err("wrong order: use [sources:]in:workspace \"query\" (sources must come before workspace)".to_string());
                }

                (ws_name, q_part)
            } else {
                // No space and no colon - entire thing is workspace name (invalid)
                return Err("workspace name required".to_string());
            }
        };

        let query = parse_query_text(query_part)?;

        return Ok(ParsedSearchQuery {
            query,
            sources,
            workspace: Some(workspace_name.to_string()),
            path_prefix: None,
            min_time_utc_ms,
        });
    }

    // No workspace modifier: use existing ST-0601 logic
    // If the rest starts with a quote, there is no scope prefix.
    if rest.starts_with('"') {
        let query = parse_query_text(rest)?;
        return Ok(ParsedSearchQuery {
            query,
            sources: None,
            workspace: None,
            path_prefix: None,
            min_time_utc_ms,
        });
    }

    // Attempt to split on the first ':' to detect a scope prefix.
    if let Some(colon_idx) = rest.find(':') {
        let (prefix, query_part) = rest.split_at(colon_idx);
        let query_part = query_part.trim_start_matches(':').trim_start();

        let sources = parse_scope_prefix(prefix.trim())?;
        let query = parse_query_text(query_part)?;

        return Ok(ParsedSearchQuery {
            query,
            sources: Some(sources),
            workspace: None,
            path_prefix: None,
            min_time_utc_ms,
        });
    }

    // No scope prefix: treat entire remainder as query
    let query = parse_query_text(rest)?;
    Ok(ParsedSearchQuery {
        query,
        sources: None,
        workspace: None,
        path_prefix: None,
        min_time_utc_ms,
    })
}

/// Render search results as a formatted string (ST-0402)
///
/// Formats results according to ST-0402 specification:
/// - Index (1-based numbering)
/// - Path (workspace/path if workspace exists, else just path)
/// - Line range (L<start>-L<end>)
/// - Score (3 decimals)
/// - Snippet (single-line, trimmed, or "(no snippet)" if empty)
///
/// # Arguments
/// * `results` - Slice of SearchResult to render
///
/// # Returns
/// Formatted string with header and numbered list
fn render_search_results(results: &[SearchResult]) -> String {
    if results.is_empty() {
        return String::new();
    }

    let mut output = format!("{} results:\n", results.len());

    for (i, result) in results.iter().enumerate() {
        let idx = i + 1;

        // Format line range: L<start>-<end>
        let loc = format!("L{}-{}", result.start_line, result.end_line);

        // Format score: 3 decimals
        let score_str = format!("{:.3}", result.score);

        // Source tag for visibility
        let source_tag = match result.source {
            SearchSource::Code => "[Code]",
            SearchSource::Docs => "[Docs]",
            SearchSource::Logs => "[Logs]",
            SearchSource::History => "[History]",
        };

        // Include workspace prefix when present for clarity
        let where_str = if let Some(ref ws) = result.workspace {
            format!("{}/{}", ws, result.path)
        } else {
            result.path.clone()
        };

        // Format snippet: single-line (replace \n with spaces), trim, or "(no snippet)" if empty
        let snippet = if result.snippet.is_empty() {
            "(no snippet)".to_string()
        } else {
            result
                .snippet
                .replace("\r\n", " ") // Replace \r\n first to avoid double spaces
                .replace('\n', " ")
                .replace('\r', " ")
                .trim()
                .to_string()
        };

        // Line format: {idx}) {where_str} {loc} {score} {snippet}
        output.push_str(&format!(
            "{}) {} {} {} {} {}\n",
            idx, source_tag, where_str, loc, score_str, snippet
        ));
    }

    output
}

/// Generate search suggestions based on failed query
///
/// M1 Implementation: Basic word-splitting suggestions
/// Future: Use embeddings to suggest related terms
fn generate_search_suggestions(query: &str) -> Vec<String> {
    let words: Vec<&str> = query.split_whitespace().collect();

    if words.len() <= 1 {
        return vec![];
    }

    let mut suggestions = Vec::new();

    // Suggest removing last word
    if words.len() >= 2 {
        let shorter = words[..words.len() - 1].join(" ");
        suggestions.push(format!("/search \"{}\"", shorter));
    }

    // Suggest first and last word only (if 3+ words)
    if words.len() >= 3 {
        let first_last = format!("{} {}", words[0], words[words.len() - 1]);
        suggestions.push(format!("/search \"{}\"", first_last));
    }

    suggestions
}

/// Build search index
///
/// ST-0003 Implementation: Walk codebase with inclusion/exclusion rules
/// Future: Generate embeddings and build vector index
fn build_search_index(rebuild: bool) -> Result<IndexStats, SearchError> {
    use talkos_core::core::semantic_search::indexer::{walk_index_roots, IndexConfig};

    log_debug(&format!("Building index (rebuild={})", rebuild));

    let start_time = std::time::Instant::now();

    // Get MVP configuration
    let config = IndexConfig::default_mvp();

    // Walk index roots and collect files
    let walk_result = walk_index_roots(&config).map_err(|e| SearchError::BackendError(e))?;

    let elapsed_ms = start_time.elapsed().as_millis() as u64;

    // Print summary
    println!();
    println!("=== Index Build Summary ===");
    println!("Repository root: {}", walk_result.repo_root.display());
    println!("Roots scanned: {}", config.roots.len());
    for root in &config.roots {
        let full_path = walk_result.repo_root.join(root);
        let status = if full_path.exists() { "✓" } else { "✗" };
        println!("  {} {}", status, root.display());
    }
    println!();
    println!("Files to index: {}", walk_result.files_to_index.len());
    println!("Roots scanned: {}", walk_result.roots_scanned.join(", "));
    println!();

    let stats = &walk_result.skip_stats;
    if stats.total() > 0 {
        println!("Skipped {} files:", stats.total());
        if stats.excluded_dirs > 0 {
            println!("  {} in excluded directories", stats.excluded_dirs);
        }
        if stats.wrong_extension > 0 {
            println!("  {} wrong file type", stats.wrong_extension);
        }
        if stats.binaries > 0 {
            println!("  {} binaries", stats.binaries);
        }
        if stats.too_large > 0 {
            println!("  {} too large (>1MB)", stats.too_large);
        }
        if stats.secrets > 0 {
            println!("  {} secrets/sensitive", stats.secrets);
        }
        println!();
    }

    // TODO(M2): Generate embeddings and store in vector database

    Ok(IndexStats {
        files_indexed: walk_result.files_to_index.len(),
        chunks_created: 0, // TODO(M2): Implement chunking
        build_time_ms: elapsed_ms,
        last_updated: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    })
}

/// Get index statistics
///
/// M1 Implementation: Returns placeholder stats
/// Future: Read stats from index metadata
fn get_index_stats() -> Result<IndexStats, SearchError> {
    // TODO(M1): Implement actual stats retrieval
    Err(SearchError::IndexNotFound)
}

/// Show expanded snippet by re-reading file
///
/// M1 Implementation: Reads file and extracts lines around the match
/// Provides ~10 lines of context before and after
fn show_expanded_snippet(result: &SearchResult) -> Result<String, std::io::Error> {
    use std::fs::File;
    use std::io::{BufRead, BufReader};

    // Resolve repository-relative path to absolute path
    let abs_path = resolve_repo_path(result.workspace.as_deref(), &result.path).map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Invalid path: {}", e),
        )
    })?;

    let file = File::open(&abs_path)?;
    let reader = BufReader::new(file);

    // Calculate context window (10 lines before/after)
    let context_lines = 10;
    let start = (result.start_line as usize).saturating_sub(context_lines);
    let end = (result.end_line as usize) + context_lines;

    let mut output = String::new();
    for (line_num, line) in reader.lines().enumerate() {
        let line_num_1based = line_num + 1;

        if line_num_1based >= start && line_num_1based <= end {
            let line_content = line?;
            // Highlight the actual match lines
            if line_num_1based >= (result.start_line as usize)
                && line_num_1based <= (result.end_line as usize)
            {
                output.push_str(&format!("{:4} > {}\n", line_num_1based, line_content));
            } else {
                output.push_str(&format!("{:4}   {}\n", line_num_1based, line_content));
            }
        }

        // Stop reading if we're past the end
        if line_num_1based > end {
            break;
        }
    }

    Ok(output)
}

/// Explain a code snippet using LLM (one-off call)
///
/// M1 Implementation: Makes a single LLM request without affecting conversation history
fn explain_snippet(result: &SearchResult, llm_client: &dyn LlmClient) -> Result<String, String> {
    // Use repository-relative path directly for display
    let file_path = result.path.clone();

    // Build a grounded prompt
    let prompt = format!(
        "Explain this code snippet from {}:\n\n```\n{}\n```\n\nExplain only using this snippet. If context is missing, say so.",
        file_path,
        result.snippet
    );

    // Create a one-off LLM request
    let request = LlmRequest {
        request_id: format!("explain-{}", chrono::Local::now().timestamp()),
        conversation_id: "explain-snippet".to_string(),
        model: None, // Use default model
        prompt,
        max_tokens: None,       // Use default
        temperature: Some(0.3), // Lower temperature for technical explanations
        top_p: None,
        stop_sequences: vec![],
        messages: None,
        stream: false,
    };

    // Call LLM
    log_debug(&format!(
        "LLM call: mode=prompt, model={:?}, request_id={}, conversation_id={}, prompt_len={}",
        request.model,
        request.request_id,
        request.conversation_id,
        request.prompt.len()
    ));
    match llm_client.generate(request) {
        Ok(response) => Ok(response.text),
        Err(e) => Err(format!("{}", e)),
    }
}

// --- Logging ---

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

// --- Core -> Shell Output Handler (non-routing messages) ---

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

// --- LLM Request Helpers ---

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
        messages: None,
        stream: false,
    }
}

/// Build chat messages for message-mode LLM requests.
///
/// Output order (locked):
/// 1. System message with full system prompt
/// 2. History messages (prior turns only - role copied as-is: "user" or "assistant")
/// 3. Current user input (the new message being sent NOW)
///
/// IMPORTANT: This function defensively checks if the last message in history
/// matches current_input (using trimmed comparison). If so, it excludes that
/// message from history to prevent double-appending. This handles cases where
/// the user message was already added to history before calling this function.
///
/// The comparison uses `.trim()` on both sides to handle cases where one value
/// is trimmed (e.g., `trimmed` variable) and the other isn't (e.g., stored in history).
fn build_llm_messages(
    system_prompt: String,
    history: &ConversationHistory,
    current_input: &str,
) -> Vec<LlmChatMessage> {
    let mut messages = Vec::new();

    // 1. System message
    messages.push(LlmChatMessage::new("system", system_prompt));

    // 2. History messages - exclude last message if it matches current_input
    // Use trim() on both sides to handle cases where one is trimmed and the other isn't
    let history_messages = history.messages();
    let exclude_last = history_messages
        .last()
        .map(|last_msg| last_msg.role == "user" && last_msg.content.trim() == current_input.trim())
        .unwrap_or(false);

    let history_end = if exclude_last {
        history_messages.len().saturating_sub(1)
    } else {
        history_messages.len()
    };

    for msg in &history_messages[..history_end] {
        messages.push(LlmChatMessage::new(&msg.role, &msg.content));
    }

    // 3. Current user input - always append once
    // Check if it's a system note from router injection
    if current_input.trim_start().starts_with("System note:") {
        messages.push(LlmChatMessage::new("system", current_input));
    } else {
        messages.push(LlmChatMessage::new("user", current_input));
    }

    messages
}

/// Build an LlmRequest configured for chat mode (message-based).
///
/// This constructs a request with messages populated and prompt empty.
/// Used for conversational paths (REPL inference, voice, skill fallback).
///
/// Parameters match build_llm_request():
/// - `current_input` = the current user message (same as `prompt` param in build_llm_request)
/// - `history` = prior conversation turns (does NOT include current_input)
fn build_llm_chat_request(
    request_id: &str,
    conversation_id: &str,
    current_input: &str, // Same as `prompt` in build_llm_request - e.g., inf.prompt
    history: &ConversationHistory,
    character_registry: &CharacterRegistry,
    character_settings: &CharacterSettings,
) -> LlmRequest {
    // Get the active character (same as build_llm_request)
    let character = character_registry
        .get(&character_settings.active_character)
        .expect("Active character not found in registry");

    // Build the layered system prompt (same as build_llm_request)
    let prompt_builder = PromptBuilder::new(&*character, character_settings);
    let system_prompt = prompt_builder.build();

    // Build messages instead of concatenated prompt
    // current_input becomes the final "user" message (not yet in history)
    let messages = build_llm_messages(system_prompt, history, current_input);

    LlmRequest {
        request_id: request_id.to_string(),
        conversation_id: conversation_id.to_string(),
        model: None,
        prompt: String::new(), // Empty for chat mode
        max_tokens: None,
        temperature: None,
        top_p: None,
        stop_sequences: vec![],
        messages: Some(messages),
        stream: false,
    }
}

fn preview_llm_request(req: &LlmRequest) {
    println!("--- LLM Request Preview ---");
    println!("{:#?}", req);
    println!("---------------------------");
}

// --- TTS Helper ---

/// Speak text using TTS if speech_text is present.
fn speak_if_present(speech: &SpeechController, speech_text: &Option<String>) {
    if let Some(text) = speech_text {
        speech.speak(text.clone());
    }
}

// --- Shell Entrypoint ---

#[derive(Parser)]
#[command(name = "talkos-shell")]
#[command(about = "TalkOS Smart Terminal")]
struct Cli {
    /// Reindex all Rust code using AST chunker (ST-0703)
    #[arg(long)]
    reindex_code: bool,

    /// Run LLM chat smoke test and exit
    #[arg(long)]
    llm_chat_smoke: bool,
}

fn main() {
    let cli = Cli::parse();

    if cli.reindex_code {
        println!("Reindexing Rust code with AST chunker...");

        use talkos_core::core::semantic_search::reindex::reindex_rust_code;

        match reindex_rust_code() {
            Ok(stats) => {
                println!("✅ Reindex complete!");
                println!("  Chunks deleted: {}", stats.chunks_deleted);
                println!("  Files chunked: {}", stats.files_chunked);
                println!("  Chunks created: {}", stats.chunks_created);
                println!("  Chunks with metadata: {}", stats.chunks_with_metadata);
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("❌ Reindex failed: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Handle --llm-chat-smoke flag (early exit, before audio/Whisper init)
    if cli.llm_chat_smoke {
        use talkos_core::core::ai_router::{LlmChatMessage, LlmClient, LlmRequest};
        use talkos_llm_ollama::OllamaClient;

        eprintln!("Running LLM chat smoke test..."); // Status to stderr

        // Minimal init: only what's needed for OllamaClient
        let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");
        let active_model = memory
            .get_value("llm.active_model")
            .unwrap_or(None)
            .unwrap_or_else(|| "gemma3:12b".to_string());
        let llm_client = OllamaClient::new(&active_model);

        let messages = vec![
            LlmChatMessage::new("system", "TalkOS chat smoke test. Reply with exactly: OK"),
            LlmChatMessage::new("user", "Say OK"),
        ];

        let request = LlmRequest {
            request_id: "chat-smoke-test".to_string(),
            conversation_id: "smoke-test".to_string(),
            model: None,
            prompt: String::new(),
            max_tokens: Some(10),
            temperature: Some(0.0),
            top_p: None,
            stop_sequences: vec![],
            messages: Some(messages),
            stream: false,
        };

        match llm_client.generate(request) {
            Ok(response) => {
                println!("{}", response.text); // LLM output to stdout (machine-readable)
                if response.text.contains("OK") {
                    std::process::exit(0);
                } else {
                    eprintln!("Expected response to contain 'OK'");
                    std::process::exit(1);
                }
            }
            Err(e) => {
                eprintln!("Chat smoke test failed: {}", e);
                std::process::exit(1);
            }
        }
    }

    println!();
    println!("Warming TalkOS Shell...");

    let memory = MemoryCache::new().expect("Failed to initialize TalkOS memory");

    // Load character settings early to show friendly wake-up messages
    let character_registry = Arc::new(CharacterRegistry::new());
    let mut character_settings = match memory.load_character_settings() {
        Ok(settings) => settings,
        Err(_) => CharacterSettings::default(),
    };
    let character_name = character_registry
        .get(&character_settings.active_character)
        .map(|c| c.name().to_string())
        .unwrap_or_else(|| character_settings.active_character.clone());

    println!();
    println!("{} yawns. Que onda, Doug.", character_name);
    println!();

    // Load or create active conversation
    let mut conversation_id_db = match memory.get_or_create_active_conversation() {
        Ok(id) => {
            println!("Memory: awake and listening");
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
            Ok(history) => history,
            Err(e) => {
                log_warn(&format!(
                    "Could not load conversation history: {}. Starting fresh.",
                    e
                ));
                ConversationHistory::new()
            }
        }
    } else {
        ConversationHistory::new()
    };

    // Register built-in skills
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

    // Routers
    let router = Arc::new(InferenceRouter::new(memory.clone(), Arc::clone(&skills)));

    // Voice Configuration & TTS Backend
    let voice_config = talkos_core::config::VoiceConfig::from_env();

    println!("Voice router: up");
    println!("Voice/TTS config: set");
    println!("Coffee for {}: poured.", character_name);
    println!("TTS local: Piper");
    println!("TTS cloud: OpenAI");
    println!(
        "TTS chosen: {}",
        if voice_config.should_use_cloud() {
            "Cloud (OpenAI)"
        } else {
            "Local (Piper)"
        }
    );
    println!("STT local: Whisper");

    // Validate config and show warnings
    let config_warnings = voice_config.validate();
    for warning in &config_warnings {
        log_warn(warning);
    }

    // Initialize Local TTS Backend (Piper - always available)
    // Use repo-root-based absolute paths so shell can run from any directory
    #[cfg(target_os = "windows")]
    let piper_exe = repo_root().join("models/piper/piper.exe");
    #[cfg(not(target_os = "windows"))]
    let piper_exe = repo_root().join("models/piper/piper");
    let piper_model = repo_root().join("models/piper/en_US-lessac-low.onnx");
    let piper_backend =
        Arc::new(PiperTtsBackend::new(&piper_exe, &piper_model)) as Arc<dyn TtsBackend>;

    // Initialize Cloud TTS Backend (OpenAI - conditional)
    let cloud_backend: Option<Arc<dyn talkos_core::core::tts::TtsBackend>> =
        if let Some(api_key) = &voice_config.openai_api_key {
            if !voice_config.privacy_never_send_to_cloud {
                Some(Arc::new(OpenAiTtsBackend::new(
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
    let tts = Arc::new(VoiceRouter::new(voice_config, piper_backend, cloud_backend));

    // Initialize the router (initializes both backends)
    match tts.initialize() {
        Ok(()) => {
            // Initialization successful, no output needed
        }
        Err(e) => {
            log_error(&format!("Voice router initialization failed: {}", e));
            log_warn("TTS may not function correctly");
        }
    }

    // Create SpeechController for non-blocking TTS
    let speech = Arc::new(SpeechController::new(Arc::clone(&tts)));

    // Voice Pipeline (Blue Snowball: 48kHz stereo)
    let audio_config = CpalConfig {
        sample_rate: 48000,
        channels: 2,
        frame_size: 1440,
    };
    let audio_backend =
        CpalAudioBackend::new(audio_config).expect("Failed to initialize microphone");

    // Initialize Whisper STT backend
    let whisper_backend = WhisperSTTBackend::with_defaults();
    whisper_backend.initialize().unwrap_or_else(|e| {
        let model_path = repo_root().join("models/whisper/ggml-base.en.bin");
        panic!(
            "Failed to initialize Whisper (check {}): {:?}",
            model_path.display(),
            e
        );
    });

    let speech_pipeline = SpeechPipeline::new(audio_backend, whisper_backend);

    // LLM Client (Ollama)
    let active_model = memory
        .get_value("llm.active_model")
        .unwrap_or(None)
        .unwrap_or_else(|| "gemma3:12b".to_string());

    let llm_client = Arc::new(OllamaClient::new(&active_model));

    // IPC Bus
    let mut bus = IpcBus::new();

    let mut request_counter: u64 = 1;
    let conversation_id = "conv-shell-1".to_string();

    println!("LLM Local: {}", active_model);
    println!();
    println!("TalkOS Shell, Listo.");
    println!();
    println!("{} is here.", character_name);

    // Show boot greeting
    if let Some(character) = character_registry.get(&character_settings.active_character) {
        if let Some(greeting) = character.boot_greeting() {
            println!();
            println!("{}", greeting);
        }
    }
    println!();

    // Initialize capture infrastructure (ST-0801.5)
    let runtime_log = RuntimeLogCapture::new();
    let history_capture = HistoryCapture::new();

    // Search Results Cache (for open/show/explain)
    struct LastSearchCache {
        query: String,
        results: Vec<SearchResult>,
    }
    let mut last_search_cache: Option<LastSearchCache> = None;

    // REPL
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

        // Capture history (ST-0801.5) - immediately after trimming, before any command handling
        if let Some(ref history) = history_capture {
            let timestamp_utc_ms = chrono::Utc::now().timestamp_millis();
            history.append_command(timestamp_utc_ms, trimmed);
        }

        // Log input received (ST-0801.5)
        if let Some(ref runtime) = runtime_log {
            runtime.log_input_received(trimmed);
        }

        if trimmed.eq_ignore_ascii_case("exit") || trimmed.eq_ignore_ascii_case("quit") {
            log_info("Exiting TalkOS Shell.");
            break;
        }

        // Shell Commands
        if trimmed.starts_with('/') {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            let cmd = parts[0].to_lowercase();

            // Conversation History Commands
            if cmd == "/history" {
                let info = conversation_history.get_info();

                println!();
                println!("=== Conversation History ===");
                println!("Messages: {}", info.message_count);
                println!(
                    "Tokens: {} / {} ({}% used)",
                    info.token_count, info.max_tokens, info.usage_percent
                );

                if info.needs_pruning {
                    println!("⚠️  WARNING: Approaching token limit! Will prune on next message.");
                }

                if let Some(ref prune) = info.last_prune {
                    println!();
                    println!("Last Prune:");
                    println!(
                        "  Messages: {} → {}",
                        prune.messages_before, prune.messages_after
                    );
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
                        println!(
                            "  [{}] {} {} ({} tokens): {}",
                            i + 1,
                            tier_badge,
                            if msg.role == "user" {
                                "User"
                            } else {
                                "Assistant"
                            },
                            tokens,
                            if msg.content.len() > 60 {
                                format!("{}...", &msg.content[..60])
                            } else {
                                msg.content.clone()
                            }
                        );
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
                println!(
                    "[NOTE] Database history preserved. Use /new to start a fresh conversation."
                );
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
                println!(
                    "Status: {}",
                    if info.needs_pruning {
                        "⚠️  WILL PRUNE"
                    } else {
                        "✓ OK"
                    }
                );

                // Visual progress bar
                let bar_width = 40;
                let filled = (info.usage_percent * bar_width) / 100;
                let empty = bar_width.saturating_sub(filled);
                println!("Progress: [{}{}]", "█".repeat(filled), "░".repeat(empty));
                println!("===================");
                println!();
                continue;
            }

            // Conversation Management Commands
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
                                println!(
                                    "  [{}] {} ({}) - {} messages",
                                    conv.id, title, status, conv.message_count
                                );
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

            if cmd == "/shutup" {
                speech.stop();
                println!("Will stop after current speech (queued speech cleared).");
                continue;
            }

            if cmd == "/nuke" {
                println!();
                println!("What would you like to delete?");
                println!("  1. Conversations and settings (memory.db)");
                println!("  2. Search index (semantic_search.sqlite)");
                println!("  3. Full reset (both databases)");
                println!();
                print!("Enter your choice (1/2/3): ");
                std::io::stdout().flush().unwrap();

                let mut choice = String::new();
                std::io::stdin().read_line(&mut choice).unwrap();

                let delete_memory;
                let delete_search;

                match choice.trim() {
                    "1" => {
                        delete_memory = true;
                        delete_search = false;
                        println!();
                        println!("WARNING: This will permanently delete all conversations, settings, and saved information.");
                    }
                    "2" => {
                        delete_memory = false;
                        delete_search = true;
                        println!();
                        println!("WARNING: This will permanently delete the search index.");
                    }
                    "3" => {
                        delete_memory = true;
                        delete_search = true;
                        println!();
                        println!("WARNING: This will permanently delete all TalkOS data.");
                        println!(
                            "    All conversations, settings, and the search index will be lost."
                        );
                    }
                    _ => {
                        println!("[ERROR] Invalid choice. Cancelled.");
                        println!();
                        continue;
                    }
                }

                println!();
                print!("Type 'yes' to confirm: ");
                std::io::stdout().flush().unwrap();

                let mut confirmation = String::new();
                std::io::stdin().read_line(&mut confirmation).unwrap();

                if confirmation.trim().to_lowercase() == "yes" {
                    let mut deleted_any = false;
                    let mut needs_restart = false;

                    if delete_memory {
                        // Get the path to memory.db
                        let memory_db_path = match dirs::data_dir() {
                            Some(base_dir) => base_dir.join("talkos").join("memory.db"),
                            None => {
                                eprintln!("[ERROR] Could not determine data directory");
                                continue;
                            }
                        };

                        // Delete memory.db
                        if memory_db_path.exists() {
                            match std::fs::remove_file(&memory_db_path) {
                                Ok(_) => {
                                    println!(
                                        "[INFO] Successfully deleted memory.db at {:?}",
                                        memory_db_path
                                    );
                                    deleted_any = true;
                                    needs_restart = true;
                                }
                                Err(e) => eprintln!("[ERROR] Failed to delete memory.db: {}", e),
                            }
                        } else {
                            println!("[INFO] memory.db does not exist at {:?}", memory_db_path);
                        }
                    }

                    if delete_search {
                        // Get the path to semantic_search.sqlite
                        let search_db_path = repo_root()
                            .join(".talkos")
                            .join("semantic_index")
                            .join("semantic_search.sqlite");

                        // Delete semantic_search.sqlite
                        if search_db_path.exists() {
                            match std::fs::remove_file(&search_db_path) {
                                Ok(_) => {
                                    println!("[INFO] Successfully deleted semantic_search.sqlite at {:?}", search_db_path);
                                    deleted_any = true;
                                }
                                Err(e) => eprintln!(
                                    "[ERROR] Failed to delete semantic_search.sqlite: {}",
                                    e
                                ),
                            }
                        } else {
                            println!(
                                "[INFO] semantic_search.sqlite does not exist at {:?}",
                                search_db_path
                            );
                        }
                    }

                    if deleted_any {
                        println!();
                        if needs_restart {
                            println!("[INFO] Please restart TalkOS Shell to start fresh.");
                        }
                        if delete_search {
                            println!("[INFO] Run '/index' to rebuild the code search index.");
                        }
                        println!();
                        if needs_restart {
                            std::process::exit(0);
                        }
                    }
                } else {
                    println!("[INFO] Nuke cancelled.");
                }
                println!();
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
                                        log_info(&format!(
                                            "Started new conversation #{}",
                                            conversation_id_db
                                        ));
                                    }
                                    Err(e) => eprintln!(
                                        "[ERROR] Failed to create new conversation: {}",
                                        e
                                    ),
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

            // Conversation Branching Commands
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
                                    log_warn(&format!("Could not load forked conversation: {}", e));
                                    ConversationHistory::new()
                                }
                            };

                        log_info(&format!("Forked to new conversation #{}", new_id));
                        println!("[INFO] You can continue from this point in a new direction.");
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
                                let status = if branch.is_active {
                                    "ACTIVE"
                                } else {
                                    "inactive"
                                };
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
                                indent,
                                marker,
                                branch.conversation.id,
                                name,
                                branch.conversation.message_count
                            );

                            if !branch.children.is_empty() {
                                println!("{}  └─ {} branch(es)", indent, branch.children.len());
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

            // Character Commands
            if cmd == "/character" {
                if parts.len() == 1 {
                    // Show current character
                    if let Some(character) =
                        character_registry.get(&character_settings.active_character)
                    {
                        println!();
                        println!("=== Current Character ===");
                        println!("Name: {}", character.name());
                        println!("ID: {}", character.id());
                        println!("Description: {}", character.description());
                        println!();
                        println!("Settings:");
                        println!(
                            "  Humor: {}/5",
                            character_settings.effective_humor(&*character)
                        );
                        println!(
                            "  Verbosity: {}/5",
                            character_settings.effective_verbosity(&*character)
                        );
                        println!(
                            "  Directness: {}/5",
                            character_settings.effective_directness(&*character)
                        );
                        println!(
                            "  Energy: {}/5",
                            character_settings.effective_energy(&*character)
                        );
                        println!(
                            "  Proactivity: {}/5",
                            character_settings.effective_proactivity(&*character)
                        );
                        println!();
                        println!("Modes:");
                        println!(
                            "  No Jokes: {}",
                            if character_settings.no_jokes {
                                "ON"
                            } else {
                                "OFF"
                            }
                        );
                        println!(
                            "  Serious Mode: {}",
                            if character_settings.serious_mode {
                                "ON"
                            } else {
                                "OFF"
                            }
                        );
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
                        println!(
                            "[INFO] No jokes mode: {}",
                            if new_state { "ON" } else { "OFF" }
                        );
                    }
                    Err(e) => println!("[ERROR] Failed to toggle no jokes mode: {}", e),
                }
                continue;
            }

            if cmd == "/serious" {
                match memory.toggle_serious_mode() {
                    Ok(new_state) => {
                        character_settings.serious_mode = new_state;
                        println!(
                            "[INFO] Serious mode: {}",
                            if new_state { "ON" } else { "OFF" }
                        );
                    }
                    Err(e) => println!("[ERROR] Failed to toggle serious mode: {}", e),
                }
                continue;
            }

            // Skill Commands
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

                // Log skill start (ST-0801.5)
                if let Some(ref runtime) = runtime_log {
                    runtime.log_skill_start(&skill_id);
                }

                let result = router.execute_skill(&skill_id, args);

                // Log skill end (ST-0801.5)
                if let Some(ref runtime) = runtime_log {
                    let status = if result.success { "ok" } else { "err" };
                    runtime.log_skill_end(&skill_id, status);
                }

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
                speak_if_present(&*speech, &result.speech_text);
                continue;
            }

            // Semantic Search Commands
            if trimmed.starts_with("/search") {
                // ST-0601: Parse query with optional scope filter
                let parsed = match parse_search_command(trimmed) {
                    Ok(q) => q,
                    Err(msg) => {
                        println!("Invalid search query: {}", msg);
                        println!("Syntax: /search [source:][in:workspace:]path:prefix \"query\"");
                        println!("Sources: code, docs, logs, history (default: code+docs)");
                        continue;
                    }
                };

                // ST-0401: Send semantic search request via IPC with locked defaults
                request_counter += 1;
                let search_request_id = format!("search-{}", request_counter);

                // ST-0601, ST-0602, ST-0603: Use parsed sources or default to Code + Docs, use parsed workspace and path_prefix
                let defaulted_scope = parsed.sources.is_none();
                let sources = parsed
                    .sources
                    .unwrap_or_else(|| vec![SearchSource::Code, SearchSource::Docs]);
                let scope = SearchScope {
                    sources: Some(sources.clone()),
                    workspace: parsed.workspace.clone(),
                    path_prefix: parsed.path_prefix.clone(),
                    min_time_utc_ms: parsed.min_time_utc_ms,
                    max_time_utc_ms: None,
                };

                // Log workspace and path scope for debugging
                if let Some(ref ws) = parsed.workspace {
                    log_debug(&format!("Search workspace: {}", ws));
                }
                if let Some(ref pp) = parsed.path_prefix {
                    log_debug(&format!("Search path_prefix: {}", pp));
                }

                // Surface scope and query to the user
                let source_labels: Vec<&str> = sources
                    .iter()
                    .map(|s| match s {
                        SearchSource::Code => "Code",
                        SearchSource::Docs => "Docs",
                        SearchSource::Logs => "Logs",
                        SearchSource::History => "History",
                    })
                    .collect();
                if defaulted_scope {
                    log_debug("Defaulting search scope to Code + Docs");
                }
                // ST-0602, ST-0603: Include workspace and path in search message when present
                let scope_str = match (&parsed.workspace, &parsed.path_prefix) {
                    (Some(ws), Some(pp)) => {
                        format!(
                            "Searching [{}] in {} under {} for \"{}\"...",
                            source_labels.join(" + "),
                            ws,
                            pp,
                            parsed.query
                        )
                    }
                    (Some(ws), None) => {
                        format!(
                            "Searching [{}] in {} for \"{}\"...",
                            source_labels.join(" + "),
                            ws,
                            parsed.query
                        )
                    }
                    (None, Some(pp)) => {
                        format!(
                            "Searching [{}] under {} for \"{}\"...",
                            source_labels.join(" + "),
                            pp,
                            parsed.query
                        )
                    }
                    (None, None) => {
                        format!(
                            "Searching [{}] for \"{}\"...",
                            source_labels.join(" + "),
                            parsed.query
                        )
                    }
                };
                println!("{}", scope_str);

                // ST-0401 defaults: top_k = 5, min_score = 0.0
                let options = SearchOptions {
                    top_k: 5,
                    min_score: Some(0.0),
                };

                let search_msg = ShellToCoreMessage::SemanticSearchRequest {
                    request_id: search_request_id.clone(),
                    conversation_id: conversation_id.clone(),
                    query: parsed.query.clone(),
                    scope,
                    options,
                    meta: Some(IpcMeta {
                        timestamp_utc: None,
                        source: Some("shell".into()),
                        input_mode: Some("text".into()),
                        device: None,
                        locale: None,
                    }),
                };

                let wrapped = IpcMessage::ShellToCore(search_msg);
                log_debug(&format!(
                    "Shell -> Core: SemanticSearchRequest for \"{}\" with sources {:?}",
                    parsed.query, sources
                ));

                let response = bus.process_ipc_message(wrapped, &router);

                match response {
                    IpcMessage::CoreToShell(CoreToShellMessage::SemanticSearchResults {
                        results,
                        ..
                    }) => {
                        // ST-0501: Update cache after successful response (including 0 results)
                        last_search_cache = Some(LastSearchCache {
                            query: parsed.query.clone(),
                            results: results.clone(),
                        });

                        // ST-0401: Empty results message
                        if results.is_empty() {
                            println!("0 results (run /index to build the search index)");
                        } else {
                            // ST-0402: Display ranked results cleanly
                            print!("{}", render_search_results(&results));
                        }
                    }
                    IpcMessage::CoreToShell(CoreToShellMessage::Error { message, .. }) => {
                        log_error(&format!("Search failed: {}", message));
                        // ST-0501: Do not update cache on IPC failure/timeouts
                    }
                    _ => {
                        log_error("Unexpected response from Core for semantic search");
                        // ST-0501: Do not update cache on unexpected responses
                    }
                }
                continue;
            }

            // Index Commands
            // ST-0802: Support /index logs command
            if cmd == "/index"
                || (trimmed.starts_with("/index ")
                    && parts.len() == 2
                    && (parts[1] == "build"
                        || parts[1] == "rebuild"
                        || parts[1] == "logs"
                        || parts[1] == "history"))
            {
                // ST-0403, ST-0802, ST-0803: Send semantic index request via IPC
                request_counter += 1;
                let index_request_id = format!("index-{}", request_counter);

                // Determine target (ST-0802, ST-0803)
                let target = if parts.len() == 2 {
                    match parts[1] {
                        "logs" => Some("logs".to_string()),
                        "history" => Some("history".to_string()),
                        _ => None, // Index all (current behavior)
                    }
                } else {
                    None // Index all (current behavior)
                };

                match target.as_deref() {
                    Some("logs") => println!("Indexing logs..."),
                    Some("history") => println!("Indexing history..."),
                    _ => println!("Indexing..."),
                }

                let index_msg = ShellToCoreMessage::SemanticIndexRequest {
                    request_id: index_request_id.clone(),
                    conversation_id: conversation_id.clone(),
                    target,
                    meta: Some(IpcMeta {
                        timestamp_utc: None,
                        source: Some("shell".into()),
                        input_mode: Some("text".into()),
                        device: None,
                        locale: None,
                    }),
                };

                let wrapped = IpcMessage::ShellToCore(index_msg);
                log_debug(&format!(
                    "Shell -> Core: SemanticIndexRequest for request_id={}",
                    index_request_id
                ));

                let response = bus.process_ipc_message(wrapped, &router);

                match response {
                    IpcMessage::CoreToShell(CoreToShellMessage::SemanticIndexResults {
                        request_id: resp_request_id,
                        status,
                        files_indexed,
                        chunks_written,
                        vectors_written,
                        duration_ms,
                        ..
                    }) => {
                        assert_eq!(resp_request_id, index_request_id); // Sanity check

                        match status {
                            IndexStatus::Ok => {
                                // ST-0403: Print compact summary
                                println!(
                                    "Index complete: files={} chunks={} vectors={} time={}ms",
                                    files_indexed, chunks_written, vectors_written, duration_ms
                                );
                            }
                            IndexStatus::Err(error_msg) => {
                                // ST-0403: Print error
                                println!("Index failed: {}", error_msg);
                            }
                        }
                    }
                    IpcMessage::CoreToShell(CoreToShellMessage::Error { message, .. }) => {
                        log_error(&format!("Index failed: {}", message));
                    }
                    _ => {
                        log_error("Unexpected response from Core for semantic index");
                    }
                }
                continue;
            }

            // Legacy /index status/stats subcommands (kept for backward compatibility)
            if cmd == "/index" && parts.len() > 1 && (parts[1] == "status" || parts[1] == "stats") {
                use talkos_core::core::semantic_search::database;

                match database::open_database() {
                    Ok(conn) => {
                        match (
                            database::count_chunks(&conn),
                            database::count_vectors(&conn),
                        ) {
                            (Ok(chunks), Ok(vectors)) => {
                                println!();
                                println!("=== Index Statistics ===");
                                println!("Chunks: {}", chunks);
                                println!("Vectors: {}", vectors);
                                println!("========================");
                                println!();
                            }
                            _ => {
                                log_error("Failed to read index statistics");
                            }
                        }
                    }
                    Err(_) => {
                        println!("No semantic index found. Run /index to build it.");
                        println!();
                    }
                }
                continue;
            }

            if cmd == "/index_stats" {
                use talkos_core::core::semantic_search::database;

                match database::open_database() {
                    Ok(conn) => {
                        match (
                            database::count_chunks(&conn),
                            database::count_vectors(&conn),
                        ) {
                            (Ok(chunks), Ok(vectors)) => {
                                println!();
                                println!("=== Index Statistics ===");
                                println!("Chunks: {}", chunks);
                                println!("Vectors: {}", vectors);
                                println!("========================");
                                println!();
                            }
                            _ => {
                                log_error("Failed to read index statistics");
                            }
                        }
                    }
                    Err(e) => {
                        log_error(&format!("Failed to open index: {}", e));
                    }
                }
                continue;
            }

            // Model Selection Command
            let trimmed_lower = trimmed.to_lowercase();

            if cmd == "/model" || cmd == "/models" || cmd == "/llm" || trimmed_lower == "model" {
                // Show current active model
                let current_model = memory
                    .get_value("llm.active_model")
                    .unwrap_or(None)
                    .unwrap_or_else(|| "gemma3:12b".to_string());

                println!("\nCurrent active model: {}", current_model);
                println!("Fetching available models from Ollama...");

                // Try to fetch models from Ollama
                let models = match llm_client.list_models() {
                    Ok(m) => m,
                    Err(_) => {
                        // Try to start Ollama
                        println!("Ollama not responding. Attempting to start...");
                        let _ = std::process::Command::new("ollama").arg("serve").spawn();

                        std::thread::sleep(std::time::Duration::from_secs(2));

                        // Retry
                        match llm_client.list_models() {
                            Ok(m) => m,
                            Err(e) => {
                                eprintln!("\nError: Could not connect to Ollama.");
                                eprintln!("Details: {}", e);
                                eprintln!("\nTry running: ollama serve");
                                continue;
                            }
                        }
                    }
                };

                if models.is_empty() {
                    println!("\nNo models found in Ollama.");
                    println!("Download a model first: ollama pull gemma3:12b");
                    continue;
                }

                // Sort with current model first
                let mut sorted_models = models.clone();
                sorted_models.sort_by(|a, b| {
                    if a == &current_model {
                        std::cmp::Ordering::Less
                    } else if b == &current_model {
                        std::cmp::Ordering::Greater
                    } else {
                        a.cmp(b)
                    }
                });

                // Show numbered list
                println!("\nAvailable Models:");
                for (i, model) in sorted_models.iter().enumerate() {
                    let current_marker = if model == &current_model {
                        " [current]"
                    } else {
                        ""
                    };
                    println!("  {}. {}{}", i + 1, model, current_marker);
                }

                // Get user selection
                print!("\nSelect (1-{}) or 'q' to cancel: ", models.len());
                std::io::stdout().flush().unwrap();

                let mut choice = String::new();
                std::io::stdin().read_line(&mut choice).unwrap();
                let choice = choice.trim();

                if choice == "q" || choice.is_empty() {
                    println!("Cancelled.");
                    continue;
                }

                // Parse and validate selection
                if let Ok(idx) = choice.parse::<usize>() {
                    if idx > 0 && idx <= sorted_models.len() {
                        let selected = sorted_models[idx - 1].clone();

                        // Save to KV store
                        memory
                            .set("llm.active_model", &selected)
                            .expect("Failed to save model selection");

                        println!("\n✓ Saved: {}", selected);
                        println!("Takes effect on restart.");

                        // Ask if user wants to restart now
                        print!("\nRestart now? (y/n): ");
                        std::io::stdout().flush().unwrap();

                        let mut restart_choice = String::new();
                        std::io::stdin().read_line(&mut restart_choice).unwrap();

                        if restart_choice.trim().to_lowercase() == "y" {
                            println!("Restarting shell...\n");

                            // Use exec to replace current process with run.sh
                            // This avoids stdin conflicts
                            use std::os::unix::process::CommandExt;
                            let err = std::process::Command::new("./run.sh").exec();

                            // exec only returns if it fails
                            eprintln!("Failed to restart: {}", err);
                            std::process::exit(1);
                        }
                    } else {
                        println!("Invalid selection.");
                    }
                } else {
                    println!("Invalid input.");
                }

                continue;
            }

            // Voice Commands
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
                                let speech_clone = Arc::clone(&speech);
                                let voice_history = Arc::new(Mutex::new(ConversationHistory::new()));
                                let character_registry_clone = Arc::clone(&character_registry);
                                let character_settings_clone = character_settings.clone();
                                let history_capture_clone = history_capture.clone();
                                let runtime_log_clone = runtime_log.clone();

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

                                            // Capture history for voice command (ST-0801.5)
                                            if let Some(ref history) = history_capture_clone {
                                                let timestamp_utc_ms = chrono::Utc::now().timestamp_millis();
                                                history.append_command(timestamp_utc_ms, &command_text);
                                            }

                                            // Log input received for voice command (ST-0801.5)
                                            if let Some(ref runtime) = runtime_log_clone {
                                                runtime.log_input_received(&command_text);
                                            }

                                            voice_history.lock().unwrap().add_user_message(command_text.clone());
                                            let decision = router_clone.route_text(&command_text);

                                            // Log route decision for voice command (ST-0801.5)
                                            if let Some(ref runtime) = runtime_log_clone {
                                                let decision_type = match &decision {
                                                    RouteDecision::SkillCall(_) => "shell_cmd",
                                                    RouteDecision::CanonResponse(_) => "other",
                                                    RouteDecision::InferenceCall(_) => "other",
                                                    RouteDecision::Unclear { .. } => "other",
                                                };
                                                runtime.log_route_decision(decision_type);
                                            }

                                            match decision {
                                                RouteDecision::CanonResponse(canon) => {
                                                    println!("[VOICE] Canon: {:?} -> {}\n", canon.source, canon.answer);

                                                    // Add canon answer to voice history
                                                    voice_history.lock().unwrap().add_assistant_message(canon.answer.clone());

                                                    // TTS: Speak the canon answer in voice mode
                                                    speech_clone.speak(canon.answer.clone());
                                                }
                                                RouteDecision::SkillCall(skill) => {
                                                    // Log skill start (ST-0801.5)
                                                    if let Some(ref runtime) = runtime_log_clone {
                                                        runtime.log_skill_start(&skill.skill_id);
                                                    }

                                                    let result = router_clone.execute_skill(&skill.skill_id, skill.args);

                                                    // Log skill end (ST-0801.5)
                                                    if let Some(ref runtime) = runtime_log_clone {
                                                        let status = if result.success { "ok" } else { "err" };
                                                        runtime.log_skill_end(&skill.skill_id, status);
                                                    }

                                                    println!("[VOICE] Skill: {} -> {}", skill.skill_id, result.message);
                                                    println!("[VOICE] Result: {}\n", result.data);

                                                    // Add to voice history
                                                    if let Some(speech) = &result.speech_text {
                                                        voice_history.lock().unwrap().add_assistant_message(speech.clone());
                                                    }

                                                    // TTS: Speak the result in voice mode
                                                    speak_if_present(&*speech_clone, &result.speech_text);
                                                }
                                                RouteDecision::InferenceCall(inf) => {
                                                    println!("[VOICE] Calling LLM with conversation context...");
                                                    let history_snapshot = voice_history.lock().unwrap().clone();
                                                    let request = build_llm_chat_request(
                                                        "voice-req",
                                                        "voice-conv",
                                                        &inf.prompt,
                                                        &history_snapshot,
                                                        &character_registry_clone,
                                                        &character_settings_clone,
                                                    );
                                                    log_debug(&format!(
                                                        "LLM call: mode=chat, model={:?}, request_id={}, conversation_id={}, message_count={}",
                                                        request.model,
                                                        request.request_id,
                                                        request.conversation_id,
                                                        request.messages.as_ref().map(|m| m.len()).unwrap_or(0)
                                                    ));
                                                    match llm_client_clone.generate(request) {
                                                        Ok(response) => {
                                                            println!("[VOICE] LLM Response: {}\n", response.text);
                                                            voice_history.lock().unwrap().add_assistant_message(response.text.clone());

                                                            // TTS: Speak LLM response in voice mode
                                                            speech_clone.speak(response.text.clone());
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
                _ => log_warn("Unknown command. Try '/search', '/index', '/skill list', '/voice on', '/history', '/tokens', '/conversations', '/new', '/nuke', '/fork', '/load', '/branches', '/tree', '/clear', or '/shutup'."),
            }

            continue;
        }

        // Plain Text Commands (search result actions: open/show/explain N)
        let parts_plain: Vec<&str> = trimmed.split_whitespace().collect();
        if parts_plain.len() == 2 {
            let cmd_word = parts_plain[0].to_lowercase();
            let arg = parts_plain[1];

            if cmd_word == "open" || cmd_word == "show" || cmd_word == "explain" {
                // ST-0501: Only intercept when argument parses as an integer
                match arg.parse::<usize>() {
                    Ok(n) => {
                        // ST-0501: No-cache must take precedence - check cache FIRST
                        let cache = match &last_search_cache {
                            Some(c) => c,
                            None => {
                                println!("No cached search. Run /search with your query");
                                continue;
                            }
                        };

                        // Compute valid range string
                        let max = cache.results.len();
                        let valid_range_str = if max == 0 {
                            "none".to_string()
                        } else {
                            format!("1-{}", max)
                        };

                        // ST-0501: Validate N (after cache check)
                        if n == 0 {
                            println!(
                                "Invalid result number: 0. Valid range: {}.",
                                valid_range_str
                            );
                            continue;
                        }

                        if n > max {
                            println!(
                                "Invalid result number: {}. Valid range: {}.",
                                n, valid_range_str
                            );
                            continue;
                        }

                        // Valid N: convert to 0-based index and proceed
                        let idx = n - 1;
                        let result = &cache.results[idx];

                        // Use repository-relative path directly (shell runs from repo root)
                        let file_path = result.path.clone();

                        // Execute the command
                        match cmd_word.as_str() {
                            "open" => {
                                // ST-0590: open must output absolute paths
                                match resolve_repo_path(result.workspace.as_deref(), &result.path) {
                                    Ok(abs_path) => {
                                        let abs_path_str = abs_path.display().to_string();
                                        println!();
                                        println!(
                                            "VS Code: code -g {}:{}",
                                            abs_path_str, result.start_line
                                        );
                                        println!(
                                            "Nano:    nano +{} {}",
                                            result.start_line, abs_path_str
                                        );
                                        println!();
                                    }
                                    Err(e) => {
                                        log_error(&format!("Invalid path: {}", e));
                                    }
                                }
                            }
                            "show" => match show_expanded_snippet(result) {
                                Ok(expanded) => {
                                    println!();
                                    println!(
                                        "--- {}:{}-{} ---",
                                        file_path, result.start_line, result.end_line
                                    );
                                    println!("{}", expanded);
                                    println!("--- end ---");
                                    println!();
                                }
                                Err(e) => {
                                    log_error(&format!("Failed to read file: {}", e));
                                }
                            },
                            "explain" => {
                                // One-off LLM call (not added to conversation history)
                                match explain_snippet(result, &*llm_client) {
                                    Ok(explanation) => {
                                        println!();
                                        println!(
                                            "=== Explanation for {}:{} ===",
                                            file_path, result.start_line
                                        );
                                        println!();
                                        println!("{}", explanation);
                                        println!();
                                        println!("=================================");
                                        println!();
                                    }
                                    Err(e) => {
                                        log_error(&format!(
                                            "LLM unavailable. Try again or check backend. ({})",
                                            e
                                        ));
                                    }
                                }
                            }
                            _ => unreachable!(),
                        }
                        continue;
                    }
                    Err(_) => {
                        // Non-numeric argument - fall through to normal routing
                        // (e.g., "open notepad" should not be intercepted)
                    }
                }
            }
        }

        // Normal user text -> Core routing
        let request_id = format!("req-{}", request_counter);
        request_counter += 1;

        log_debug(&format!(
            "Preparing user text '{}' (request_id={})",
            trimmed, request_id
        ));

        // Add user message to conversation history (in-memory) with smart pruning
        conversation_history
            .add_user_message_with_llm(trimmed.to_string(), Some(&*llm_client as &dyn LlmClient));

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
                // Log route decision (ST-0801.5)
                let decision_type = match &decision {
                    RouteDecision::SkillCall(_) => "shell_cmd",
                    RouteDecision::CanonResponse(_) => "other",
                    RouteDecision::InferenceCall(_) => "other",
                    RouteDecision::Unclear { .. } => "other",
                };
                if let Some(ref runtime) = runtime_log {
                    runtime.log_route_decision(decision_type);
                }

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
                            Some(&*llm_client as &dyn LlmClient),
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
                        speech.speak(canon.answer.clone());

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
                            conversation_history
                                .prune_to_limit_with_summary(Some(&*llm_client as &dyn LlmClient));
                        }

                        // Build the LlmRequest WITH CONVERSATION HISTORY
                        let llm_request = build_llm_chat_request(
                            &request_id,
                            &conversation_id,
                            &inf.prompt,
                            &conversation_history,
                            &character_registry,
                            &character_settings,
                        );
                        preview_llm_request(&llm_request);

                        log_debug(&format!(
                            "LLM call: mode=chat, model={:?}, request_id={}, conversation_id={}, message_count={}",
                            llm_request.model,
                            llm_request.request_id,
                            llm_request.conversation_id,
                            llm_request.messages.as_ref().map(|m| m.len()).unwrap_or(0)
                        ));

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
                                    Some(&*llm_client as &dyn LlmClient),
                                );

                                // Save assistant message to database
                                if conversation_id_db > 0 {
                                    if let Err(e) = conversation_history.save_message_to_db(
                                        &memory,
                                        conversation_id_db,
                                        "assistant",
                                        &llm_response.text,
                                    ) {
                                        log_warn(&format!(
                                            "Failed to save assistant message to DB: {}",
                                            e
                                        ));
                                    }
                                }

                                // TTS: Speak LLM response
                                speech.speak(llm_response.text.clone());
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

                // Skill Execution with LLM Fallback
                if let RouteDecision::SkillCall(skill) = decision {
                    log_info(&format!("Executing routed skill '{}'...", skill.skill_id));

                    // Log skill start (ST-0801.5)
                    if let Some(ref runtime) = runtime_log {
                        runtime.log_skill_start(&skill.skill_id);
                    }

                    let result = router.execute_skill(&skill.skill_id, skill.args.clone());

                    // Log skill end (ST-0801.5)
                    if let Some(ref runtime) = runtime_log {
                        let status = if result.success { "ok" } else { "err" };
                        runtime.log_skill_end(&skill.skill_id, status);
                    }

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
                            Some(&*llm_client as &dyn LlmClient),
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
                    speak_if_present(&*speech, &result.speech_text);

                    // LLM Fallback if skill failed
                    if !result.success {
                        log_warn(&format!(
                            "Skill '{}' failed to execute. Attempting LLM fallback...",
                            skill.skill_id
                        ));

                        // Ensure we're within token limits before fallback LLM call
                        if conversation_history.needs_pruning() {
                            println!(
                                "[INFO] Pruning conversation history before fallback LLM call..."
                            );
                            conversation_history
                                .prune_to_limit_with_summary(Some(&*llm_client as &dyn LlmClient));
                        }

                        // Build LLM request with the original user input
                        let llm_request = build_llm_chat_request(
                            &request_id,
                            &conversation_id,
                            trimmed,
                            &conversation_history,
                            &character_registry,
                            &character_settings,
                        );
                        preview_llm_request(&llm_request);

                        log_debug(&format!(
                            "LLM call: mode=chat, model={:?}, request_id={}, conversation_id={}, message_count={}",
                            llm_request.model,
                            llm_request.request_id,
                            llm_request.conversation_id,
                            llm_request.messages.as_ref().map(|m| m.len()).unwrap_or(0)
                        ));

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
                                    Some(&*llm_client as &dyn LlmClient),
                                );

                                // Save assistant message to database
                                if conversation_id_db > 0 {
                                    if let Err(e) = conversation_history.save_message_to_db(
                                        &memory,
                                        conversation_id_db,
                                        "assistant",
                                        &llm_response.text,
                                    ) {
                                        log_warn(&format!(
                                            "Failed to save assistant message to DB: {}",
                                            e
                                        ));
                                    }
                                }

                                // TTS: Speak LLM fallback response
                                speech.speak(llm_response.text.clone());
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

// --- Tests ---

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // Test basic token estimation for ConversationHistory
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

    // Test that ConversationHistory correctly counts tokens as messages are added
    #[test]
    fn test_conversation_token_count() {
        let mut history = ConversationHistory::new();
        assert_eq!(history.token_count(), 0);

        history.add_user_message("Hello".to_string());
        assert!(history.token_count() > 0);

        history.add_assistant_message("Hi there!".to_string());
        assert!(history.token_count() > 5);
    }

    // Test that ConversationHistory automatically prunes when token limit is exceeded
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

    // ST-0601: Tests for /search parsing with scopes
    // Test parsing search command with docs: source filter
    #[test]
    fn test_parse_search_docs_only() {
        let parsed = parse_search_command("/search docs:\"tts backend\"").unwrap();
        assert_eq!(parsed.query, "tts backend");
        assert_eq!(parsed.sources, Some(vec![SearchSource::Docs]));
    }

    // Test parsing search command with code: source filter
    #[test]
    fn test_parse_search_code_only() {
        let parsed = parse_search_command("/search code:\"repo_root\"").unwrap();
        assert_eq!(parsed.query, "repo_root");
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
    }

    // Test parsing search command with multiple sources (code+docs:)
    #[test]
    fn test_parse_search_multi_source() {
        let parsed = parse_search_command("/search code+docs:\"search\"").unwrap();
        let sources = parsed.sources.unwrap();
        assert_eq!(sources.len(), 2);
        assert!(sources.contains(&SearchSource::Code));
        assert!(sources.contains(&SearchSource::Docs));
    }

    // Test parsing search command without source filter (defaults to all sources)
    #[test]
    fn test_parse_search_default_scope() {
        let parsed = parse_search_command("/search \"query\"").unwrap();
        assert_eq!(parsed.query, "query");
        assert_eq!(parsed.sources, None);
    }

    // Test that source filter keywords are case-insensitive (DOCS: should work)
    #[test]
    fn test_parse_search_case_insensitive() {
        let parsed = parse_search_command("/search DOCS:\"query\"").unwrap();
        assert_eq!(parsed.sources, Some(vec![SearchSource::Docs]));
    }

    // Test that invalid source names are rejected with an error
    #[test]
    fn test_parse_search_invalid_source() {
        let result = parse_search_command("/search unknown:\"query\"");
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_lowercase()
            .contains("invalid source"));
    }

    // Test that empty queries are rejected (both missing and empty string)
    #[test]
    fn test_parse_search_empty_query() {
        assert!(parse_search_command("/search docs:").is_err());
        assert!(parse_search_command("/search docs:\"\"").is_err());
    }

    // Test that duplicate sources are deduplicated and order is preserved
    #[test]
    fn test_parse_search_dedup_and_order() {
        let parsed = parse_search_command("/search docs+code+docs:\"q\"").unwrap();
        let sources = parsed.sources.unwrap();
        assert_eq!(sources, vec![SearchSource::Docs, SearchSource::Code]);
    }

    // Test that unclosed quotes in search command produce appropriate error
    #[test]
    fn test_parse_search_whitespace_and_unclosed_quote_error() {
        let err = parse_search_command("/search  code + docs :\"q").unwrap_err();
        assert!(err.to_lowercase().contains("quote"));
    }

    // ST-0602: Tests for workspace scoping
    // Test parsing search command with workspace filter (in:workspace)
    #[test]
    fn test_parse_search_workspace_only() {
        let parsed = parse_search_command("/search in:talkos-core \"query\"").unwrap();
        assert_eq!(parsed.query, "query");
        assert_eq!(parsed.sources, None); // defaults to Code+Docs
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
    }

    // Test parsing search command with workspace: alternative syntax
    #[test]
    fn test_parse_search_workspace_alternative_syntax() {
        let parsed = parse_search_command("/search workspace:talkos-shell \"query\"").unwrap();
        assert_eq!(parsed.workspace, Some("talkos-shell".to_string()));
    }

    // Test parsing search command with both source and workspace filters
    #[test]
    fn test_parse_search_source_and_workspace() {
        let parsed = parse_search_command("/search code:in:talkos-core \"query\"").unwrap();
        assert_eq!(parsed.query, "query");
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
    }

    // Test parsing search command with multiple sources and workspace filter
    #[test]
    fn test_parse_search_multi_source_and_workspace() {
        let parsed = parse_search_command("/search code+docs:in:talkos-core \"query\"").unwrap();
        assert_eq!(parsed.sources.as_ref().unwrap().len(), 2);
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
    }

    #[test]
    fn test_parse_search_workspace_before_source_not_supported() {
        // Phase 1: Order-dependent only (sources:in:workspace)
        let result = parse_search_command("/search in:talkos-shell code:\"query\"");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("wrong order") || err.contains("malformed"));
    }

    // Test that workspace names are case-sensitive (preserved as-is)
    #[test]
    fn test_parse_search_workspace_case_sensitive() {
        let parsed = parse_search_command("/search in:TALKOS-CORE \"query\"").unwrap();
        assert_eq!(parsed.workspace, Some("TALKOS-CORE".to_string())); // Literal
    }

    #[test]
    fn test_parse_search_workspace_with_hyphen() {
        let parsed = parse_search_command("/search in:talkos-core \"query\"").unwrap();
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
    }

    // Test that empty workspace name is rejected
    #[test]
    fn test_parse_search_workspace_empty() {
        let result = parse_search_command("/search in: \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("workspace name required"));
    }

    #[test]
    fn test_parse_search_workspace_invalid_slash() {
        let result = parse_search_command("/search in:talkos/core \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("invalid workspace"));
    }

    // Test that workspace names with parent directory (..) are rejected
    #[test]
    fn test_parse_search_workspace_invalid_parent() {
        let result = parse_search_command("/search in:.. \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("invalid workspace"));
    }

    #[test]
    fn test_parse_search_workspace_duplicate_same_keyword() {
        let result = parse_search_command("/search in:ws1 in:ws2 \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("duplicate workspace"));
    }

    // Test that duplicate workspace filters with different keywords are rejected
    #[test]
    fn test_parse_search_workspace_duplicate_different_keywords() {
        // Test both "in:" and "workspace:" forms reject duplicates
        let result = parse_search_command("/search workspace:ws1 in:ws2 \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("duplicate workspace"));
    }

    #[test]
    fn test_parse_search_workspace_unquoted_query() {
        let parsed = parse_search_command("/search in:talkos-core query").unwrap();
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
        assert_eq!(parsed.query, "query");
    }

    // Test backward compatibility: search without workspace filter still works
    #[test]
    fn test_parse_search_backward_compatible_no_workspace() {
        let parsed = parse_search_command("/search \"query\"").unwrap();
        assert_eq!(parsed.workspace, None);
        assert_eq!(parsed.query, "query");
    }

    #[test]
    fn test_parse_search_workspace_with_code_source() {
        let parsed = parse_search_command("/search code:workspace:talkos-shell \"main\"").unwrap();
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
        assert_eq!(parsed.workspace, Some("talkos-shell".to_string()));
        assert_eq!(parsed.query, "main");
    }

    // ST-0603: Tests for path prefix scoping
    // Test parsing search command with path: filter only
    #[test]
    fn test_parse_search_path_only() {
        let parsed = parse_search_command("/search path:src/core \"query\"").unwrap();
        assert_eq!(parsed.query, "query");
        assert_eq!(parsed.sources, None); // defaults to Code+Docs
        assert_eq!(parsed.workspace, None);
        assert_eq!(parsed.path_prefix, Some("src/core".to_string()));
    }

    #[test]
    fn test_parse_search_source_and_path() {
        let parsed = parse_search_command("/search code:path:src/core \"query\"").unwrap();
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
        assert_eq!(parsed.path_prefix, Some("src/core".to_string()));
    }

    // Test parsing search command with both workspace and path filters
    #[test]
    fn test_parse_search_workspace_and_path() {
        let parsed = parse_search_command("/search in:talkos-core path:src \"query\"").unwrap();
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
        assert_eq!(parsed.path_prefix, Some("src".to_string()));
    }

    #[test]
    fn test_parse_search_all_three_filters() {
        let parsed =
            parse_search_command("/search code:in:talkos-core path:src/core/tts \"query\"")
                .unwrap();
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
        assert_eq!(parsed.workspace, Some("talkos-core".to_string()));
        assert_eq!(parsed.path_prefix, Some("src/core/tts".to_string()));
    }

    // Test that path:./ prefix is normalized to remove leading ./
    #[test]
    fn test_parse_search_path_normalization_dot_slash() {
        let parsed = parse_search_command("/search path:./src/core \"query\"").unwrap();
        assert_eq!(parsed.path_prefix, Some("src/core".to_string()));
    }

    #[test]
    fn test_parse_search_path_normalization_leading_slash() {
        let parsed = parse_search_command("/search path:/src/core \"query\"").unwrap();
        assert_eq!(parsed.path_prefix, Some("src/core".to_string()));
    }

    // Test that backslashes in path are normalized to forward slashes
    #[test]
    fn test_parse_search_path_normalization_backslash() {
        let parsed = parse_search_command("/search path:src\\core \"query\"").unwrap();
        assert_eq!(parsed.path_prefix, Some("src/core".to_string()));
    }

    #[test]
    fn test_parse_search_path_with_trailing_slash() {
        let parsed = parse_search_command("/search path:src/core/ \"query\"").unwrap();
        assert_eq!(parsed.path_prefix, Some("src/core/".to_string())); // Keep trailing slash (backend adds / if needed)
    }

    // Test that empty path prefix is rejected
    #[test]
    fn test_parse_search_path_empty() {
        let result = parse_search_command("/search path: \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("path prefix required"));
    }

    #[test]
    fn test_parse_search_path_empty_after_normalization() {
        // path:/ or path:./ should error after normalization
        let result = parse_search_command("/search path:/ \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("path prefix required"));

        let result = parse_search_command("/search path:./ \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("path prefix required"));
    }

    // Test that paths with empty segments (//) are rejected
    #[test]
    fn test_parse_search_path_empty_segments() {
        let result = parse_search_command("/search path:/// \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("empty segments"));
    }

    #[test]
    fn test_parse_search_path_invalid_parent() {
        let result = parse_search_command("/search path:.. \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains(".."));
    }

    // Test that path with parent directory (..) in the middle is rejected
    #[test]
    fn test_parse_search_path_invalid_parent_in_middle() {
        let result = parse_search_command("/search path:src/../core \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains(".."));
    }

    #[test]
    fn test_parse_search_path_before_workspace_not_supported() {
        // Phase 1: Order-dependent only
        let result = parse_search_command("/search path:src in:talkos-core \"query\"");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("wrong order") || err.contains("malformed"));
    }

    // Test that path before source filter is rejected (order-dependent in Phase 1)
    #[test]
    fn test_parse_search_path_before_source_not_supported() {
        let result = parse_search_command("/search path:src code:\"query\"");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("wrong order") || err.contains("malformed"));
    }

    #[test]
    fn test_parse_search_path_duplicate() {
        let result = parse_search_command("/search path:src path:docs \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("duplicate path"));
    }

    // Test that duplicate path filters with mixed forms are rejected
    #[test]
    fn test_parse_search_path_duplicate_mixed_forms() {
        // Test duplicate path with mixed forms: code:path:src path:docs
        let result = parse_search_command("/search code:path:src path:docs \"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("duplicate path"));
    }

    #[test]
    fn test_parse_search_path_in_quoted_query() {
        // "path:" inside quoted query should be treated as query text, not a modifier
        let parsed = parse_search_command("/search path:src \"contains path: in text\"").unwrap();
        assert_eq!(parsed.path_prefix, Some("src".to_string()));
        assert_eq!(parsed.query, "contains path: in text");
    }

    // Test that unquoted queries with colons are rejected (existing behavior)
    #[test]
    fn test_parse_search_unquoted_query_with_colon_rejected() {
        // Unquoted queries with : should be rejected (existing behavior)
        let result = parse_search_command("/search unquoted:query");
        assert!(result.is_err());
        // Error message should mention quotes or malformed syntax
    }

    // Test backward compatibility: search without path filter still works
    #[test]
    fn test_parse_search_backward_compatible_no_path() {
        let parsed = parse_search_command("/search \"query\"").unwrap();
        assert_eq!(parsed.path_prefix, None);
    }

    // Test that ConversationHistory preserves recent messages when pruning
    #[test]
    fn test_preserve_recent_messages() {
        let config = ConversationConfig {
            max_context_tokens: 200,
            min_recent_pairs: 3,
            max_summary_tier: 3,
        };
        let min_recent_pairs = config.min_recent_pairs;
        let mut history = ConversationHistory::with_config(config);

        // Add many messages
        for i in 0..15 {
            history.add_user_message(format!("Message {}", i));
            history.add_assistant_message(format!("Response {}", i));
        }

        let msg_count = history.len();

        // Should keep at least min_recent_pairs * 2 messages
        assert!(msg_count >= min_recent_pairs * 2);

        // Last messages should be the most recent ones
        let last_user_msg = &history.messages[history.messages.len() - 2].content;
        assert!(last_user_msg.contains("Message 14"));
    }

    #[test]
    fn test_search_result_formatting() {
        // ST-0102 DoD: Create a fake SearchResult and verify it can be formatted
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Create fake SearchResult with required fields
        let fake_result = SearchResult {
            source: SearchSource::Code,
            path: "talkos-core/src/core/tts/router.rs".to_string(),
            workspace: Some("talkos-core".to_string()),
            start_line: 40,
            end_line: 120,
            score: 0.78,
            snippet: "TTS router selects backend based on config...".to_string(),
        };

        // Convert to LocalSearchResult (as the formatter expects)
        let local_result = LocalSearchResult {
            file_path: fake_result.path.clone(),
            start_line: fake_result.start_line as usize,
            end_line: fake_result.end_line as usize,
            snippet: fake_result.snippet.clone(),
            relevance: fake_result.score,
            search_time_ms: 0,
        };

        // Format using the same logic as the shell
        let mut output = Vec::new();
        writeln!(
            output,
            "[1] {}:{}",
            local_result.file_path, local_result.start_line
        )
        .unwrap();
        writeln!(output, "    {}", local_result.snippet).unwrap();
        writeln!(output, "    Relevance: {:.2}", local_result.relevance).unwrap();

        let formatted = String::from_utf8(output).unwrap();

        // Verify output is readable and contains required fields
        assert!(formatted.contains("talkos-core/src/core/tts/router.rs"));
        assert!(formatted.contains("40")); // start_line
        assert!(formatted.contains("TTS router selects backend based on config"));
        assert!(formatted.contains("0.78")); // score

        // Verify ST-0002 actions are supported:
        // - open uses path + start_line
        assert_eq!(local_result.file_path, "talkos-core/src/core/tts/router.rs");
        assert_eq!(local_result.start_line, 40);

        // - show uses path + start/end
        assert_eq!(local_result.end_line, 120);

        // - explain uses snippet
        assert!(!local_result.snippet.is_empty());
        assert!(local_result.snippet.contains("TTS router"));
    }

    // ST-0402: Tests for render_search_results
    // Test that render_search_results formats results with correct header, numbering, line ranges, and scores
    #[test]
    fn test_render_search_results_format() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Create 2 fake results
        let results = vec![
            SearchResult {
                source: SearchSource::Code,
                path: "src/main.rs".to_string(),
                workspace: None,
                start_line: 10,
                end_line: 20,
                score: 0.123,
                snippet: "fn main() {".to_string(),
            },
            SearchResult {
                source: SearchSource::Docs,
                path: "docs/readme.md".to_string(),
                workspace: None,
                start_line: 5,
                end_line: 15,
                score: 0.456,
                snippet: "This is documentation".to_string(),
            },
        ];

        let output = render_search_results(&results);

        // Assert output contains:
        // - Header with count
        assert!(output.contains("2 results:"));

        // - 1) and 2)
        assert!(output.contains("1)"));
        assert!(output.contains("2)"));

        // - L10-20 (line range format)
        assert!(output.contains("L10-20"));
        assert!(output.contains("L5-15"));

        // - Score with 3 decimals
        assert!(output.contains("0.123"));
        assert!(output.contains("0.456"));
    }

    // Test that render_search_results converts multi-line snippets to single line
    #[test]
    fn test_render_search_results_snippet_single_line() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Create result with snippet containing \n
        let results = vec![SearchResult {
            source: SearchSource::Code,
            path: "src/test.rs".to_string(),
            workspace: None,
            start_line: 1,
            end_line: 3,
            score: 0.789,
            snippet: "line1\nline2\nline3".to_string(),
        }];

        let output = render_search_results(&results);

        // Assert rendered output has the snippet with no newline
        assert!(output.contains("line1 line2 line3"));
        assert!(!output.contains("line1\nline2"));
    }

    #[test]
    fn test_render_search_results_workspace_prefix() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Create result with workspace set
        let results = vec![SearchResult {
            source: SearchSource::Code,
            path: "src/main.rs".to_string(),
            workspace: Some("talkos-core".to_string()),
            start_line: 1,
            end_line: 10,
            score: 0.999,
            snippet: "test snippet".to_string(),
        }];

        let output = render_search_results(&results);

        // Assert output contains workspace/path
        assert!(output.contains("talkos-core/src/main.rs"));
    }

    // Test that render_search_results shows "(no snippet)" for empty snippets
    #[test]
    fn test_render_search_results_empty_snippet() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Create result with empty snippet
        let results = vec![SearchResult {
            source: SearchSource::Code,
            path: "src/test.rs".to_string(),
            workspace: None,
            start_line: 1,
            end_line: 5,
            score: 0.500,
            snippet: "".to_string(),
        }];

        let output = render_search_results(&results);

        // Assert output contains "(no snippet)"
        assert!(output.contains("(no snippet)"));
    }

    // ST-0402: High-signal tests from user specification
    #[test]
    fn test_basic_formatting_and_numbering() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Build 2 fake SearchResults
        let results = vec![
            SearchResult {
                source: SearchSource::Code,
                path: "src/main.rs".to_string(),
                workspace: Some("talkos-core".to_string()),
                start_line: 10,
                end_line: 20,
                score: 0.74219,
                snippet: "hello".to_string(),
            },
            SearchResult {
                source: SearchSource::Docs,
                path: "docs/readme.md".to_string(),
                workspace: None,
                start_line: 1,
                end_line: 3,
                score: 0.1,
                snippet: "world".to_string(),
            },
        ];

        let output = render_search_results(&results);

        // Assert output contains:
        assert!(output.contains("2 results:"));
        assert!(output.contains("1) [Code] talkos-core/src/main.rs L10-20 0.742 hello"));
        assert!(output.contains("2) [Docs] docs/readme.md L1-3 0.100 world"));
    }

    // Test that snippets are converted to single line and empty snippets show fallback text
    #[test]
    fn test_snippet_single_line_and_empty_fallback() {
        use talkos_core::interprocess_communication::messages::SearchResult;
        use talkos_core::interprocess_communication::messages::SearchSource;

        // Build 2 fake SearchResults
        let results = vec![
            SearchResult {
                source: SearchSource::Code,
                path: "src/test.rs".to_string(),
                workspace: None,
                start_line: 1,
                end_line: 5,
                score: 0.500,
                snippet: "line1\nline2\r\nline3".to_string(),
            },
            SearchResult {
                source: SearchSource::Docs,
                path: "docs/test.md".to_string(),
                workspace: None,
                start_line: 1,
                end_line: 2,
                score: 0.300,
                snippet: "".to_string(),
            },
        ];

        let output = render_search_results(&results);

        // Assert rendered output does not contain \n or \r in snippet text (newline replaced with spaces)
        // The output should contain the full formatted line, so check for the snippet within it
        assert!(
            output.contains("line1 line2 line3"),
            "Output should contain 'line1 line2 line3', got: {}",
            output
        );
        assert!(!output.contains("line1\nline2"));
        assert!(!output.contains("line1\r\nline2"));

        // Assert second row contains (no snippet)
        assert!(output.contains("(no snippet)"));
    }
}
