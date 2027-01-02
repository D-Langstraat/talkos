// ============================================================================
// File: talkos-core/src/core/skills/metadata.rs
// Module: Skill Metadata
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Describes the built-in skills for the AI router: what there is, what it does,
// what people say when they want it, and which arguments it takes.
//
// ai_router/embedding.rs compares a message with these texts to find the skill
// that fits, and ai_router/arg_extract.rs reads the arguments by them.
//
//   - Nothing here runs a skill. That is what the SkillRegistry does.
//   - The ids are the names inside the router. The shell registers the skills
//     under shorter ones, like "open_app" for "system.open_app".
// ============================================================================

use serde::Serialize;
use serde_json::Value;

/// The description of one skill. It can be turned into JSON, so that a language
/// model can read it.
#[derive(Debug, Clone, Serialize)]
pub struct SkillSpec {
    /// Unique identifier ("system.help", "user.weather", ...)
    pub id: &'static str,

    /// One-sentence description for semantic routers.
    pub description: &'static str,

    /// Example natural-language phrases that a user might say.
    /// These help both embedding-based routers and LLM prompt construction.
    pub sample_phrases: &'static [&'static str],

    /// JSON schema describing expected arguments.
    /// Example:
    ///   { "app": { "type": "string", "description": "application name" } }
    pub arg_schema: Value,
}

/// The descriptions of all built-in skills. This is not the SkillRegistry,
/// which holds the skills themselves.
pub struct SkillLibrary {
    pub specs: Vec<SkillSpec>,
}

impl SkillLibrary {
    /// Returns the descriptions of all built-in skills. A new skill needs an entry
    /// here before the router can find it.
    pub fn builtin() -> Self {
        let specs = vec![
            // ----------------------------------------------------------------
            // HELP
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.help",
                description: "Shows a list of available skills and capabilities.",
                sample_phrases: &["help", "what can you do", "list commands", "show abilities"],
                arg_schema: serde_json::json!({}),
            },
            // ----------------------------------------------------------------
            // OPEN APP
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.open_app",
                description: "Opens an installed application by name.",
                sample_phrases: &[
                    "open notepad",
                    "launch chrome",
                    "start calculator",
                    "open the browser",
                ],
                arg_schema: serde_json::json!({
                    "app": {
                        "type": "string",
                        "description": "Name of the application to launch"
                    }
                }),
            },
            // ----------------------------------------------------------------
            // WEATHER
            // ----------------------------------------------------------------
            SkillSpec {
                id: "user.weather",
                description: "Provides weather information (stub).",
                sample_phrases: &[
                    "what is the weather",
                    "is it hot outside",
                    "weather right now",
                    "temperature today",
                ],
                arg_schema: serde_json::json!({
                    "query": {
                        "type": "string",
                        "description": "User natural-language query about weather"
                    }
                }),
            },
            // ----------------------------------------------------------------
            // TIME NOW
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.time_now",
                description: "Returns the current system time.",
                sample_phrases: &[
                    "what time is it",
                    "current time",
                    "time please",
                    "tell me the time",
                ],
                arg_schema: serde_json::json!({}),
            },
            // ----------------------------------------------------------------
            // LIST DIR
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.list_dir",
                description: "Lists files and folders in a directory.",
                sample_phrases: &[
                    "show my downloads folder",
                    "list this directory",
                    "what is in this folder",
                    "browse files",
                ],
                arg_schema: serde_json::json!({
                    "path": {
                        "type": "string",
                        "description": "Filesystem path to inspect"
                    }
                }),
            },
            // ----------------------------------------------------------------
            // MEMORY DUMP
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.memory_dump",
                description: "Returns KV plus episodic memory dump (sorted).",
                sample_phrases: &[
                    "dump memory",
                    "show system memory",
                    "export memory",
                    "diagnose memory",
                ],
                arg_schema: serde_json::json!({}),
            },
            // ----------------------------------------------------------------
            // CALC / MATH EVAL
            // ----------------------------------------------------------------
            SkillSpec {
                id: "user.calc",
                description: "Evaluates a math expression.",
                sample_phrases: &[
                    "calculate 2 plus 2",
                    "solve 19.4 percent of 88",
                    "math 55 times 19",
                    "evaluate one third",
                ],
                arg_schema: serde_json::json!({
                    "expr": {
                        "type": "string",
                        "description": "Math expression to evaluate"
                    }
                }),
            },
            // ----------------------------------------------------------------
            // UUID
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.uuid",
                description: "Generates a new UUID.",
                sample_phrases: &["make a uuid", "generate id", "new unique id"],
                arg_schema: serde_json::json!({}),
            },
        ];

        SkillLibrary { specs }
    }

    /// Returns all descriptions as JSON, for the router or for looking at them.
    pub fn as_json(&self) -> Value {
        serde_json::json!(self.specs)
    }
}

// END OF FILE
