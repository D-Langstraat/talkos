// -------------------------------------------------------------
// File: talkos-core/src/interprocess_communication/messages.rs
// -------------------------------------------------------------
// TalkOS IPC Message Types (v1.0)
//
// This module defines the structured messages that move between
// TalkOS processes:
//
//   - talkos-shell  -> talkos-core
//   - talkos-core   -> talkos-shell
//   - talkos-core   -> skills runtime (Python)
//   - skills runtime -> talkos-core
//
// v1.0 upgrades included (per project selection):
//   A) Metadata expansion for all messages
//   B) Core -> Shell event channel (Say/Display/Notify/Debug/LogEvent)
//   C) Memory operations via IPC
//   D) Inference status messages (async/streaming ready)
//   E) Session control (Start/End/Reset/ClearMemory)
//   G) Move toward stronger types (IDs, log levels, display kinds, memory ops)
//
// We keep JSON for some flexible payloads (skill args/results),
// but introduce strong enums for stable OS contracts.
// -------------------------------------------------------------

use serde::{Deserialize, Serialize};

use crate::core::inference_router::RouteDecision;

/// A unique identifier for a conversation / session.
///
/// Using a String keeps early prototypes flexible.
/// Later this can become a UUID newtype.
pub type ConversationId = String;

/// A unique identifier for a single request.
///
/// Shell can generate this so Core responses can be matched.
/// Later this can become a UUID newtype.
pub type RequestId = String;

/// Optional metadata carried by IPC messages.
///
/// This is used for future-proofing:
///   - timestamps
///   - source tagging
///   - input mode (voice/text)
///   - device identity
///   - locale
///
/// This metadata is optional so we don't force every caller
/// to build it during early prototyping.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct IpcMeta {
    /// ISO-8601 UTC timestamp string (ex: "2025-11-24T23:03:10Z").
    pub timestamp_utc: Option<String>,

    /// Who emitted the message (ex: "shell", "core", "skills-runtime").
    pub source: Option<String>,

    /// How the user input arrived (ex: "text", "speech").
    pub input_mode: Option<String>,

    /// Optional device name or host identifier.
    pub device: Option<String>,

    /// User locale if known (ex: "en-US").
    pub locale: Option<String>,
}

/// Log levels for system events.
///
/// These are stable OS primitives and should not change often.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// Simple display targets for shell output.
///
/// This lets Core remain UI-agnostic while still expressing intent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DisplayKind {
    /// Plain text output in the shell.
    Text,

    /// A notification-style UX surface.
    Notification,

    /// Debug console / dev output.
    Debug,
}

/// Memory operations that can be requested over IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MemoryOp {
    GetKey { key: String },
    SetKey { key: String, value: String },
    DeleteKey { key: String },
    ClearKv,
    RecentEvents { limit: usize },
}

/// Inference lifecycle messages for async + streaming.
///
/// Not required for v1 routing, but this makes the protocol
/// ready when inference becomes non-blocking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InferenceStatus {
    Started,
    Chunk { text: String },
    Completed { final_text: String },
    Failed { message: String },
}

// -------------------------------------------------------------
// Semantic Search Types (ST-0102)
// -------------------------------------------------------------

/// Source type for semantic search results.
///
/// Future-proof enum to support searching across different data sources.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum SearchSource {
    /// Source code files (.rs, .py, .ts, etc.)
    Code,

    /// Documentation files (.md, .txt, etc.)
    Docs,

    /// System logs and debug output
    Logs,

    /// Commands typed into the shell
    History,

    /// Past conversations, a few messages at a time
    Chat,

    /// Summaries of past conversations
    ChatSummary,
}

