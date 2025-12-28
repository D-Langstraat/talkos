// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_memory_dump.rs
// Module: Built-in Skill - system.memory_dump (v3.2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides a deterministic, developer-facing diagnostic dump of TalkOS memory.
//
// Outputs:
//   - Sorted key/value entries (alphabetical by key)
//   - Sorted episodic events (chronological, oldest -> newest)
//   - Fully structured JSON for shells, dashboards, or logs
//
// Design rules:
//   - No panics - all failures return structured SkillResult::error()
//   - No inference - strictly deterministic
//   - Fully JSON-serializable output
//   - Beginner-friendly Protocol-C comments
// ============================================================================

use serde_json::{json, Value};

use crate::core::memory::{EpisodicEvent, MemoryCache};
use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Skill Definition
// ----------------------------------------------------------------------------

pub struct MemoryDumpSkill {
    // Note: Field stored but not currently accessed. May be used in future for
    // incremental dumps or filtering. Suppressing warning for now.
    #[allow(dead_code)]
    pub memory: MemoryCache,
}

impl SkillBackend for MemoryDumpSkill {
    fn id(&self) -> &'static str {
        "system.memory_dump"
    }

    fn execute(&self, _args: Value) -> SkillResult {
        // -------------------------------------------------------------
        // Retrieve KV store
        // -------------------------------------------------------------
        let kv_map = match self.memory.all_kv() {
            Ok(v) => v,
            Err(err) => {
                return SkillResult::error(format!(
                    "Unable to load KV memory: {}",
                    err
                ));
            }
        };

        // Convert HashMap -> Vec<JSON> with explicit fields
        let mut kv_list: Vec<Value> = kv_map
            .into_iter()
            .map(|(key, value)| {
                json!({
                    "key": key,
                    "value": value
                })
            })
            .collect();

        // Alphabetical by key
        kv_list.sort_by(|a, b| {
            a["key"]
                .as_str()
                .unwrap_or("")
                .cmp(b["key"].as_str().unwrap_or(""))
        });

        // -------------------------------------------------------------
        // Retrieve episodic memory
        // -------------------------------------------------------------
        let mut events: Vec<EpisodicEvent> = match self.memory.recent_events(10_000) {
            Ok(list) => list,
            Err(err) => {
                return SkillResult::error(format!(
                    "Unable to load episodic events: {}",
                    err
                ));
            }
        };

        // Chronological ascending
        events.sort_by(|a, b| a.timestamp_utc.cmp(&b.timestamp_utc));

        // Convert structured events -> JSON array
        let events_json = json!(events);

        // -------------------------------------------------------------
        // Construct final response
        // -------------------------------------------------------------
        SkillResult::ok(
            "Memory dump complete.",
            json!({
                "kv": kv_list,
                "events": events_json
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================