// ============================================================================
// File: talkos-core/src/core/skills/builtin/echo.rs
// Module: Built-in Skill - system.echo
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A simple debugging skill used throughout TalkOS development.
//
// This skill:
//
//   * Returns the arguments exactly as provided
//   * Provides a deterministic, no-side-effects response
//   * Helps validate that the router, argument extractor, and registry
//     are all functioning correctly
//
// It is intentionally minimal and always succeeds.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// EchoSkill
// ----------------------------------------------------------------------------
// Behavior:
//   Input:  any JSON payload
//   Output: SkillResult containing the same payload
// ----------------------------------------------------------------------------

pub struct EchoSkill;

impl SkillBackend for EchoSkill {
    fn id(&self) -> &'static str {
        "system.echo"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // The echo skill never errors and always returns the input JSON.
        SkillResult::ok(
            "Echo successful",
            json!({
                "echo": args
            })
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
