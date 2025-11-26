// ============================================================================
// File: talkos-core/src/core/skills/builtin/sys_info.rs
// Module: Built-in Skill - system.info
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Returns basic system information (stub for now). Later this will include
// OS name, kernel version, memory usage, and device facts.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::json;
use serde_json::Value;

pub struct SysInfoSkill;

impl SkillBackend for SysInfoSkill {
    fn id(&self) -> &'static str {
        "system.info"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        SkillResult {
            success: true,
            message: "system info stub".to_string(),
            data: json!({
                "os": "TalkOS dev environment",
                "version": "0.1.0",
                "notes": "sys info skill is in stub mode"
            }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
