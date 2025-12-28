// ============================================================================
// File: talkos-core/src/core/skills/builtin/echo.rs
// Module: Built-in Skill - system.echo (v2 - TTS ENABLED)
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
//   * NOW SPEAKS the echoed text via TTS
//
// It is intentionally minimal and always succeeds.
//
// TTS Support:
//   * Extracts text from "text" or "raw" argument
//   * Speaks the text back to the user
//   * Example: /skill echo hello world -> speaks "hello world"
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

// ----------------------------------------------------------------------------
// EchoSkill
// ----------------------------------------------------------------------------
// Behavior:
//   Input:  any JSON payload
//   Output: SkillResult containing the same payload + TTS output
// ----------------------------------------------------------------------------

pub struct EchoSkill;

impl SkillBackend for EchoSkill {
    fn id(&self) -> &'static str {
        "system.echo"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // Extract text to echo from args.
        // Try "text" first (explicit), then "raw" (from router/shell)
        let echo_text = args
            .get("text")
            .and_then(|v| v.as_str())
            .or_else(|| args.get("raw").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();
        
        // If no text provided, return a helpful message
        if echo_text.is_empty() {
            let speech = "No text to echo";
            return SkillResult::ok_with_speech(
                "Echo called with no text",
                json!({ "echo": args }),
                speech.to_string()
            );
        }
        
        // Echo the text back via TTS
        SkillResult::ok_with_speech(
            "Echo successful",
            json!({
                "echo": args,
                "text": echo_text.clone()
            }),
            echo_text
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================