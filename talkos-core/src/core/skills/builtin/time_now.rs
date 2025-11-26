// ============================================================================
// File: talkos-core/src/core/skills/builtin/time_now.rs
// Skill: system.time_now
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns the current system time in multiple machine- and human-friendly
// formats. Useful for logging, workflows, time stamping, or user queries.
//
// Formats returned:
//   • utc_rfc3339   - full ISO-8601 UTC
//   • local_rfc3339 - ISO-8601 in local timezone
//   • unix_seconds  - Unix timestamp
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use chrono::Local;
use chrono::Utc;
use serde_json::{json, Value};

pub struct TimeNowSkill;

impl SkillBackend for TimeNowSkill {
    fn id(&self) -> &'static str {
        "system.time_now"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        let now_utc = Utc::now();
        let now_local = Local::now();

        SkillResult {
            success: true,
            message: "Current time fetched.".to_string(),
            data: json!({
                "utc_rfc3339": now_utc.to_rfc3339(),
                "local_rfc3339": now_local.to_rfc3339(),
                "unix_seconds": now_utc.timestamp()
            }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
