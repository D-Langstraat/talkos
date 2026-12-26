// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_time.rs
// Module: Built-in Skill - system.time (v3.2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns the current system time in strict ISO 8601 UTC format.
//
// Design goals:
//   * deterministic (no inference)
//   * safe for logging, dashboards, and scripting
//   * clear JSON structure
//   * beginner-friendly implementation
//
// This skill powers questions like "What time is it?" without relying on
// external inference or environment-specific logic.
// ============================================================================

use chrono::Local;
use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct SystemTimeSkill;

impl SkillBackend for SystemTimeSkill {
    fn id(&self) -> &'static str {
        "system.time"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        let local_now = Local::now();

        // Format for speech: "The time is 7:21 PM"
        let speech_text = format!("The time is {}", local_now.format("%I:%M %p"));

        SkillResult::ok_with_speech(
            "System time retrieved.",
            json!({
                "local": local_now.to_rfc3339()
            }),
            speech_text,
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
