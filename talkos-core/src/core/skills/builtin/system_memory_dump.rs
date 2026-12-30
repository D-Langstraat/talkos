// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_memory_dump.rs
// Module: Built-in Skill: Memory Dump
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shows everything that TalkOS keeps in its memory, for finding mistakes.
//
//   - The key and value pairs, sorted by key.
//   - The events, from the oldest to the newest. Only the latest 10,000 are
//     read.
//
// The order is always the same, so two dumps can be compared. A problem with
// the memory gives an error result, never a panic.
// ============================================================================

use crate::core::memory::{EpisodicEvent, MemoryCache};
use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};

/// The skill that shows the memory.
pub struct MemoryDumpSkill {
    /// The memory that is shown.
    #[allow(dead_code)]
    pub memory: MemoryCache,
}

impl SkillBackend for MemoryDumpSkill {
    /// Returns the fixed name of this skill. The shell registers it as
    /// "memory_dump".
    fn id(&self) -> &'static str {
        "system.memory_dump"
    }

    /// Returns the pairs under "kv" and the events under "events". The
    /// arguments are not used.
    fn execute(&self, _args: Value) -> SkillResult {
        // Retrieve KV store
        let kv_map = match self.memory.all_kv() {
            Ok(v) => v,
            Err(err) => {
                return SkillResult::error(format!("Unable to load KV memory: {}", err));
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

        // Retrieve episodic memory
        let mut events: Vec<EpisodicEvent> = match self.memory.recent_events(10_000) {
            Ok(list) => list,
            Err(err) => {
                return SkillResult::error(format!("Unable to load episodic events: {}", err));
            }
        };

        // Oldest first; the memory gives the latest ones
        events.sort_by(|a, b| a.timestamp_utc.cmp(&b.timestamp_utc));

        // Convert structured events -> JSON array
        let events_json = json!(events);

        // Construct final response
        SkillResult::ok(
            "Memory dump complete.",
            json!({
                "kv": kv_list,
                "events": events_json
            }),
        )
    }
}

// END OF FILE
