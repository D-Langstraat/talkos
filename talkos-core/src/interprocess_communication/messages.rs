// ============================================================================
// File: talkos-core/src/interprocess_communication/messages.rs
// Module: IPC Message Types
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The messages that go between the parts of the older TalkOS:
//
//   - ShellToCoreMessage: what the shell asks for.
//   - CoreToShellMessage: what the core answers.
//   - CoreToSkillsMessage and SkillsToCoreMessage: for skills in Python.
//     STUB: no code sends these yet.
//   - IpcMessage: one type around all four.
//
//   - Why types and not free JSON: a message that lacks something does not
//     even build. Free JSON is only used where the content differs from skill
//     to skill.
//   - How it fits in: bus.rs answers the messages. The types for searching
//     are also used directly by core/semantic_search.
//   - Limits: some messages exist without a sender, because they were made
//     for later. The docs below say which.
// ============================================================================

use serde::{Deserialize, Serialize};

use crate::core::inference_router::RouteDecision;

// ============================================================================
// Public API: Shared Types
// ============================================================================

/// The identifier of a conversation. Any text will do.
pub type ConversationId = String;

/// The identifier of one request. The shell chooses it, and the answer carries
/// the same one, so that the two can be matched.
pub type RequestId = String;

/// Optional facts about a message, such as when it was sent and how the input
/// arrived.
///
/// Every field may be missing, so a sender only gives what it knows.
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

/// How important an event is.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

/// How the shell should show a text. The core only says what it means, and the
/// shell decides how that looks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DisplayKind {
    /// Plain text output in the shell.
    Text,

    /// A notification-style UX surface.
    Notification,

    /// Debug console / dev output.
    Debug,
}

/// What can be asked of the memory, which keeps values by a key and a list of
/// events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MemoryOp {
    /// Get the value of a key.
    GetKey { key: String },
    /// Store a value under a key.
    SetKey { key: String, value: String },
    /// Forget a key.
    DeleteKey { key: String },
    /// Forget all keys. The events stay.
    ClearKv,
    /// Get the newest events, at most this many.
    RecentEvents { limit: usize },
}

/// How far a model is with an answer.
///
/// STUB: meant for answers that come piece by piece. No code sends it yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InferenceStatus {
    Started,
    Chunk { text: String },
    Completed { final_text: String },
    Failed { message: String },
}

// ============================================================================
// Public API: Types for Searching
// ============================================================================

/// Where a search result comes from.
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
    /// Returns the name of the source as it stands in the database.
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

    /// Returns the source for a name from the database. It undoes `db_str`. An
    /// unknown name gives an error text.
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

/// Where to search. A field that is None leaves nothing out.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchScope {
    /// Filter by source types (e.g., only Code, or Code + Docs).
    /// None or empty = search all sources.
    pub sources: Option<Vec<SearchSource>>,

    /// Optional workspace identifier.
    /// None = search all workspaces.
    pub workspace: Option<String>,

    /// Optional path prefix filter (e.g., "talkos-core/").
    /// None = no path filtering.
    pub path_prefix: Option<String>,

    /// Optional minimum time filter (UTC epoch milliseconds).
    /// Only applies to logs, history and chats. Code/Docs are unaffected.
    /// None = no time filtering.
    pub min_time_utc_ms: Option<i64>,

    /// Optional maximum time filter (UTC epoch milliseconds).
    /// STUB: nothing reads this yet.
    /// None = no time filtering.
    pub max_time_utc_ms: Option<i64>,
}

/// How many results to return, and how good they have to be.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchOptions {
    /// Maximum number of results to return (default: 10).
    pub top_k: usize,

    /// Optional minimum relevance score threshold (0.0-1.0).
    /// None = no score filtering.
    pub min_score: Option<f32>,
}

impl Default for SearchOptions {
    /// Returns the usual options: at most 10 results, however weak they are.
    fn default() -> Self {
        Self {
            top_k: 10,
            min_score: None,
        }
    }
}

/// One place that fits a search: a piece of a file, a log, the history or a
/// chat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Where it comes from.
    pub source: SearchSource,

    /// File path relative to repository root (for Code/Docs).
    /// For the other sources, this may be a synthetic identifier.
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

// ============================================================================
// Public API: Shell and Core
// ============================================================================

/// What the shell asks of the core. Each variant is one kind of request, and
/// most carry the number of the request and of the conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ShellToCoreMessage {
    /// A raw user input event from the shell.
    UserText {
        request_id: RequestId,
        conversation_id: ConversationId,
        text: String,

        /// Optional metadata (speech vs typed, device, locale, timestamps).
        meta: Option<IpcMeta>,

        /// Free-form extra data, passed on to the router.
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

    /// Shell requests a reset. Today this forgets all keys of the memory,
    /// whatever conversation is named.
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
    /// STUB: the core answers with an error.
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
        /// What to index: "logs", "history", or "chat" for past
        /// conversations. None means everything.
        target: Option<String>,
        meta: Option<IpcMeta>,
    },
}

/// What the core answers.
///
/// The core sends RouteResult, LogEvent, MemoryResponse, Error,
/// SemanticSearchResults and SemanticIndexResults. The other variants are a
/// STUB: they have a form, and no code sends them yet.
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

        /// The value of the key. None when there is none, when it could not be
        /// read, and for requests that ask for no value.
        value: Option<String>,

        /// The events as JSON, for a RecentEvents request.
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

// ============================================================================
// Integration Points: Skills in Python
// ============================================================================

/// What the core asks of the skills in Python.
///
/// STUB: no code sends these yet. The skills in core/skills are called
/// directly.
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

    /// Ask if the skills are still running.
    Ping {
        request_id: RequestId,
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },
}

/// What the skills in Python answer.
///
/// STUB: no code sends these yet, and the bus refuses them.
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

    /// The answer to Ping.
    Pong {
        request_id: RequestId,
        conversation_id: ConversationId,
        meta: Option<IpcMeta>,
    },
}

// ============================================================================
// Public API: The Envelope
// ============================================================================

/// Any message, whatever its direction. The bus takes and returns only this
/// type, and sees from the variant who speaks to whom.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum IpcMessage {
    ShellToCore(ShellToCoreMessage),
    CoreToShell(CoreToShellMessage),
    CoreToSkills(CoreToSkillsMessage),
    SkillsToCore(SkillsToCoreMessage),
}

// END OF FILE
