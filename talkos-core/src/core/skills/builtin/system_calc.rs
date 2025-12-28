// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_calc.rs
// Module: Built-in Skill - system.calc (v4 - TTS ENABLED)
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
// TTS Support:
//   * Provides speech-friendly result text
//   * Example: "2 + 2" -> "The answer is 4"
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
        "calc"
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
                
                // Format result for speech (make it natural)
                let speech_text = format!("The answer is {}", format_number_for_speech(result));
                
                SkillResult::ok_with_speech(
                    "Math expression evaluated.",
                    data,
                    speech_text
                )
            }

            Err(err) => {
                let msg = format!("Invalid expression: {}", err);
                SkillResult::error(msg)
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Helper: Format numbers for speech
// ----------------------------------------------------------------------------
// Makes numbers more natural for TTS:
//   - 4.0 -> "4"
//   - 3.14159 -> "3.14" (rounded to 2 decimals)
//   - Large numbers kept as-is for now
// ----------------------------------------------------------------------------
// Note: Scaffolded for TTS integration, not currently used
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
    formatted.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ============================================================================
// END OF FILE
// ============================================================================