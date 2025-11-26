// ============================================================================
// File: talkos-core/src/core/skills/builtin/uuid.rs
// Skill: system.uuid
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Generates a UUID v4 (random). This is useful for:
//   - request identifiers
//   - conversation IDs
//   - workflow or session tracking
//   - log correlation across subsystems
//
// The skill returns:
//   - "uuid": a freshly generated UUID v4 as a string
//
// This example shows a minimal, deterministic, side-effect-free skill.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};
use uuid::Uuid;

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct UuidSkill;

impl SkillBackend for UuidSkill {
    /// Unique identifier for this skill.
    fn id(&self) -> &'static str {
        "system.uuid"
    }

    /// Execute the skill.
    /// Args are ignored because UUID generation does not require input.
    fn execute(&self, _args: Value) -> SkillResult {
        let id = Uuid::new_v4().to_string();

        // Build a SkillResult manually (SkillResult::ok does not exist).
        SkillResult {
            success: true,
            message: "Generated UUID.".to_string(),
            data: json!({
                "uuid": id
            }),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
