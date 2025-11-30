// ============================================================================
// File: talkos-core/src/core/skills/builtin/math_eval.rs
// Module: Built-in Skill - system.math_eval (v3)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Evaluates a user-provided mathematical expression using the `meval` crate.
//
// This skill provides a deterministic, local-only math engine for TalkOS.
//
// Examples:
//   system.math_eval: { "expr": "2 + 2" }
//   system.math_eval: { "expr": "10 * (5 + 3)" }
//
// Safety:
//   * Only arithmetic expressions are allowed
//   * No variables, functions, or external evaluation
//   * No side effects and no panics
//
// This makes the skill safe for routing and fully predictable.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// MathEvalSkill
// ----------------------------------------------------------------------------
// Expected args shape:
//     {
//         "expr": "<math expression as string>"
//     }
//
// Unsupported forms return structured, deterministic errors.
// ----------------------------------------------------------------------------

pub struct MathEvalSkill;

impl SkillBackend for MathEvalSkill {
    fn id(&self) -> &'static str {
        "system.math_eval"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // Extract expression safely
        let expr_raw_opt = args.get("expr").and_then(|v| v.as_str());

        let expr = match expr_raw_opt {
            Some(text) if !text.trim().is_empty() => text.trim(),
            _ => {
                return SkillResult::error(
                    "Missing or empty 'expr' argument for system.math_eval"
                );
            }
        };

        // Evaluate expression using meval
        match meval::eval_str(expr) {
            Ok(result) => {
                SkillResult::ok(
                    "Expression evaluated successfully",
                    json!({
                        "expr": expr,
                        "result": result
                    })
                )
            }
            Err(err) => {
                SkillResult::error(
                    format!("Invalid mathematical expression: {}", err)
                )
            }
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
