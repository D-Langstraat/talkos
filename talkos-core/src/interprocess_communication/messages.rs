// -------------------------------------------------------------
// ipc/messages.rs
// -------------------------------------------------------------
// TalkOS IPC Message Types (v0.1)
//
// This module defines the structured messages that move between
// TalkOS processes:
//
//   • talkos-shell  → talkos-core
//   • talkos-core   → talkos-shell
//   • talkos-core   → skills runtime (Python)
//   • skills runtime → talkos-core
//
// In v0.1 we keep things simple:
// - Shell sends text requests.
// - Core responds with a routing decision.
// - Everything is JSON-serializable so we can move to real IPC later.
//
// As the project grows, these types become the stable “contract”
// between subsystems, so we keep them small and versionable.
// -------------------------------------------------------------

use serde::{Deserialize, Serialize};

use crate::core::inference_router::RouteDecision;

/// A unique identifier for a conversation / session.
/// Using a String keeps early prototypes flexible.
/// Later this can become a UUID + strong type.
pub type ConversationId = String;

/// A unique identifier for a single request.
/// Shell can generate this so Core responses can be matched.
pub type RequestId = String;

/// Messages sent **to** TalkOS Core.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ShellToCoreMessage {
    /// A raw user input event from the shell.
    /// This is the main entry point for v0.1.
    UserText {
        request_id: RequestId,
        conversation_id: ConversationId,
        text: String,

        /// Optional metadata (mic vs typed, locale, timestamps, etc.).
        meta: serde_json::Value,
    },

    /// Shell is signaling that the user/session is done.
    /// Useful for cleanup later.
    Shutdown {
        conversation_id: ConversationId,
    },
}

/// Messages sent **from** TalkOS Core back to the Shell.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CoreToShellMessage {
    /// Core has finished routing and returns its decision.
    /// Shell will either:
    /// - execute a skill call
    /// - send the prompt to inference
    /// - ask a follow-up question
    RouteResult {
        request_id: RequestId,
        conversation_id: ConversationId,
        decision: RouteDecision,
    },

    /// Generic error surfaced from Core.
    Error {
        request_id: Option<RequestId>,
        conversation_id: Option<ConversationId>,
        message: String,
    },
}

/// Messages Core sends to the Python skills runtime.
///
/// Not used yet, but defining it early makes the contract clear.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CoreToSkillsMessage {
    /// Ask the skills runtime to run a skill with structured args.
    RunSkill {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        args: serde_json::Value,
    },
}

/// Messages the Python skills runtime sends back to Core.
///
/// Also not used yet, but shaped for the future.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SkillsToCoreMessage {
    /// Skill finished successfully with a JSON-like result.
    SkillResult {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        result: serde_json::Value,
    },

    /// Skill failed and provides a readable error.
    SkillError {
        request_id: RequestId,
        conversation_id: ConversationId,
        skill_id: String,
        message: String,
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
