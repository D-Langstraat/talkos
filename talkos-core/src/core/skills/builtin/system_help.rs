// ============================================================================
// File: talkos-core/src/core/skills/builtin/help.rs
// Module: Built-in Skill - system.help (v3)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a structured capability overview of all registered skills.
// This skill reads the SkillRegistry at runtime and returns:
//
//   • list of skill ids
//   • descriptions from metadata (if available)
//   • example natural-language phrases
//
// The output is clean JSON so the shell, UI layers, and future LLM prompts
// can build a rich "help" interface.
// ============================================================================

use std::sync::Arc;

use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};
use crate::core::skills::registry::SkillRegistry;
use crate::core::skills::metadata::SkillLibrary;

// ----------------------------------------------------------------------------
// HelpSkill
// ----------------------------------------------------------------------------
// NOTE:
//   This skill depends on a reference to SkillRegistry so it can return
//   accurate information about all loaded skills.
// ----------------------------------------------------------------------------

pub struct HelpSkill {
    pub registry: Arc<SkillRegistry>,
}

impl HelpSkill {
    pub fn new(registry: Arc<SkillRegistry>) -> Self {
        Self { registry }
    }
}

impl SkillBackend for HelpSkill {
    fn id(&self) -> &'static str {
        "system.help"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // We gather runtime skill IDs from the registry.
        let ids = self.registry.list_all();

        // We also gather metadata from the static library.
        let meta = SkillLibrary::builtin();

        // Build a structured list combining runtime ids + metadata.
        let mut entries = Vec::new();

        for spec in meta.specs {
            if ids.iter().any(|id| id == spec.id) {
                entries.push(json!({
                    "id": spec.id,
                    "description": spec.description,
                    "sample_phrases": spec.sample_phrases,
                    "arg_schema": spec.arg_schema
                }));
            }
        }

        let payload = json!({
            "skills_loaded": ids,
            "skills_detailed": entries
        });

        SkillResult::ok(
            "TalkOS capabilities overview",
            payload
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================