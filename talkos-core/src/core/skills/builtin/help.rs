// ============================================================================
// File: talkos-core/src/core/skills/builtin/help.rs
// Module: Help Skill
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The Help skill lists all registered skills in the TalkOS system.
// This provides the same output as the shell's `/skill list` command,
// but can be triggered through natural language routing.
//
// Examples:
//   - "help"
//   - "what skills do you have"
//   - "show me available skills"
//   - "list skills"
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
        // Hardcode the skill list for now - this matches what the registry contains
        let skills = vec![
            "echo",
            "open_app",
            "sys_info",
            "system_time",
            "list_dir",
            "calc",
            "memory_dump",
            "weather",
            "math_eval",
            "uuid",
            "help",
        ];

        // Format the list as a nice message
        let mut skill_list = String::from("=== Registered Skills ===\n");
        
        for id in &skills {
            skill_list.push_str(&format!("  • {}\n", id));
        }
        
        skill_list.push_str("=========================");

        SkillResult {
            success: true,
            message: skill_list.clone(),
            data: json!({
                "skills": skills,
                "formatted": skill_list
            }),
            speech_text: None,
        }
    }
}