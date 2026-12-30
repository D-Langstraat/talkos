// ============================================================================
// File: talkos-core/src/core/skills/builtin/echo.rs
// Module: Built-in Skill: Echo
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Gives back what it is given, as data and as spoken text. It is there for
// testing: if an echo comes back right, then the router, the reading of the
// arguments and the registry all work.
//
//   - It always succeeds and changes nothing.
//   - The text is read from the argument "text", or else from "raw", which is
//     what the router and the shell send.
//   - Example: /skill echo hello world speaks "hello world".
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

/// The skill that repeats its input. It holds no data.
pub struct EchoSkill;

impl SkillBackend for EchoSkill {
    /// Returns the fixed name of this skill. The shell registers it under the
    /// shorter name "echo".
    fn id(&self) -> &'static str {
        "system.echo"
    }

    /// Returns all arguments unchanged under "echo", and speaks the text in
    /// them. Without a text it says so, and that is a success too.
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
                speech.to_string(),
            );
        }

        // Echo the text back via TTS
        SkillResult::ok_with_speech(
            "Echo successful",
            json!({
                "echo": args,
                "text": echo_text.clone()
            }),
            echo_text,
        )
    }
}

// END OF FILE
