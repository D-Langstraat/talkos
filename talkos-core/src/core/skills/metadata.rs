// ============================================================================
// File: talkos-core/src/core/skills/metadata.rs
// Module: Skill Metadata Semantic OS Layer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module provides structured metadata describing each skill available
// in TalkOS. It is used by the AI Router to understand:
//
//   - what skills exist
//   - what they do
//   - natural-language phrases associated with each skill
//   - argument schema (JSON) for each skill's input parameters
//
// This metadata allows semantic routing, LLM-based routing, and hybrid
// inference systems to perform intent classification and parameter extraction.
// Nothing here executes skills - it simply describes them.
// ============================================================================

use serde::Serialize;
use serde_json::Value;

// ----------------------------------------------------------------------------
// SkillSpec
// ----------------------------------------------------------------------------
// The complete declarative description of a skill.
//
// This struct is intentionally simple, serializable, and static.
// It is designed so that an LLM (local or cloud) can safely consume it.
// ----------------------------------------------------------------------------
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

// ----------------------------------------------------------------------------
// SkillLibrary
// ----------------------------------------------------------------------------
// A static registry of SkillSpec definitions.
//
// This is NOT the SkillRegistry (runtime skills). Instead, this is a purely
// declarative semantic catalog used by the AI routing layer.
// ----------------------------------------------------------------------------
pub struct SkillLibrary {
    pub specs: Vec<SkillSpec>,
}

impl SkillLibrary {
    /// Construct a new static library of all built-in skills.
    ///
    /// When adding a new skill, simply add a new SkillSpec entry here.
    pub fn builtin() -> Self {
        let specs = vec![
            // ----------------------------------------------------------------
            // HELP
            // ----------------------------------------------------------------
            SkillSpec {
                id: "system.help",
                description: "Shows a list of available skills and capabilities.",
                sample_phrases: &[
                    "help",
                    "what can you do",
                    "list commands",
                    "show abilities",
                ],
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
                sample_phrases: &[
                    "make a uuid",
                    "generate id",
                    "new unique id",
                ],
                arg_schema: serde_json::json!({}),
            },
        ];

        SkillLibrary { specs }
    }

    /// Expose skill specs as JSON for AI routing or debugging tools.
    pub fn as_json(&self) -> Value {
        serde_json::json!(self.specs)
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
