// ============================================================================
// File: talkos-core/src/core/skills/registry.rs
// Module: Skill Registry
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The SkillRegistry maps skill identifiers (such as "system.help") to concrete
// skill implementations wrapped in Arc<dyn SkillBackend>.
//
// This allows TalkOS to:
//   • look up a skill by id
//   • execute any skill deterministically
//   • list all registered skills for diagnostics or help
//
// The registry remains static for the lifetime of the Core daemon;
// it performs no async tasks, IO, or dynamic loading. All callers
// share an Arc<SkillRegistry> safely.
// ============================================================================

use std::collections::HashMap;
use std::sync::Arc;

use super::skill::{SkillBackend, SkillResult};
use serde_json::Value;

// ----------------------------------------------------------------------------
// SkillRegistry
// ----------------------------------------------------------------------------
// Maps skill_id -> Arc<dyn SkillBackend>.
// ----------------------------------------------------------------------------

pub struct SkillRegistry {
    skills: HashMap<String, Arc<dyn SkillBackend>>,
}

impl SkillRegistry {
    /// Create an empty skill registry.
    pub fn new() -> Self {
        Self {
            skills: HashMap::new(),
        }
    }

    /// Register a skill implementation.
    ///
    /// Example:
    ///     registry.register("system.echo", Arc::new(EchoSkill));
    pub fn register(&mut self, id: &str, backend: Arc<dyn SkillBackend>) {
        self.skills.insert(id.to_string(), backend);
    }

    /// Return an alphabetically sorted list of all skill identifiers.
    pub fn list_all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.skills.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Execute a skill by id.
    /// Returns a structured SkillResult.
    ///
    /// If the skill is not found, a standard failure result is returned.
    pub fn execute(&self, id: &str, args: Value) -> SkillResult {
        match self.skills.get(id) {
            Some(skill) => skill.execute(args),
            None => SkillResult::error(format!("Skill not found: {}", id)),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
