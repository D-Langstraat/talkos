// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_calc.rs
// Module: Built-in Skill: Calculator
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works out a mathematical expression with the meval crate, and speaks the
// result. It needs neither a language model nor the internet.
//
//   - The expression is read from the argument "expr", or else from "raw",
//     which is what the router and the shell send.
//   - What it can read: numbers, the usual signs and brackets, the functions
//     that meval knows, like sqrt, and the constants pi and e. There are no
//     other variables, and nothing is run as code.
//   - Example: "2 + 2" speaks "The answer is 4".
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use meval::eval_str;
use serde_json::{json, Value};

/// The skill that calculates. It holds no data.
pub struct CalcSkill;

impl SkillBackend for CalcSkill {
    /// Returns the fixed name of this skill.
    fn id(&self) -> &'static str {
        "calc"
    }

    /// Returns the expression with its result, and speaks the result. An empty
    /// expression, or one that meval can not read, gives an error.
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

                // Format result for speech (make it natural)
                let speech_text = format!("The answer is {}", format_number_for_speech(result));

                SkillResult::ok_with_speech("Math expression evaluated.", data, speech_text)
            }

            Err(err) => {
                let msg = format!("Invalid expression: {}", err);
                SkillResult::error(msg)
            }
        }
    }
}

/// Returns a number the way one would say it: 4.0 becomes "4", and 3.14159
/// becomes "3.14". It has at most two places after the point, and large numbers
/// stay as they are.
#[allow(dead_code)]
fn format_number_for_speech(num: f64) -> String {
    // Check if it's a whole number
    if num.fract() == 0.0 {
        return format!("{:.0}", num);
    }

    // Round to 2 decimal places for speech clarity
    let rounded = (num * 100.0).round() / 100.0;

    // Remove unnecessary trailing zeros
    let formatted = format!("{:.2}", rounded);
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

// END OF FILE
