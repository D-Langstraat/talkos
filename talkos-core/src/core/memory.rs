// -------------------------------------------------------------
// File: talkos-core/src/core/memory.rs
// -------------------------------------------------------------
// TalkOS Memory Engine (v1.0 - SQLite-backed)
// -------------------------------------------------------------
//
// SQLite-backed durable memory engine for TalkOS Core.
//
// This subsystem provides:
//   • Key/value memory (prefs + state)
//   • Episodic memory (timestamped events)
//   • Automatic creation of memory.db in OS data directory
//
// OS storage location:
//   Windows: %APPDATA%/talkos/memory.db
//   Linux:   ~/.local/share/talkos/memory.db
//   macOS:   ~/Library/Application Support/talkos/memory.db
//
// -------------------------------------------------------------

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// High-level memory errors.
#[derive(Debug)]
pub enum MemoryError {
    OpenDbFailed(String),
    SqlFailed(String),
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

/// A single episodic memory entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodicEvent {
    pub id: i64,
    pub timestamp_utc: String, // STORED AS STRING FOR SERIALIZATION SAFETY
    pub text: String,
    pub tags: Vec<String>,
    pub source: String,
}

/// Main memory engine type.
#[derive(Clone)]
pub struct MemoryCache {
    db_path: Arc<PathBuf>,
}

impl MemoryCache {
    /// Create or initialize a new memory engine.
    pub fn new() -> Result<Self, MemoryError> {
        let db_path = resolve_db_path()?;
        let engine = MemoryCache {
            db_path: Arc::new(db_path),
        };

        engine.init_tables()?;
        Ok(engine)
    }

    // ---------------------------------------------------------
    // KV MEMORY
    // ---------------------------------------------------------

    /// Store a KV entry.
    pub fn set(&self, key: &str, value: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(
            r#"
            INSERT INTO kv_memory (key, value)
            VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            "#,
            params![key, value],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Get a KV entry.
    pub fn get(&self, key: &str) -> Result<Option<String>, MemoryError> {
        let conn = self.open_conn()?;

        let value: Option<String> = conn
            .query_row(
                r#"SELECT value FROM kv_memory WHERE key = ?1"#,
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(value)
    }

    /// Delete one key.
    pub fn delete(&self, key: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(r#"DELETE FROM kv_memory WHERE key = ?1"#, params![key])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Clear all KV memory.
    pub fn clear(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(r#"DELETE FROM kv_memory"#, [])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Dump all KV entries.
    pub fn all_kv(&self) -> Result<HashMap<String, String>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(r#"SELECT key, value FROM kv_memory"#)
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

    // ---------------------------------------------------------
    // EPISODIC MEMORY (events)
    // ---------------------------------------------------------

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

    // ---------------------------------------------------------
    // INTERNAL HELPERS
    // ---------------------------------------------------------

    fn open_conn(&self) -> Result<Connection, MemoryError> {
        Connection::open(self.db_path.as_ref())
            .map_err(|e| MemoryError::OpenDbFailed(e.to_string()))
    }

    fn init_tables(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS kv_memory (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS episodic_memory (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp_utc TEXT NOT NULL,
                text TEXT NOT NULL,
                tags_json TEXT NOT NULL,
                source TEXT NOT NULL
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

fn resolve_db_path() -> Result<PathBuf, MemoryError> {
    let base_dir = dirs::data_dir().ok_or(MemoryError::DataDirUnavailable)?;
    let talkos_dir = base_dir.join("talkos");

    ensure_dir_exists(&talkos_dir)?;
    Ok(talkos_dir.join("memory.db"))
}

fn ensure_dir_exists(path: &Path) -> Result<(), MemoryError> {
    if !path.exists() {
        fs::create_dir_all(path)
            .map_err(|e| MemoryError::OpenDbFailed(e.to_string()))?;
    }
    Ok(())
}