impl SearchSource {
    /// Canonical DB string representation (lowercase)
    pub fn db_str(&self) -> &'static str {
        match self {
            SearchSource::Code => "code",
            SearchSource::Docs => "docs",
            SearchSource::Logs => "logs",
            SearchSource::History => "history",
            SearchSource::Chat => "chat",
            SearchSource::ChatSummary => "chat_summary",
        }
    }

    /// Parse from DB string (inverse of db_str)
    pub fn from_db_str(s: &str) -> Result<Self, String> {
        match s {
            "code" => Ok(SearchSource::Code),
            "docs" => Ok(SearchSource::Docs),
            "logs" => Ok(SearchSource::Logs),
            "history" => Ok(SearchSource::History),
            "chat" => Ok(SearchSource::Chat),
            "chat_summary" => Ok(SearchSource::ChatSummary),
            _ => Err(format!("Unknown source: {}", s)),
        }
    }
}

/// Scope configuration for semantic search queries.
///
/// All fields optional - None means "no filter" (search everything).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchScope {
    /// Filter by source types (e.g., only Code, or Code + Docs).
    /// None or empty = search all sources.
    pub sources: Option<Vec<SearchSource>>,

    /// Optional workspace identifier (future: multi-workspace support).
    /// None = search all workspaces.
    pub workspace: Option<String>,

    /// Optional path prefix filter (e.g., "talkos-core/").
    /// None = no path filtering.
    pub path_prefix: Option<String>,

    /// Optional minimum time filter (UTC epoch milliseconds).
    /// Only applies to Logs/History sources. Code/Docs are unaffected.
    /// None = no time filtering.
    pub min_time_utc_ms: Option<i64>,

    /// Optional maximum time filter (UTC epoch milliseconds).
    /// Reserved for future use (unused in M5).
    /// None = no time filtering.
    pub max_time_utc_ms: Option<i64>,
}

/// Options for semantic search behavior.
///
/// Controls ranking and filtering of search results.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchOptions {
    /// Maximum number of results to return (default: 10).
    pub top_k: usize,

    /// Optional minimum relevance score threshold (0.0-1.0).
    /// None = no score filtering.
    pub min_score: Option<f32>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            top_k: 10,
            min_score: None,
        }
    }
}

/// A single search result.
///
/// Represents a matched code snippet, doc section, log entry, or history item.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Source type (Code, Docs, Logs, History).
    /// RECOMMENDED: prevents future API breakage when adding new sources.
    pub source: SearchSource,

    /// File path relative to repository root (for Code/Docs).
    /// For Logs/History, this may be a synthetic identifier.
    pub path: String,

    /// Optional workspace identifier (e.g., "talkos-core").
    /// None = default workspace or global scope.
    pub workspace: Option<String>,

    /// Starting line number (1-indexed).
    pub start_line: u32,

    /// Ending line number (1-indexed).
    pub end_line: u32,

    /// Relevance score (0.0-1.0, higher is better).
    pub score: f32,

    /// The matched code snippet or text excerpt.
    pub snippet: String,
}

/// Messages sent **to** TalkOS Core from the Shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ShellToCoreMessage {
    /// A raw user input event from the shell.
    UserText {
        request_id: RequestId,
        conversation_id: ConversationId,
        text: String,

        /// Optional metadata (speech vs typed, device, locale, timestamps).
        meta: Option<IpcMeta>,

        /// Free-form extra data for future upgrades.
        extra: serde_json::Value,
    },

    /// Shell requests a memory operation.
    MemoryRequest {
        request_id: RequestId,
        conversation_id: ConversationId,
        op: MemoryOp,
        meta: Option<IpcMeta>,
    },

    /// Shell begins a new session explicitly.
    StartSession {
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },

    /// Shell ends a session explicitly.
    EndSession {
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },

    /// Shell requests a reset of short-term context.
    ResetSession {
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },

    /// Shell requests clearing KV memory.
    ClearMemory {
        request_id: RequestId,
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },

    /// Shell is signaling that the user/session is done.
    Shutdown {
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },

    /// Shell requests semantic search over the codebase (ST-0102).
    SemanticSearchRequest {
        request_id: RequestId,
        conversation_id: ConversationId,
        query: String,
        scope: SearchScope,
        options: SearchOptions,
        meta: Option<IpcMeta>,
    },

    /// Request to build or update the semantic search index (ST-0403, ST-0802).
    SemanticIndexRequest {
        request_id: RequestId,
        conversation_id: ConversationId,
        /// Optional target for targeted indexing (ST-0802).
        /// None = index all (current behavior).
        /// Some("logs") = index logs only.
        /// Some("history") = index history only (ST-0803).
        target: Option<String>,
        meta: Option<IpcMeta>,
    },
}

