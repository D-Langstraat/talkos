// ============================================================================
// File: talkos-core/src/core/skills/skill.rs
// Module: Core Skill Traits and Result Types
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Defines the interface that every skill of the older TalkOS shell has, and
// the one shape in which all of them answer.
//
//   - SkillBackend: the trait that every skill implements.
//   - SkillResult: what a skill returns, in the same form for all.
//
//   - How it fits in: core/skills/registry.rs keeps the skills by their id
//     and calls execute. The skills themselves are in core/skills/builtin.
//   - Why one shape: whoever calls a skill can print, store or speak the
//     answer without knowing which skill it was.
//   - Limits: a call is synchronous. The caller waits until it is done.
// ============================================================================

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ============================================================================
// Public API: The Trait Every Skill Has
// ============================================================================

/// One thing that TalkOS can do, such as telling the time or doing a sum.
///
/// A skill gets JSON arguments and returns a SkillResult. `Send + Sync` means
/// that several threads may share one skill, which is needed because the
/// registry hands skills out in an Arc.
///
/// A skill must not panic: nothing in the registry catches it. When something
/// goes wrong, return SkillResult::error.
pub trait SkillBackend: Send + Sync {
    /// Returns the unique, fixed identifier, for example "system.help" or
    /// "system.open_app". The registry finds the skill by an id like this.
    fn id(&self) -> &'static str;

    /// Optional hook for work before the first use. The default does nothing.
    ///
    /// STUB: the registry does not call this yet, so a skill can not rely on it.
    fn init(&self) {
        // Nothing to do by default.
    }

    /// Does the work and returns the outcome.
    ///
    /// `args` holds the JSON arguments. Every skill checks them itself, and
    /// answers with an error result when something is missing or wrong.
    fn execute(&self, args: Value) -> SkillResult;
}

// ============================================================================
// Public API: The Answer of a Skill
// ============================================================================

/// What came of a call to a skill.
///
/// It can be written as JSON and read back, so it can also be stored or sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillResult {
    /// True when the skill did what it was asked.
    pub success: bool,
    /// A short summary for a person to read.
    pub message: String,
    /// The details for a program, as JSON. Null when there are none.
    pub data: Value,
    /// What the voice says. None when nothing is meant to be spoken, and then
    /// the field is left out of the JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech_text: Option<String>,
}

impl SkillResult {
    /// Returns a success with a message for people and JSON data. Nothing is
    /// spoken.
    pub fn ok<M: Into<String>>(message: M, data: Value) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data,
            speech_text: None,
        }
    }

    /// Returns a success like `ok`, with a text for the voice as well.
    pub fn ok_with_speech<M: Into<String>, S: Into<String>>(
        message: M,
        data: Value,
        speech: S,
    ) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data,
            speech_text: Some(speech.into()),
        }
    }

    /// Returns a failure with a message and no data. Nothing is spoken.
    pub fn error<M: Into<String>>(message: M) -> Self {
        SkillResult {
            success: false,
            message: message.into(),
            data: Value::Null,
            speech_text: None,
        }
    }

    /// Returns a failure like `error`, with a text for the voice as well.
    pub fn error_with_speech<M: Into<String>, S: Into<String>>(message: M, speech: S) -> Self {
        SkillResult {
            success: false,
            message: message.into(),
            data: Value::Null,
            speech_text: Some(speech.into()),
        }
    }

    /// Returns a success that has only a message, and no data.
    pub fn ok_simple<M: Into<String>>(message: M) -> Self {
        SkillResult {
            success: true,
            message: message.into(),
            data: Value::Null,
            speech_text: None,
        }
    }
}

// END OF FILE
