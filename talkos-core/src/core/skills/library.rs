// ============================================================================
// File: talkos-core/src/core/skills/library.rs
// Module: Skill Metadata Library
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module defines a machine-readable catalog of all built-in TalkOS
// skills. Each skill is represented as a metadata struct that describes:
//
//   - unique skill ID
//   - natural-language description
//   - alias keywords (for semantic routing)
//   - argument schema (future use)
//   - example user utterances
//
// WHY THIS MATTERS
// ----------------
// This library enables meaning-aware routing by giving the AI router,
// semantic matcher, and help subsystems structured knowledge about the
// capabilities of TalkOS.
//
// The router can:
//   - rank skills semantically
//   - choose skills without hard-coded rules
//   - expose skills to inference engines safely
//
// The shell can:
//   - render dynamic help menus
//   - introspect capabilities at runtime
//
// Future development will allow dynamic skill registration and fully
// self-describing skill systems.
// ============================================================================

use serde::{Serialize, Deserialize};
use serde_json::Value;
use std::collections::HashMap;

// ============================================================================
// Skill Metadata Model
// ============================================================================

/// Represents static, structured data about a single skill.
///
/// This metadata does NOT execute the skill. It only describes:
///   - what the skill *is*
///   - how it should be used
///   - how it should be recognized semantically
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSpec {
    /// Skill identifier used internally by the router + registry.
    pub id: String,

    /// Human-readable description for help systems and LLM context.
    pub description: String,

    /// Natural-language aliases and keywords that indicate semantic closeness.
    pub aliases: Vec<String>,

    /// Example user expressions. These can improve semantic matching.
    pub examples: Vec<String>,

    /// Placeholder for argument schema (future expansion).
    pub args_schema: Value,
}

// ============================================================================
// Built-in Skill Library
// ============================================================================

/// Return a static list of all built-in skill metadata.
///
/// IMPORTANT:
///   - This does not load or execute skills.
///   - Registry handles the actual skill instances.
///   - This metadata powers semantic routing and documentation.
pub fn builtin_skills() -> Vec<SkillSpec> {
    vec![
        SkillSpec {
            id: "echo".to_string(),
            description: "Repeats the user message back as-is.".to_string(),
            aliases: vec!["echo".into(), "repeat".into(), "say again".into()],
            examples: vec![
                "echo hello world".into(),
                "repeat this phrase".into(),
            ],
            args_schema: serde_json::json!({}),
        },

        SkillSpec {
            id: "system.help".to_string(),
            description: "Provides usage information and available system skills.".to_string(),
            aliases: vec![
                "help".into(),
                "what can you do".into(),
                "instructions".into(),
                "how do I use this".into(),
            ],
            examples: vec![
                "help".into(),
                "what can you do?".into(),
                "show me the commands".into(),
            ],
            args_schema: serde_json::json!({}),
        },

        SkillSpec {
            id: "system.open_app".to_string(),
            description: "Opens a local application (platform-dependent).".to_string(),
            aliases: vec![
                "open".into(),
                "launch".into(),
                "start".into(),
                "run".into(),
            ],
            examples: vec![
                "open calculator".into(),
                "launch notepad".into(),
                "run chrome".into(),
            ],
            args_schema: serde_json::json!({
                "app": { "type": "string" }
            }),
        },

        SkillSpec {
            id: "system.time_now".to_string(),
            description: "Returns the current system time.".to_string(),
            aliases: vec!["time".into(), "clock".into(), "what time is it".into()],
            examples: vec![
                "what time is it".into(),
                "tell me the time".into(),
                "time now".into(),
            ],
            args_schema: serde_json::json!({}),
        },

        SkillSpec {
            id: "user.weather".to_string(),
            description: "Returns a simple mock weather report.".to_string(),
            aliases: vec!["weather".into(), "forecast".into(), "temperature".into()],
            examples: vec![
                "what is the weather".into(),
                "show forecast".into(),
            ],
            args_schema: serde_json::json!({
                "query": { "type": "string" }
            }),
        },

        SkillSpec {
            id: "system.list_dir".to_string(),
            description: "Lists directory contents.".to_string(),
            aliases: vec!["list files".into(), "directory".into(), "ls".into()],
            examples: vec![
                "list files".into(),
                "show directory".into(),
            ],
            args_schema: serde_json::json!({
                "path": { "type": "string", "optional": true }
            }),
        },

        SkillSpec {
            id: "system.memory_dump".to_string(),
            description: "Outputs KV memory + episodic memory dump.".to_string(),
            aliases: vec!["memory dump".into(), "debug state".into(), "system state".into()],
            examples: vec![
                "dump memory".into(),
                "show system state".into(),
                "debug memory".into(),
            ],
            args_schema: serde_json::json!({}),
        },
    ]
}

// ============================================================================
// Skill Library as JSON
// ----------------------------------------------------------------------------
// Useful for:
//
//   - feeding into semantic router
//   - exporting for help systems
//   - debugging
//   - eventual inference integrations
// ============================================================================
pub fn builtin_skills_json() -> Value {
    serde_json::json!({
        "skills": builtin_skills()
    })
}

// ============================================================================
// Convenience Map: ID -> SkillSpec
// ============================================================================

pub fn builtin_skill_map() -> HashMap<String, SkillSpec> {
    let mut map = HashMap::new();
    for spec in builtin_skills() {
        map.insert(spec.id.clone(), spec);
    }
    map
}

// ============================================================================
// END OF FILE
// ============================================================================
