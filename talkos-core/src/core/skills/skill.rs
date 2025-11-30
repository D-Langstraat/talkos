// ============================================================================
// File: talkos-core/src/core/skills/skill.rs
// Module: Core Skill Traits + Result Types (v3)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines the core interfaces and data structures used by all TalkOS skills.
//
// Provides:
//   • SkillBackend    - trait implemented by every skill
//   • SkillResult     - unified structured response
//
// Design goals:
//   • deterministic
//   • stable
//   • safe (panic-isolated at registry layer)
//   • predictable JSON structure
//   • beginner-friendly for contributors
//
// Every builtin skill and all future skills must use these interfaces.
// ============================================================================

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ----------------------------------------------------------------------------
// SkillBackend Trait
// ----------------------------------------------------------------------------
// A SkillBackend represents a single unit of capability.
//
// Skills receive structured JSON arguments and return a SkillResult.
// No async, no panics, no I/O at this layer.
//
// The SkillRegistry performs:
//   • panic catch_unwind
//   • lookup
//   • initialization hook calls
//
// Skills remain pure, synchronous, and predictable.
// ----------------------------------------------------------------------------

pub trait SkillBackend: Send + Sync {
    /// Unique, static identifier such as:
    ///   "system.help"
    ///   "user.weather"
    ///   "system.open_app"
    fn id(&self) -> &'static str;

    /// Optional initialization hook.
    ///
    /// Called once when the SkillRegistry is initialized.
    /// Must not panic. Default implementation does nothing.
    fn init(&self) {
        // Default no-op
    }

    /// Execute the skill with structured JSON arguments.
    ///
    /// This function must never panic (but the registry will guard against it
    /// using catch_unwind for defensive stability).
    fn execute(&self, args: Value) -> SkillResult;
}

// ----------------------------------------------------------------------------
// SkillResult
// ----------------------------------------------------------------------------
// A standardized structure representing the outcome of a skill call.
//
// Fields:
//   success -> whether the skill completed successfully
//   message -> human-readable summary
//   data    -> structured payload (JSON object or null)
//
// This consistent shape makes skills easy to inspect, debug, serialize,
// and pass between layers inside TalkOS.
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillResult {
    pub success: bool,
    pub message: String,
    pub data: Value,
}

// ----------------------------------------------------------------------------
// SkillResult Helpers
// ----------------------------------------------------------------------------
// These helper constructors avoid boilerplate and create consistent,
// Protocol-C-safe results across all skills.
// ----------------------------------------------------------------------------

impl SkillResult {
    /// Create a success result with human-readable message and JSON data.
    pub fn ok<M: Into<String>>(message: M, data: Value) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data,
        }
    }

    /// Create an error result with a message and null data.
    pub fn error<M: Into<String>>(message: M) -> Self {
        SkillResult {
            success: false,
            message: message.into(),
            data: Value::Null,
        }
    }

    /// Convenience: success without any data payload.
    pub fn ok_simple<M: Into<String>>(message: M) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data: Value::Null,
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
