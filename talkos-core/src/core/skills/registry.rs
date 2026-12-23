// ============================================================================
// File: talkos-core/src/core/skills/registry.rs
// Module: Skill Registry (v2 - Structured Execution Layer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The SkillRegistry maps skill identifiers to concrete
// skill implementations wrapped in Arc<dyn SkillBackend>.
//
// This enables TalkOS to:
//
//   - resolve any skill by id
//   - execute skills deterministically
//   - provide structured failures
//   - remain fully thread-safe via Arc<SkillRegistry>
//
// The registry is intentionally simple. It never performs:
//   - async work
//   - file IO
//   - network calls
//   - dynamic code loading
//
// All skill logic is contained inside SkillBackend implementations.
// ============================================================================

use std::collections::HashMap;
use std::sync::Arc;

use super::skill::{SkillBackend, SkillResult};
use serde_json::Value;

// ----------------------------------------------------------------------------
// SkillRegistry
// ----------------------------------------------------------------------------
// Internal structure:
//   skills: HashMap<skill_id, Arc<dyn SkillBackend>>
//
// The registry is created once and then shared immutably through Arc<SkillRegistry>.
// ----------------------------------------------------------------------------

pub struct SkillRegistry {
    skills: HashMap<String, Arc<dyn SkillBackend>>,
}

impl Default for SkillRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SkillRegistry {
    // ------------------------------------------------------------------------
    // Create an empty registry
    // ------------------------------------------------------------------------
    pub fn new() -> Self {
        Self {
            skills: HashMap::new(),
        }
    }

    // ------------------------------------------------------------------------
    // Register a skill implementation
    // ------------------------------------------------------------------------
    //
    // Example:
    //     registry.register("system.help", Arc::new(HelpSkill));
    //
    // If the id already exists, the new backend replaces the old one.
    // This behavior is intentional to allow testing overrides.
    // ------------------------------------------------------------------------
    pub fn register(&mut self, id: &str, backend: Arc<dyn SkillBackend>) {
        self.skills.insert(id.to_string(), backend);
    }

    // ------------------------------------------------------------------------
    // List all skills (alphabetical)
    // ------------------------------------------------------------------------
    //
    // Returns a Vec<String> containing all registered skill ids.
    // Useful for debugging, help menus, and semantic introspection.
    // ------------------------------------------------------------------------
    pub fn list_all(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.skills.keys().cloned().collect();
        ids.sort();
        ids
    }

    // ------------------------------------------------------------------------
    // Execute a skill by id
    // ------------------------------------------------------------------------
    //
    // Input:
    //   id   - skill identifier ("system.open_app", ...)
    //   args - JSON arguments (already validated by router)
    //
    // Output:
    //   SkillResult - structured response (success or error)
    //
    // Behavior:
    //   - Missing skill -> structured error
    //   - Found skill -> delegate directly to backend.execute(args)
    //
    // This function does not attempt to catch panics; skills are expected
    // to behave safely and return SkillResult::error on failure.
    // ------------------------------------------------------------------------
    pub fn execute(&self, id: &str, args: Value) -> SkillResult {
        match self.skills.get(id) {
            Some(skill) => skill.execute(args),
            None => SkillResult::error(format!("Skill not found: {}", id)),
        }
    }

    // ------------------------------------------------------------------------
    // Check whether a skill exists
    // ------------------------------------------------------------------------
    //
    // Useful for diagnostics tools, future introspection, or preflight checks.
    // ------------------------------------------------------------------------
    pub fn contains(&self, id: &str) -> bool {
        self.skills.contains_key(id)
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
