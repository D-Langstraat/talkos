// ============================================================================
// File: talkos-core/src/core/skills/skill.rs
// Module: Core Skill Traits + Result Types
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines the core interfaces and data structures used by all TalkOS skills.
//
//   • SkillBackend: every skill implements this trait
//   • SkillResult : standardized return structure for all skill executions
//
// Every builtin skill and every future dynamic skill must use these types.
// ============================================================================

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ----------------------------------------------------------------------------
// SkillBackend Trait
// ----------------------------------------------------------------------------
// A skill is a small unit of capability, such as:
//
//   system.echo        -> echo text
//   system.help        -> list all skills
//   system.calc        -> evaluate math
//
// Each skill receives structured JSON input and returns a SkillResult.
// ----------------------------------------------------------------------------

pub trait SkillBackend: Send + Sync {
    /// Unique identifier for the skill, e.g. "system.echo".
    fn id(&self) -> &'static str;

    /// Execute the skill with JSON arguments.
    fn execute(&self, args: Value) -> SkillResult;
}

// ----------------------------------------------------------------------------
// SkillResult Struct
// ----------------------------------------------------------------------------
// Encapsulates the outcome of a skill call.
//
// Fields:
//   success  -> true or false
//   message  -> human-readable summary
//   data     -> optional structured JSON payload
//
// Helper constructors `ok()` and `error()` make it easy to return consistent
// results across all skills.
// ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillResult {
    pub success: bool,
    pub message: String,
    pub data: Value,
}

// ----------------------------------------------------------------------------
// SkillResult Helpers (Protocol C)
// ----------------------------------------------------------------------------
// These convenience constructors reduce boilerplate and produce clean,
// predictable results in every skill.
// ----------------------------------------------------------------------------

impl SkillResult {
    /// Create a success result with message + JSON payload.
    pub fn ok<M: Into<String>>(message: M, data: Value) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data,
        }
    }

    /// Create an error result with message and null payload.
    pub fn error<M: Into<String>>(message: M) -> Self {
        SkillResult {
            success: false,
            message: message.into(),
            data: Value::Null,
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
