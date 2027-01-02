// ============================================================================
// File: talkos-core/src/core/skills/library.rs
// Module: Skill Metadata Library (not in use)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// An older catalog of the built-in skills: for each one an id, a description,
// other names, examples of what people say, and its arguments. It only
// describes skills and never runs one.
//
// This file is not part of the build, because skills/mod.rs does not name it.
// The catalog in use is metadata.rs.
// ============================================================================

use serde::{Serialize, Deserialize};
use serde_json::Value;
use std::collections::HashMap;

// ============================================================================
// Skill Metadata Model
// ============================================================================

/// What is known about one skill. It does not run the skill; it says what the
/// skill is, how it is used, and how to recognize that somebody means it.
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

    /// The names and types of the arguments. Nothing checks them.
    pub args_schema: Value,
}

// ============================================================================
// Built-in Skill Library
// ============================================================================

/// Returns the description of every skill in this catalog.
///
/// The skills themselves are not loaded here; that is what the registry does.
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
// ============================================================================

/// Returns the whole catalog as JSON, under "skills".
pub fn builtin_skills_json() -> Value {
    serde_json::json!({
        "skills": builtin_skills()
    })
}

// ============================================================================
// Convenience Map: ID -> SkillSpec
// ============================================================================

/// Returns the catalog as a map from the id of a skill to its description.
pub fn builtin_skill_map() -> HashMap<String, SkillSpec> {
    let mut map = HashMap::new();
    for spec in builtin_skills() {
        map.insert(spec.id.clone(), spec);
    }
    map
}

// END OF FILE
