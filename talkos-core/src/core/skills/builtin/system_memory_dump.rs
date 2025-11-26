// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_memory_dump.rs
// Module: Builtin Skill - system.memory_dump (Sorted Output)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Exposes the internal state of the MemoryCache for debugging, developer
// tooling, and introspection.
//
// Enhancements:
//   • KV entries sorted alphabetically by key
//   • Event list sorted by timestamp (fallback: lexicographic)
//   • Fully Protocol C-friendly formatting
//
// Returns:
//   • sorted KV pairs
//   • sorted episodic events (JSON)
// ============================================================================

use serde_json::{json, Value};

use crate::core::memory::MemoryCache;
use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct MemoryDumpSkill {
    pub memory: MemoryCache,
}

impl SkillBackend for MemoryDumpSkill {
    fn id(&self) -> &'static str {
        "system.memory_dump"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // -------------------------------------------------------------
        // Retrieve KV entries
        // -------------------------------------------------------------
        let kv_entries = match self.memory.all_kv() {
            Ok(map) => map,
            Err(err) => {
                return SkillResult::error(format!(
                    "Failed to retrieve KV entries: {}",
                    err
                ));
            }
        };

        // Convert HashMap → Vec<(String, String)> for sorting
        let mut kv_sorted: Vec<(String, String)> = kv_entries
            .into_iter()
            .collect();

        // Sort alphabetically by key
        kv_sorted.sort_by(|a, b| a.0.cmp(&b.0));

        // -------------------------------------------------------------
        // Retrieve episodic events
        // -------------------------------------------------------------
        let events_raw = match self.memory.dump_events_json() {
            Ok(ev) => ev,
            Err(err) => {
                return SkillResult::error(format!(
                    "Failed to retrieve events: {}",
                    err
                ));
            }
        };

        // Events come as Vec<Value>, so we sort them safely
        let mut events_sorted = events_raw.clone();

        events_sorted.sort_by(|a, b| {
            // Try timestamp sort, fallback to raw JSON string compare
            let ta = a.get("timestamp").and_then(|v| v.as_i64());
            let tb = b.get("timestamp").and_then(|v| v.as_i64());

            match (ta, tb) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => format!("{:?}", a).cmp(&format!("{:?}", b)),
            }
        });

        // -------------------------------------------------------------
        // Final structured and sorted result
        // -------------------------------------------------------------
        SkillResult::ok(
            "Memory dump complete (sorted).",
            json!({
                "kv": kv_sorted,
                "events": events_sorted
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
