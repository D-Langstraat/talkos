// ============================================================================
// File: talkos-core/src/core/skills/builtin/uuid.rs
// Module: Built-in Skill: UUID
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Makes a new unique id, a UUID of version 4. Such an id is random, so two of
// them are never the same in practice. People use them to name things like a
// request or a session.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};
use uuid::Uuid;

/// The skill that makes unique ids. It holds no data.
pub struct UuidSkill;

impl SkillBackend for UuidSkill {
    /// Returns the fixed name of this skill. The shell registers it as "uuid".
    fn id(&self) -> &'static str {
        "system.uuid"
    }

    /// Returns a new id as text. The arguments are not used, and nothing is
    /// spoken.
    fn execute(&self, _args: Value) -> SkillResult {
        let id = Uuid::new_v4().to_string();

        SkillResult::ok(
            "UUID generated.",
            json!({
                "uuid": id
            }),
        )
    }
}

// END OF FILE
