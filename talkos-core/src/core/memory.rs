// -------------------------------------------------------------
// File: talkos-core/src/core/memory.rs
// -------------------------------------------------------------
// TalkOS Memory Engine (v1.1 - Timestamped KV + SQLite-backed)
// -------------------------------------------------------------
//
// This subsystem provides:
//   • Timestamped key/value memory (prefs, state, config)
//   • Episodic memory (events, logs, experiences)
//   • Durable, local storage across restarts
//
// Design goals:
//   • Small, predictable API surface
//   • Easy to call from the router, shell, and skills runtime
//   • All failures bubble up as MemoryError (never panic)
//
// OS storage location (dev targets):
//   • Linux:   ~/.local/share/talkos/memory.db
//   • Windows: %APPDATA%/talkos/memory.db
//   • macOS:   ~/Library/Application Support/talkos/memory.db
//
// NOTE:
//   This engine is intentionally synchronous and simple. Higher
//   layers (like async skills runtimes) can wrap it if needed.
// -------------------------------------------------------------

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

// -------------------------------------------------------------
// Error Types
// -------------------------------------------------------------

/// High-level errors from the memory subsystem.
///
/// These are intentionally simple and string-based so callers
/// can bubble them up or log them without needing deep
/// database-specific knowledge.
#[derive(Debug)]
pub enum MemoryError {
    /// Opening or creating the SQLite database failed.
    OpenDbFailed(String),

    /// A SQL query or statement failed.
    SqlFailed(String),

    /// The OS did not provide a suitable data directory.
    DataDirUnavailable,
}

impl std::fmt::Display for MemoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MemoryError::OpenDbFailed(msg) => write!(f, "OpenDbFailed: {}", msg),
            MemoryError::SqlFailed(msg) => write!(f, "SqlFailed: {}", msg),
            MemoryError::DataDirUnavailable => write!(f, "DataDirUnavailable"),
        }
    }
}

impl std::error::Error for MemoryError {}

// -------------------------------------------------------------
// KV Entry with Timestamps
// -------------------------------------------------------------

/// A single key/value record in the KV store, including
/// creation and last-update timestamps.
///
/// All timestamps are stored as RFC3339 strings for maximum
/// portability and easy serialization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KvEntry {
    pub key: String,
    pub value: String,
    pub created_at: String, // RFC3339 timestamp
    pub updated_at: String, // RFC3339 timestamp
}

// -------------------------------------------------------------
// Episodic Memory Type
// -------------------------------------------------------------

/// A single episodic memory event.
///
/// Examples:
///   • User utterances
///   • System log breadcrumbs
///   • Important state changes
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodicEvent {
    pub id: i64,
    pub timestamp_utc: String,
    pub text: String,
    pub tags: Vec<String>,
    pub source: String,
}

// -------------------------------------------------------------
// MemoryCache
// -------------------------------------------------------------
///
/// MemoryCache is the main API that other parts of TalkOS use.
///
/// It wraps a SQLite database file and exposes:
///   • timestamped KV storage
///   • episodic event logging
///
#[derive(Clone)]
pub struct MemoryCache {
    db_path: Arc<PathBuf>,
}

impl MemoryCache {
    /// Construct a new MemoryCache instance and ensure that
    /// all required tables exist.
    ///
    /// This will:
    ///   • Resolve the OS-appropriate data directory
    ///   • Create a "talkos" directory if missing
    ///   • Create memory.db and tables if needed
    pub fn new() -> Result<Self, MemoryError> {
        let db_path = resolve_db_path()?;
        let engine = MemoryCache {
            db_path: Arc::new(db_path),
        };

        engine.init_tables()?;
        Ok(engine)
    }

    // ---------------------------------------------------------
    // KV MEMORY (with timestamps)
    // ---------------------------------------------------------

