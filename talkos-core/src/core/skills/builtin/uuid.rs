// ============================================================================
// File: talkos-core/src/core/skills/builtin/uuid.rs
// Module: Built-in Skill - system.uuid (v3.2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Generates a UUID v4 (random) using the `uuid` crate.
//
// Typical uses:
//   * request identifiers
//   * conversation/session IDs
//   * workflow correlation
//   * diagnostic labels
//
// Behavior:
//   * No arguments required
//   * Always returns a freshly generated UUID v4 as a string
//   * Pure, deterministic API surface (no panics)
// ============================================================================

use serde_json::{json, Value};
use uuid::Uuid;

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct UuidSkill;

impl SkillBackend for UuidSkill {
    fn id(&self) -> &'static str {
        "system.uuid"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // Generate UUID v4 (random per spec).
        let id = Uuid::new_v4().to_string();

        SkillResult::ok(
            "UUID generated.",
            json!({
                "uuid": id
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
