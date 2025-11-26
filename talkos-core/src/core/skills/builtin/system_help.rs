// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_help.rs
// Module: Builtin Skill - system.help (Dynamic Skill List)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a human-readable index of all registered skills in the system.
// Pulls data directly from the SkillRegistry at runtime, ensuring the help
// output always reflects the current environment.
//
// Input:
//   • none
//
// Output:
//   • success: true
//   • message: "Skill index generated."
//   • data: JSON array of skill identifiers
// ============================================================================

use serde_json::{json, Value};

use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct HelpSkill {
    pub registry: std::sync::Arc<SkillRegistry>,
}

impl SkillBackend for HelpSkill {
    fn id(&self) -> &'static str {
        "system.help"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        let skill_ids = self.registry.list_all();

        SkillResult {
            success: true,
            message: "Skill index generated.".to_string(),
            data: json!({
                "skills": skill_ids
            }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
