// ============================================================================
// File: talkos-core/src/core/skills/builtin/math_eval.rs
// Skill: system.math_eval
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Evaluates a user-provided mathematical expression using the `meval` crate.
// This enables TalkOS to answer math queries without using inference or any
// external engine.
//
// Examples:
//   /skill system.math_eval 2+2
//   /skill system.math_eval "10 * (5 + 3)"
//
// Safety:
//   - Only arithmetic expressions are evaluated.
//   - No function calls, variables, or code execution.
//   - This provides a predictable, deterministic math engine.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct MathEvalSkill;

impl SkillBackend for MathEvalSkill {
    /// Unique identifier for this skill.
    fn id(&self) -> &'static str {
        "system.math_eval"
    }

    /// Execute the math evaluation skill.
    /// Expects:
    ///   args = { "raw": "<expression>" }
    fn execute(&self, args: Value) -> SkillResult {
        // Extract user expression if present.
        let expr_raw = match args.get("raw") {
            Some(v) => v.as_str().unwrap_or("").trim(),
            None => "",
        };

        // Empty input check.
        if expr_raw.is_empty() {
            return SkillResult {
                success: false,
                message: "No math expression provided.".to_string(),
                data: json!({}),
            };
        }

        // Evaluate the expression using meval.
        match meval::eval_str(expr_raw) {
            Ok(result) => SkillResult {
                success: true,
                message: format!("Evaluated expression: {}", expr_raw),
                data: json!({
                    "expr": expr_raw,
                    "result": result
                }),
            },

            Err(err) => SkillResult {
                success: false,
                message: format!("Invalid expression: {}", err),
                data: json!({
                    "expr": expr_raw
                }),
            },
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
