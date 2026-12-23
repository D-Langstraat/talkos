// ============================================================================
// File: talkos-core/src/core/skills/builtin/help.rs
// Module: Help Skill
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The Help skill lists all available TalkOS shell commands and registered skills.
// This provides a comprehensive reference for users to discover available
// functionality in the system.
//
// Examples:
//   - "help"
//   - "what skills do you have"
//   - "show me available skills"
//   - "list skills"
//   - "/skill help"
// ============================================================================

use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ============================================================================
// Help Skill
// ============================================================================

pub struct HelpSkill;

impl SkillBackend for HelpSkill {
    fn id(&self) -> &'static str {
        "help"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // Available shell commands
        let commands = vec![
            "/skill list - list all available skills",
            "/skill echo hello world - echo text back",
            "/voice on - enable voice input/output",
            "/history - show conversation history",
            "/tokens - show token usage",
            "/conversations - list all conversations",
            "/new - start new conversation",
            "/clear - clear conversation history",
            "/fork [name] - fork current conversation",
            "/load <id> - load a conversation",
            "/branches - show branches of current conversation",
            "/tree - show conversation tree",
            "/character - show current character",
            "/character list - list available characters",
            "/character set <id> - switch character",
            "/no-jokes - toggle humor on/off",
            "/serious - toggle serious mode",
        ];

        // Registered skills (matches what's in the registry)
        let skills = vec![
            "calc",
            "echo",
            "help",
            "list_dir",
            "memory_dump",
            "open_app",
            "sys_info",
            "system_time",
            "uuid",
            "weather",
        ];

        // Format output with commands section
        let mut output = String::from("\n=== Available Commands ===\n");
        for cmd in &commands {
            output.push_str("  ");
            output.push_str(cmd);
            output.push('\n');
        }
        output.push_str("==========================\n\n");

        // Add registered skills section
        output.push_str("=== Registered Skills ===\n");
        for skill in &skills {
            output.push_str(skill);
            output.push('\n');
        }
        output.push_str("=========================\n");

        SkillResult::ok_with_speech(
            &output,
            json!({
                "commands": commands,
                "skills": skills,
            }),
            "Here are all available commands and skills".to_string(),
        )
    }
}
