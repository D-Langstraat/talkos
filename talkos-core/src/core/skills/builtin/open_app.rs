// ============================================================================
// File: talkos-core/src/core/skills/builtin/open_app.rs
// Module: Built-in Skill - system.open_app
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a deterministic stub for launching applications. The real launch
// logic (Windows, Linux, macOS) will be added in a later revision of TalkOS.
//
// For now, this skill:
//
//   * Validates argument structure
//   * Ensures "app" is a non-empty string
//   * Logs the request in a predictable JSON payload
//   * Never performs real OS process execution
//
// This keeps the core stable and makes the upgrade path obvious when the
// TalkOS Shell and OS Abstraction Layer are added.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// OpenAppSkill
// ----------------------------------------------------------------------------
// A safe stub that simply echoes back the requested application name.
// ----------------------------------------------------------------------------

pub struct OpenAppSkill;

impl SkillBackend for OpenAppSkill {
    fn id(&self) -> &'static str {
        "system.open_app"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // --------------------------------------------------------------------
        // Validate arguments
        // --------------------------------------------------------------------
        //
        // Expected shape:
        //   {
        //     "app": "notepad"   // any non-empty string
        //   }
        //
        // If validation fails, return a structured error.
        // --------------------------------------------------------------------

        let app_name_opt = args.get("app").and_then(|v| v.as_str());

        let app_name = match app_name_opt {
            Some(v) if !v.trim().is_empty() => v.trim(),
            _ => {
                return SkillResult::error(
                    "Missing or invalid argument: \"app\" must be a non-empty string"
                );
            }
        };

        // --------------------------------------------------------------------
        // Build the stub response
        // --------------------------------------------------------------------
        //
        // No real launching yet. This is a deterministic acknowledgement
        // that semantic routing + argument extraction succeeded.
        // --------------------------------------------------------------------

        SkillResult::ok(
            format!("App launch request accepted for '{}'", app_name),
            json!({
                "app": app_name,
                "launched": false,
                "status": "stub_only",
                "note": "Real application launching will be implemented in a later TalkOS subsystem."
            })
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================