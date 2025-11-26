// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_time.rs
// Module: Builtin Skill - system.time
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns the current system time in a clean, ISO 8601 string. This allows
// TalkOS to provide "What time is it?" functionality before any AI inference
// is wired in.
//
// This is a simple, deterministic system skill intended as a good example of
// how to expose basic OS information through the skill interface.
// ============================================================================

use chrono::Utc;
use serde_json::json;

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct SystemTimeSkill;

impl SkillBackend for SystemTimeSkill {
    fn id(&self) -> &'static str {
        "system.time"
    }

    fn execute(&self, _args: serde_json::Value) -> SkillResult {
        let now = Utc::now().to_rfc3339();

        SkillResult {
            success: true,
            message: format!("Current time (UTC): {}", now),
            data: json!({ "utc_time": now }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
