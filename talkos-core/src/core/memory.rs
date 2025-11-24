// -------------------------------------------------------------
// core/memory.rs
// -------------------------------------------------------------
// TalkOS Memory System (v0.1)
//
// This subsystem provides a simple, thread-safe in-RAM memory
// store for early versions of TalkOS. It allows the Core daemon
// to keep short-term conversational context, temporary results,
// or subsystem metadata.
//
// The design goals for memory at this stage:
//   • easy to understand
//   • minimal moving parts
//   • thread-safe (OS daemons often run concurrent tasks)
//   • extendable into a richer memory engine later
//
// Future versions may add:
//   • LRU caching
//   • per-session memory buffers
//   • embeddings for semantic recall
//   • persistence across runs
//   • typed value storage
// -------------------------------------------------------------

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A thread-safe shared memory cache.
///
/// Internally wrapped in `Arc<Mutex<...>>` so Core, IPC, and
/// other subsystems can share a handle safely.
#[derive(Clone)]
pub struct MemoryCache {
    inner: Arc<Mutex<HashMap<String, String>>>,
}

impl MemoryCache {
    /// Create a new, empty memory cache.
    pub fn new() -> Self {
        MemoryCache {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Store a key-value pair into memory.
    ///
    /// This uses `.to_string()` to avoid forcing the caller to
    /// allocate Strings manually.
    pub fn set(&self, key: &str, value: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.insert(key.to_string(), value.to_string());
        } else {
            // In practice this should never happen unless the mutex is poisoned.
            // Later we may log this or surface an error type.
        }
    }

    /// Retrieve a value from memory by key.
    pub fn get(&self, key: &str) -> Option<String> {
        if let Ok(map) = self.inner.lock() {
            map.get(key).cloned()
        } else {
            None
        }
    }

    /// Remove a key from memory.
    pub fn delete(&self, key: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(key);
        }
    }

    /// Clear all memory entries.
    pub fn clear(&self) {
        if let Ok(mut map) = self.inner.lock() {
            map.clear();
        }
    }

    /// Retrieve all keys for debugging or inspection.
    pub fn keys(&self) -> Vec<String> {
        if let Ok(map) = self.inner.lock() {
            map.keys().cloned().collect()
        } else {
            vec![]
        }
    }
}
