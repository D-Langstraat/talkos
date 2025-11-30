// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_calc.rs
// Module: Built-in Skill - system.calc (v3)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Evaluates a mathematical expression using the meval crate.
//
// Accepted arguments:
//   * args["expr"]  : preferred canonical format
//   * args["raw"]   : fallback used by router or /skill interface
//
// Safety:
//   * No function calls
//   * No variables
//   * No code execution
//   * Deterministic evaluation only
//
// This provides a stable math engine for TalkOS without depending on
// inference or external services.
// ============================================================================

use serde_json::{json, Value};
use meval::eval_str;

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// CalcSkill
// ----------------------------------------------------------------------------

pub struct CalcSkill;

impl SkillBackend for CalcSkill {
    fn id(&self) -> &'static str {
        "system.calc"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // Extract mathematical expression.
        // Try explicit "expr", then fallback to "raw".
        let expr_raw = args
            .get("expr")
            .and_then(|v| v.as_str())
            .or_else(|| args.get("raw").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();

        if expr_raw.is_empty() {
            return SkillResult::error("No expression provided.");
        }

        // Evaluate safely.
        match eval_str(&expr_raw) {
            Ok(result) => {
                let data = json!({
                    "expr": expr_raw,
                    "result": result
                });
                SkillResult::ok("Math expression evaluated.", data)
            }

            Err(err) => {
                let msg = format!("Invalid expression: {}", err);
                SkillResult::error(msg)
            }
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