/// Messages sent **from** TalkOS Core back to the Shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CoreToShellMessage {
    /// Core has finished routing and returns its decision.
    RouteResult {
        request_id: RequestId,
        conversation_id: ConversationId,
        decision: RouteDecision,
        meta: Option<IpcMeta>,
    },

    /// Core is requesting clarification from the user.
    AskFollowup {
        request_id: RequestId,
        conversation_id: ConversationId,
        question: String,
        meta: Option<IpcMeta>,
    },

    /// Core is instructing the shell to speak a message.
    Say {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        text: String,
        meta: Option<IpcMeta>,
    },

    /// Core is instructing the shell to display a message/UI element.
    Display {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        kind: DisplayKind,
        text: String,
        meta: Option<IpcMeta>,
    },

    /// System notification / toast-like UX.
    Notify {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        title: String,
        body: String,
        meta: Option<IpcMeta>,
    },

    /// Debug output from Core.
    Debug {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        message: String,
        meta: Option<IpcMeta>,
    },

    /// Structured log event emitted by Core.
    LogEvent {
        level: LogLevel,
        message: String,
        meta: Option<IpcMeta>,
    },

    /// Response to a memory request.
    MemoryResponse {
        request_id: RequestId,
        conversation_id: ConversationId,

        /// Either a value or an explanation of why it is missing.
        value: Option<String>,

        /// For RecentEvents requests, Core can serialize events here.
        events_json: Option<serde_json::Value>,

        meta: Option<IpcMeta>,
    },

    /// Inference lifecycle update (supports streaming later).
    InferenceUpdate {
        request_id: RequestId,
        conversation_id: ConversationId,
        status: InferenceStatus,
        meta: Option<IpcMeta>,
    },

    /// Generic error surfaced from Core.
    Error {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        message: String,
        meta: Option<IpcMeta>,
    },

    /// Response to semantic search request (ST-0102).
    SemanticSearchResults {
        request_id: RequestId,
        conversation_id: ConversationId,
        results: Vec<SearchResult>,
        meta: Option<IpcMeta>,
    },

    /// Results from building or updating the semantic search index (ST-0403).
    SemanticIndexResults {
        request_id: RequestId,
        conversation_id: ConversationId,
        status: IndexStatus,
        files_indexed: usize,
        chunks_written: usize,
        vectors_written: usize,
        duration_ms: u64,
        meta: Option<IpcMeta>,
    },
}

/// Status of an indexing operation (ST-0403).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IndexStatus {
    /// Indexing completed successfully.
    Ok,
    /// Indexing failed with an error message.
    Err(String),
}

/// Messages Core sends to the Python skills runtime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CoreToSkillsMessage {
    /// Ask the skills runtime to run a skill with structured args.
    RunSkill {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        args: serde_json::Value,
        meta: Option<IpcMeta>,
    },

    /// Optional future: ping skills runtime to confirm liveness.
    Ping {
        request_id: RequestId,
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },
}

/// Messages the Python skills runtime sends back to Core.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SkillsToCoreMessage {
    /// Skill finished successfully with a JSON-like result.
    SkillResult {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        result: serde_json::Value,
        meta: Option<IpcMeta>,
    },

    /// Skill failed and provides a readable error.
    SkillError {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        message: String,
        meta: Option<IpcMeta>,
    },

    /// Optional future: response to Ping.
    Pong {
        request_id: RequestId,
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },
}

/// A top-level wrapper for all IPC traffic.
///
/// This gives the IPC bus one type to read/write, while still
/// preserving strong sub-enums for each direction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcMessage {
    ShellToCore(ShellToCoreMessage),
    CoreToShell(CoreToShellMessage),
    CoreToSkills(CoreToSkillsMessage),
    SkillsToCore(SkillsToCoreMessage),
}
