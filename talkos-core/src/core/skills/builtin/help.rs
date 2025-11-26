// ============================================================================
// File: talkos-core/src/core/skills/builtin/help.rs
// Module: Built-in Skill - system.help
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns a basic help message describing TalkOS skills. This will expand
// over time as more capabilities are added.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::json;
use serde_json::Value;

pub struct HelpSkill;

impl SkillBackend for HelpSkill {
    fn id(&self) -> &'static str {
        "system.help"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        SkillResult {
            success: true,
            message: "TalkOS Help".to_string(),
            data: json!({
                "info": "Available skills include system.help, system.echo, system.open_app, system.info"
            }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
