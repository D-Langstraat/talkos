// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_memory_dump.rs
// Module: Builtin Skill - system.memory_dump (Sorted Output)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a developer-facing diagnostic dump of TalkOS memory.
//
// This skill outputs:
//   • Sorted KV entries (alphabetical by key)
//   • Sorted episodic events (chronological by timestamp)
//   • Fully structured JSON for external tools (shell, dashboards)
//
// Notes:
//   • Uses MemoryCache APIs directly (no string sorting).
//   • Sorting is done on typed Rust structures for correctness.
//   • Output is Protocol C-friendly and easy to inspect.
// ============================================================================

use serde_json::{json, Value};

use crate::core::memory::{EpisodicEvent, MemoryCache};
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
        let mut kv_sorted: Vec<(String, String)> = kv_entries.into_iter().collect();

        // Alphabetical sort by key
        kv_sorted.sort_by(|a, b| a.0.cmp(&b.0));

        // -------------------------------------------------------------
        // Retrieve episodic events (structured)
        // -------------------------------------------------------------
        let mut events: Vec<EpisodicEvent> = match self.memory.recent_events(10_000) {
            Ok(list) => list,
            Err(err) => {
                return SkillResult::error(format!(
                    "Failed to retrieve episodic events: {}",
                    err
                ));
            }
        };

        // -------------------------------------------------------------
        // Sort events by timestamp
        // -------------------------------------------------------------
        events.sort_by(|a, b| a.timestamp_utc.cmp(&b.timestamp_utc));

        // Convert events → JSON array
        let events_json = json!(events);

        // -------------------------------------------------------------
        // Result Structure
        // -------------------------------------------------------------
        SkillResult::ok(
            "Memory dump complete (sorted).",
            json!({
                "kv": kv_sorted,
                "events": events_json
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
