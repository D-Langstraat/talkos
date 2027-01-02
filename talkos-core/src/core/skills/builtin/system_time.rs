// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_time.rs
// Module: Built-in Skill: System Time
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Tells what time it is, on the clock of this computer and in its time zone.
// It needs neither a language model nor the internet.
//
// The data holds the time with the date and the distance to UTC (RFC 3339).
// Spoken is only the time, for example "The time is 07:21 PM".
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use chrono::Local;
use serde_json::{json, Value};

/// The skill that tells the time. It holds no data.
pub struct SystemTimeSkill;

impl SkillBackend for SystemTimeSkill {
    /// Returns the fixed name of this skill. The shell registers it as
    /// "system_time".
    fn id(&self) -> &'static str {
        "system.time"
    }

    /// Returns the time now, as data and as a sentence. The arguments are not
    /// used.
    fn execute(&self, _args: Value) -> SkillResult {
        let local_now = Local::now();

        // %I is the hour from 01 to 12, and %p is AM or PM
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

// END OF FILE
