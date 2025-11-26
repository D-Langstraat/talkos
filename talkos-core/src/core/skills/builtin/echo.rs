// ============================================================================
// File: talkos-core/src/core/skills/builtin/echo.rs
// Module: Built-in Skill - system.echo
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A simple debugging skill that returns whatever text was passed in. Useful
// during development to validate that routing and argument passing work.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::json;
use serde_json::Value;

pub struct EchoSkill;

impl SkillBackend for EchoSkill {
    fn id(&self) -> &'static str {
        "system.echo"
    }

    fn execute(&self, args: Value) -> SkillResult {
        SkillResult {
            success: true,
            message: "Echo OK".to_string(),
            data: json!({ "args": args }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