    /// Insert or update a KV record with creation + update timestamps.
    ///
    /// Behavior:
    ///   • If the key does not exist, it is created with both
    ///     created_at and updated_at set to "now".
    ///   • If the key already exists, only value + updated_at are
    ///     overwritten; created_at is preserved.
    pub fn set(&self, key: &str, value: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let now = Utc::now().to_rfc3339();

        conn.execute(
            r#"
            INSERT INTO kv_memory (key, value, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(key) DO UPDATE SET
                value      = excluded.value,
                updated_at = excluded.updated_at
            "#,
            params![key, value, now, now],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Fetch a full KV entry including timestamps.
    ///
    /// Returns:
    ///   • Ok(Some(KvEntry)) if the key exists
    ///   • Ok(None) if the key is missing
    ///   • Err(MemoryError) if the query fails
    pub fn get(&self, key: &str) -> Result<Option<KvEntry>, MemoryError> {
        let conn = self.open_conn()?;

        let row = conn
            .query_row(
                r#"
                SELECT key, value, created_at, updated_at
                FROM kv_memory
                WHERE key = ?1
                "#,
                params![key],
                |row| {
                    Ok(KvEntry {
                        key: row.get(0)?,
                        value: row.get(1)?,
                        created_at: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(row)
    }

    /// Convenience: return only the value for a given key.
    ///
    /// This is a thin wrapper around `get()` that discards
    /// timestamp information for callers that only care about
    /// the string value.
    pub fn get_value(&self, key: &str) -> Result<Option<String>, MemoryError> {
        self.get(key).map(|opt| opt.map(|entry| entry.value))
    }

    /// Convenience: return true if a key exists.
    ///
    /// This performs a normal `get()` and checks whether the
    /// returned Option is Some(..).
    pub fn exists(&self, key: &str) -> Result<bool, MemoryError> {
        self.get(key).map(|opt| opt.is_some())
    }

    /// Convenience: set a key ONLY if it does not exist.
    ///
    /// Returns:
    ///   • Ok(true) if the key was created
    ///   • Ok(false) if the key already existed (no change)
    ///   • Err(MemoryError) on failure
    pub fn set_if_absent(&self, key: &str, value: &str) -> Result<bool, MemoryError> {
        if self.exists(key)? {
            return Ok(false);
        }

        self.set(key, value)?;
        Ok(true)
    }

    /// Return all KV entries as a HashMap of key -> value.
    ///
    /// This preserves the legacy interface for callers that
    /// do not need timestamp information.
    pub fn all_kv(&self) -> Result<HashMap<String, String>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT key, value
                FROM kv_memory
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut out = HashMap::new();
        for row in rows {
            let (k, v) = row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
            out.insert(k, v);
        }

        Ok(out)
    }

    /// Return ALL KV entries with timestamps, newest first.
    ///
    /// This is useful for debugging, admin tools, and future
    /// "memory inspector" features.
    pub fn dump_kv_entries(&self) -> Result<Vec<KvEntry>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT key, value, created_at, updated_at
                FROM kv_memory
                ORDER BY updated_at DESC
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
                Ok(KvEntry {
                    key: row.get(0)?,
                    value: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(out)
    }

    /// Delete a single key + value from the KV store.
    pub fn delete(&self, key: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(r#"DELETE FROM kv_memory WHERE key = ?1"#, params![key])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Clear ALL KV records.
    ///
    /// Use with care. This is often appropriate for:
    ///   • "Reset session" commands
    ///   • Testing and development
    pub fn clear(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(r#"DELETE FROM kv_memory"#, [])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    // ---------------------------------------------------------
    // EPISODIC MEMORY
    // ---------------------------------------------------------

    /// Store a new episodic event.
    ///
    /// Parameters:
    ///   • text   — the human-readable content of the event
    ///   • tags   — high-level labels (e.g. "user_utterance")
    ///   • source — where this came from (e.g. "shell", "core")
    pub fn remember_event(
        &self,
        text: &str,
        tags: &[&str],
        source: &str,
    ) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;

        let timestamp = Utc::now().to_rfc3339();
        let tags_json = serde_json::to_string(tags)
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        conn.execute(
            r#"
            INSERT INTO episodic_memory (timestamp_utc, text, tags_json, source)
            VALUES (?1, ?2, ?3, ?4)
            "#,
            params![timestamp, text, tags_json, source],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(conn.last_insert_rowid())
    }

    /// Convenience: record a simple system event without tags.
    ///
    /// This uses:
    ///   • tags   = ["system"]
    ///   • source = "core"
    pub fn remember_system_event(&self, text: &str) -> Result<i64, MemoryError> {
        self.remember_event(text, &["system"], "core")
    }

    /// Fetch the N most recent events, newest first.
    pub fn recent_events(&self, limit: usize) -> Result<Vec<EpisodicEvent>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, timestamp_utc, text, tags_json, source
                FROM episodic_memory
                ORDER BY id DESC
                LIMIT ?1
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                let id: i64 = row.get(0)?;
                let timestamp_utc: String = row.get(1)?;
                let text: String = row.get(2)?;
                let tags_json: String = row.get(3)?;
                let source: String = row.get(4)?;

                let tags_vec: Vec<String> =
                    serde_json::from_str(&tags_json).unwrap_or_else(|_| vec![]);

                Ok(EpisodicEvent {
                    id,
                    timestamp_utc,
                    text,
                    tags: tags_vec,
                    source,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(out)
    }

    /// Convenience: recent events filtered by source.
    ///
    /// Example:
    ///   • recent_events_for_source("shell", 10)
    pub fn recent_events_for_source(
        &self,
        source: &str,
        limit: usize,
    ) -> Result<Vec<EpisodicEvent>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, timestamp_utc, text, tags_json, source
                FROM episodic_memory
                WHERE source = ?1
                ORDER BY id DESC
                LIMIT ?2
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map(params![source, limit as i64], |row| {
                let id: i64 = row.get(0)?;
                let timestamp_utc: String = row.get(1)?;
                let text: String = row.get(2)?;
                let tags_json: String = row.get(3)?;
                let source: String = row.get(4)?;

                let tags_vec: Vec<String> =
                    serde_json::from_str(&tags_json).unwrap_or_else(|_| vec![]);

                Ok(EpisodicEvent {
                    id,
                    timestamp_utc,
                    text,
                    tags: tags_vec,
                    source,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(out)
    }
    
    self.memory.dump_events_json()

    // ---------------------------------------------------------
    // INTERNAL DB HELPERS
    // ---------------------------------------------------------

    /// Open a SQLite connection to the underlying memory.db file.
    fn open_conn(&self) -> Result<Connection, MemoryError> {
        Connection::open(self.db_path.as_ref())
            .map_err(|e| MemoryError::OpenDbFailed(e.to_string()))
    }

    /// Create tables if they do not exist yet.
    ///
    /// NOTE: This does not perform schema migrations. During
    /// early development it is safe to delete memory.db and
    /// let this function recreate it.
    fn init_tables(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS kv_memory (
                key        TEXT PRIMARY KEY,
                value      TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS episodic_memory (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp_utc TEXT NOT NULL,
                text          TEXT NOT NULL,
                tags_json     TEXT NOT NULL,
                source        TEXT NOT NULL
            );
            "#,
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }
}

// -------------------------------------------------------------
// OS DIRECTORY HELPERS
// -------------------------------------------------------------

/// Resolve the appropriate location for memory.db based
/// on the host operating system.
///
/// On Linux this maps to:
///   ~/.local/share/talkos/memory.db
fn resolve_db_path() -> Result<PathBuf, MemoryError> {
    let base_dir = dirs::data_dir().ok_or(MemoryError::DataDirUnavailable)?;
    let talkos_dir = base_dir.join("talkos");

    ensure_dir_exists(&talkos_dir)?;
    Ok(talkos_dir.join("memory.db"))
}

/// Ensure the directory at `path` exists, creating parents
/// as needed.
fn ensure_dir_exists(path: &Path) -> Result<(), MemoryError> {
    if !path.exists() {
        fs::create_dir_all(path)
            .map_err(|e| MemoryError::OpenDbFailed(e.to_string()))?;
    }
    Ok(())
}
