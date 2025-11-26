// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_calc.rs
// Module: Builtin Skill - system.calc
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Evaluates a mathematical expression and returns its numeric result.
//
// This skill accepts:
//   • args["expr"]  – preferred explicit format
//   • args["raw"]   – fallback used by /skill text interface
//
// Examples:
//   /skill system.calc 2+2
//   /skill system.calc "10 * (5 + 3)"
//
// Safe evaluation only — powered by `meval`, no code execution.
// ============================================================================

use serde_json::{json, Value};
use meval::eval_str;

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct CalcSkill;

impl SkillBackend for CalcSkill {
    fn id(&self) -> &'static str {
        "system.calc"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // -------------------------------------------------------------
        // Extract expression: prefer "expr", fallback to "raw"
        // -------------------------------------------------------------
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

        // -------------------------------------------------------------
        // Attempt numeric evaluation
        // -------------------------------------------------------------
        match eval_str(&expr_raw) {
            Ok(result) => SkillResult::ok(
                format!("Result: {}", result),
                json!({
                    "expr": expr_raw,
                    "result": result
                }),
            ),

            Err(err) => SkillResult::error(format!(
                "Invalid expression: {}",
                err
            )),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
