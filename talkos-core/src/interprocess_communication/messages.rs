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
