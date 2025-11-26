// ============================================================================
// File: talkos-core/src/core/skills/builtin/open_app.rs
// Module: Built-in Skill - system.open_app
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Opens an application on the host system. For now this is a stub that
// returns the app name. Later this will dispatch to a platform-specific
// launcher (Windows/Linux/Mac).
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::json;
use serde_json::Value;

pub struct OpenAppSkill;

impl SkillBackend for OpenAppSkill {
    fn id(&self) -> &'static str {
        "system.open_app"
    }

    fn execute(&self, args: Value) -> SkillResult {
        SkillResult {
            success: true,
            message: "app launch stub".to_string(),
            data: json!({ "app": args }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
