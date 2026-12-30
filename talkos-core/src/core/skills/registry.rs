// ============================================================================
// File: talkos-core/src/core/skills/registry.rs
// Module: Skill Registry
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Holds the skills under their names and runs the one that is asked for. The
// shell fills it when it starts and shares it with the router.
//
//   - After that it is only read, so many threads can use it at once through
//     one Arc<SkillRegistry>.
//   - An unknown name gives an error result, not a panic.
//   - It does no work of its own: no files, no network, no loading of code.
//     Everything a skill does is in the skill.
// ============================================================================

use super::skill::{SkillBackend, SkillResult};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// The registered skills, by name. Each one is behind an Arc, which lets
/// several owners share it, and `dyn` because every skill is a type of its own.
pub struct SkillRegistry {
    skills: HashMap<String, Arc<dyn SkillBackend>>,
}

impl Default for SkillRegistry {
    /// Same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl SkillRegistry {
    /// Returns a registry without any skills.
    pub fn new() -> Self {
        Self {
            skills: HashMap::new(),
        }
    }

    /// Adds a skill under the name `id`.
    ///
    /// If the name is taken, the new skill replaces the old one. That is on
    /// purpose, so that a test can put its own in place of a real one. The name does
    /// not have to be the one that the skill itself gives.
    pub fn register(&mut self, id: &str, backend: Arc<dyn SkillBackend>) {
        self.skills.insert(id.to_string(), backend);
    }

    /// Returns the names of all registered skills, in alphabetical order.
    pub fn list_all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.skills.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Runs the skill `id` with `args` and returns its result.
    ///
    /// The arguments go to the skill as they are. An unknown name gives an error
    /// result. A skill reports its own problems in the result it returns.
    pub fn execute(&self, id: &str, args: Value) -> SkillResult {
        match self.skills.get(id) {
            Some(skill) => skill.execute(args),
            None => SkillResult::error(format!("Skill not found: {}", id)),
        }
    }

    /// Returns true if there is a skill with this name.
    pub fn contains(&self, id: &str) -> bool {
        self.skills.contains_key(id)
    }
}

// END OF FILE
