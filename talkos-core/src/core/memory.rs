// -------------------------------------------------------------
// File: talkos-core/src/core/memory.rs
// -------------------------------------------------------------
// TalkOS Memory Engine (v3.0 - With Conversation Branching)
// -------------------------------------------------------------
//
// This subsystem provides:
//   - Timestamped key/value memory (prefs, state, config)
//   - Episodic memory (events, logs, experiences)
//   - CONVERSATION PERSISTENCE (sessions & messages)
//   - CONVERSATION BRANCHING (fork, tree navigation)
//   - Durable, local storage across restarts
//
// Design goals:
//   - Small, predictable API surface
//   - Easy to call from the router, shell, and skills runtime
//   - All failures bubble up as MemoryError (never panic)
//
// OS storage location (dev targets):
//   - Linux:   ~/.local/share/talkos/memory.db
//   - Windows: %APPDATA%/talkos/memory.db
//   - macOS:   ~/Library/Application Support/talkos/memory.db
//
// CONVERSATION PERSISTENCE:
//   - conversations table: tracks conversation sessions
//   - conversation_messages table: stores individual messages
//   - Automatic title generation from first user message
//   - Active/archived conversation tracking
//
// CONVERSATION BRANCHING (NEW in v3.0):
//   - Fork conversations to explore alternatives
//   - Parent-child relationship tracking
//   - Conversation tree navigation
//   - Branch naming and organization
//
// NOTE:
//   This engine is intentionally synchronous and simple. Higher
//   layers (like async skills runtimes) can wrap it if needed.
// -------------------------------------------------------------

use super::chat_name::{self, NamedBy};
use super::chat_pictures;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// Whether SQLite itself says that this file is no database, or a broken one.
/// Any other trouble, like no right to read it, is not that.
pub fn is_damaged(place: &std::path::Path) -> bool {
    use rusqlite::{Connection, ErrorCode, OpenFlags};
    if !place.is_file() {
        return false;
    }
    let look = || -> rusqlite::Result<i64> {
        let db = Connection::open_with_flags(place, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))
    };
    let broken = [ErrorCode::DatabaseCorrupt, ErrorCode::NotADatabase];
    look().is_err_and(|e| e.sqlite_error_code().is_some_and(|c| broken.contains(&c)))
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
///   - User utterances
///   - System log breadcrumbs
///   - Important state changes
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodicEvent {
    pub id: i64,
    pub timestamp_utc: String,
    pub text: String,
    pub tags: Vec<String>,
    pub source: String,
}

// -------------------------------------------------------------
// Conversation Types
// -------------------------------------------------------------

/// A conversation session
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conversation {
    pub id: i64,
    pub created_at: String,
    pub updated_at: String,
    pub is_active: bool,
    pub title: Option<String>,
    pub message_count: i64,
    // Branching fields (NEW in v3.0)
    pub parent_id: Option<i64>,
    pub branch_point_message_id: Option<i64>,
    pub branch_name: Option<String>,
}

/// A single message in a conversation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationMessage {
    pub id: i64,
    pub conversation_id: i64,
    pub role: String, // "user" or "assistant"
    pub message: String,
    pub timestamp: String,
    pub token_count: i64,
    /// Which model in the cloud wrote it, if one did.
    pub cloud: Option<String>,
    /// What was shown with it, as the assistant wrote it down.
    pub things: Option<String>,
}

// -------------------------------------------------------------
// Conversation Branching Types (NEW in v3.0)
// -------------------------------------------------------------

/// A branch in the conversation tree
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationBranch {
    pub conversation: Conversation,
    pub branch_depth: usize,
    pub children: Vec<i64>, // IDs of child branches
}

/// A complete conversation tree
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationTree {
    pub root_id: i64,
    pub branches: Vec<ConversationBranch>,
}

// -------------------------------------------------------------
// MemoryCache
// -------------------------------------------------------------

/// MemoryCache is the main API that other parts of TalkOS use.
///
/// It wraps a SQLite database file and exposes:
///   - timestamped KV storage
///   - episodic event logging
///   - conversation persistence
///   - conversation branching (NEW in v3.0)
#[derive(Clone)]
pub struct MemoryCache {
    db_path: Arc<PathBuf>,
}

/// A chat that was had somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct OldChat {
    /// What it was called there, so it never comes in twice.
    pub id: String,
    pub title: String,
    pub messages: Vec<OldMessage>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OldMessage {
    pub role: &'static str,
    pub text: String,
    /// RFC 3339, in UTC.
    pub when: String,
}

impl MemoryCache {
    /// Construct a new MemoryCache instance and ensure that
    /// all required tables exist.
    ///
    /// Steps:
    ///   - Resolve OS-appropriate data directory
    ///   - Ensure talkos/ directory exists
    ///   - Create memory.db if missing
    ///   - Initialize tables
    ///
    /// A database that is damaged can't be opened again, and then nothing would
    /// start any more. So it's moved aside, a new one begins, and they hear
    /// that. One that only somebody else is using right now stays where it is.
    pub fn new() -> Result<Self, MemoryError> {
        let place = resolve_db_path()?;
        Self::at(place.clone()).or_else(|why| {
            if !is_damaged(&place) {
                return Err(why);
            }
            super::keep::put_a_database_aside(&place)
                .map_err(|e| MemoryError::OpenDbFailed(e.to_string()))?;
            Self::at(place)
        })
    }

    /// Open or create the database at a given place.
    pub fn at(db_path: PathBuf) -> Result<Self, MemoryError> {
        let engine = MemoryCache {
            db_path: Arc::new(db_path),
        };

        engine.init_tables()?;
        Ok(engine)
    }

    /// Where the database is, for tables that look after themselves.
    pub fn path(&self) -> &std::path::Path {
        &self.db_path
    }

    // -------------------------------------------------------------
    // Export: Full Episodic Memory Dump (JSON)
    // -------------------------------------------------------------
    //
    // This helper returns ALL episodic memory events as a single
    // JSON string. It is primarily used by system diagnostics,
    // developer tools, and future admin interfaces.
    //
    // The JSON shape is:
    //   [
    //     {
    //       "id": 1,
    //       "timestamp_utc": "...",
    //       "text": "...",
    //       "tags": ["..."],
    //       "source": "..."
    //     },
    //     ...
    //   ]
    //
    // NOTE:
    //   - This is intentionally a "dumb dump" - no filters,
    //     no pagination, no compression.
    //   - Higher layers (shell, router, skills runtime) can
    //     decide how much to display or how to filter.
    pub fn dump_events_json(&self) -> Result<String, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, timestamp_utc, text, tags_json, source
                FROM episodic_memory
                ORDER BY id ASC
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map([], |row| {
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
        for r in rows {
            out.push(r.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        serde_json::to_string_pretty(&out).map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    // -------------------------------------------------------------
    // INTERNAL: Open SQLite connection
    // -------------------------------------------------------------
    //
    // All database operations flow through this helper so we have
    // a single consistent error path. Keeps higher-level memory
    // functions simple and predictable.
    fn open_conn(&self) -> Result<Connection, MemoryError> {
        let open = || {
            let conn = Connection::open(self.db_path.as_ref())?;
            // The service and the shell can be open at the same time.
            conn.busy_timeout(std::time::Duration::from_secs(5))?;
            // Deleted text is overwritten, not just marked as free.
            conn.pragma_update(None, "secure_delete", true)?;
            Ok(conn)
        };
        open().map_err(|e: rusqlite::Error| MemoryError::OpenDbFailed(e.to_string()))
    }

    // ---------------------------------------------------------
    // KV MEMORY (with timestamps)
    // ---------------------------------------------------------

    /// Insert or update a KV record with creation + update timestamps.
    ///
    /// New key:
    ///   - created_at = now
    ///   - updated_at = now
    ///
    /// Existing key:
    ///   - created_at unchanged
    ///   - updated_at overwritten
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
    pub fn get_value(&self, key: &str) -> Result<Option<String>, MemoryError> {
        self.get(key).map(|opt| opt.map(|entry| entry.value))
    }

    /// Return true if a key exists.
    pub fn exists(&self, key: &str) -> Result<bool, MemoryError> {
        self.get(key).map(|opt| opt.is_some())
    }

    /// Set only if key does not already exist.
    pub fn set_if_absent(&self, key: &str, value: &str) -> Result<bool, MemoryError> {
        if self.exists(key)? {
            return Ok(false);
        }

        self.set(key, value)?;
        Ok(true)
    }

    /// Return all KV entries (value-only version).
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
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut out = HashMap::new();
        for row in rows {
            let (k, v) = row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
            out.insert(k, v);
        }

        Ok(out)
    }

    /// Dump all KV entries with timestamps, newest first.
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
    pub fn clear(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;

        conn.execute(r#"DELETE FROM kv_memory"#, [])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    // ---------------------------------------------------------
    // EPISODIC MEMORY
    // ---------------------------------------------------------

    /// Store a new episodic memory event.
    pub fn remember_event(
        &self,
        text: &str,
        tags: &[&str],
        source: &str,
    ) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;

        let timestamp = Utc::now().to_rfc3339();
        let tags_json =
            serde_json::to_string(tags).map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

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

    /// Convenience: record a simple system event with tag "system".
    pub fn remember_system_event(&self, text: &str) -> Result<i64, MemoryError> {
        self.remember_event(text, &["system"], "core")
    }

    /// Fetch N most recent episodic events.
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

    /// Fetch recent events filtered by source.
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

    // ---------------------------------------------------------
    // CONVERSATION PERSISTENCE
    // ---------------------------------------------------------

    /// Create a new conversation session
    pub fn create_conversation(&self) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;
        let now = Utc::now().to_rfc3339();

        conn.execute(
            r#"
            INSERT INTO conversations
            (created_at, updated_at, is_active, message_count, parent_id, branch_point_message_id, branch_name)
            VALUES (?1, ?2, 1, 0, NULL, NULL, NULL)
            "#,
            params![now, now],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(conn.last_insert_rowid())
    }

    /// Get the active conversation, or create one if none exists
    pub fn get_or_create_active_conversation(&self) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;

        // Try to find active conversation
        let active_id: Option<i64> = conn
            .query_row(
                r#"
                SELECT id FROM conversations
                WHERE is_active = 1
                ORDER BY updated_at DESC
                LIMIT 1
                "#,
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        match active_id {
            Some(id) => Ok(id),
            None => self.create_conversation(),
        }
    }

    /// Add a message to a conversation
    pub fn add_conversation_message(
        &self,
        conversation_id: i64,
        role: &str,
        message: &str,
        token_count: usize,
    ) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;
        let now = Utc::now().to_rfc3339();

        // Insert message
        conn.execute(
            r#"
            INSERT INTO conversation_messages
            (conversation_id, role, message, timestamp, token_count)
            VALUES (?1, ?2, ?3, ?4, ?5)
            "#,
            params![conversation_id, role, message, now, token_count as i64],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let message_id = conn.last_insert_rowid();

        // Update conversation metadata
        conn.execute(
            r#"
            UPDATE conversations
            SET updated_at = ?1,
                message_count = message_count + 1
            WHERE id = ?2
            "#,
            params![now, conversation_id],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Auto-generate title from first user message if needed
        if role == "user" {
            self.maybe_set_conversation_title(conversation_id)?;
        }

        Ok(message_id)
    }

    /// Pictures and files that came with this message.
    pub fn showed(&self, message: i64, things: &str) -> Result<(), MemoryError> {
        self.open_conn()?
            .execute(
                "update conversation_messages set things = ?1 where id = ?2",
                params![things, message],
            )
            .map(|_| ())
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// The cloud wrote this message.
    pub fn came_from_the_cloud(&self, message: i64, model: &str) -> Result<(), MemoryError> {
        self.open_conn()?
            .execute(
                "update conversation_messages set cloud = ?1 where id = ?2",
                params![model, message],
            )
            .map(|_| ())
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Load all messages for a conversation
    pub fn load_conversation_messages(
        &self,
        conversation_id: i64,
    ) -> Result<Vec<ConversationMessage>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, conversation_id, role, message, timestamp, token_count, cloud, things
                FROM conversation_messages
                WHERE conversation_id = ?1
                ORDER BY id ASC
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map(params![conversation_id], |row| {
                Ok(ConversationMessage {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    role: row.get(2)?,
                    message: row.get(3)?,
                    timestamp: row.get(4)?,
                    token_count: row.get(5)?,
                    cloud: row.get(6)?,
                    things: row.get(7)?,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut messages = Vec::new();
        for row in rows {
            messages.push(row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(messages)
    }

    /// What the person said with this word in it, oldest first, and when.
    pub fn said_with(&self, word: &str) -> Result<Vec<(i64, String)>, MemoryError> {
        let conn = self.open_conn()?;
        let read = || -> rusqlite::Result<Vec<(i64, String)>> {
            conn.prepare(
                "SELECT timestamp, message FROM conversation_messages
                 WHERE role = 'user' AND instr(lower(message), lower(?1)) > 0
                 ORDER BY id DESC LIMIT 200",
            )?
            .query_map([word], |row| {
                let when: String = row.get(0)?;
                let when = chrono::DateTime::parse_from_rfc3339(&when);
                Ok((when.map_or(0, |at| at.timestamp_millis()), row.get(1)?))
            })?
            .collect()
        };
        let mut said = read().map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        said.reverse();
        Ok(said)
    }

    /// Some messages of a chat, counted from 1, both ends with them.
    pub fn messages_between(
        &self,
        chat: i64,
        first: usize,
        last: usize,
    ) -> Result<Vec<ConversationMessage>, MemoryError> {
        let conn = self.open_conn()?;
        let read = || -> rusqlite::Result<Vec<ConversationMessage>> {
            conn.prepare(
                "SELECT id, conversation_id, role, message, timestamp, token_count, cloud, things
                 FROM conversation_messages WHERE conversation_id = ?1
                 ORDER BY id LIMIT ?2 OFFSET ?3",
            )?
            .query_map(
                params![
                    chat,
                    (last + 1).saturating_sub(first) as i64,
                    first.saturating_sub(1) as i64
                ],
                |row| {
                    Ok(ConversationMessage {
                        id: row.get(0)?,
                        conversation_id: row.get(1)?,
                        role: row.get(2)?,
                        message: row.get(3)?,
                        timestamp: row.get(4)?,
                        token_count: row.get(5)?,
                        cloud: row.get(6)?,
                        things: row.get(7)?,
                    })
                },
            )?
            .collect()
        };
        read().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Everything they said between these times, in milliseconds: the chat, the
    /// place in it counted from 1, and when.
    pub fn said_between(&self, from: i64, to: i64) -> Result<Vec<(i64, usize, i64)>, MemoryError> {
        let conn = self.open_conn()?;
        let read = || -> rusqlite::Result<Vec<(i64, usize, String)>> {
            conn.prepare(
                "SELECT conversation_id, nth, timestamp FROM (
                     SELECT conversation_id, role, timestamp, ROW_NUMBER()
                     OVER (PARTITION BY conversation_id ORDER BY id) AS nth
                     FROM conversation_messages)
                 WHERE role = 'user'",
            )?
            .query_map([], |row| {
                Ok((row.get(0)?, row.get::<_, i64>(1)? as usize, row.get(2)?))
            })?
            .collect()
        };
        let all = read().map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        let mut within: Vec<(i64, usize, i64)> = all
            .into_iter()
            .filter_map(|(chat, nth, when)| {
                let at = chrono::DateTime::parse_from_rfc3339(&when).ok()?;
                Some((chat, nth, at.timestamp_millis()))
            })
            .filter(|(_, _, at)| (from..to).contains(at))
            .collect();
        within.sort_by_key(|(_, _, at)| *at);
        Ok(within)
    }

    /// Remove a wording from every stored message and title. The messages stay,
    /// so the rest of each conversation still reads in order.
    pub fn erase_text(&self, text: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let erase = || -> rusqlite::Result<()> {
            conn.execute(
                "UPDATE conversation_messages SET message = '[forgotten]'
                 WHERE instr(lower(message), lower(?1)) > 0",
                [text],
            )?;
            conn.execute(
                "UPDATE conversations SET title = NULL WHERE instr(lower(title), lower(?1)) > 0",
                [text],
            )?;
            conn.execute(
                "DELETE FROM episodic_memory WHERE instr(lower(text), lower(?1)) > 0",
                [text],
            )?;
            erase_from_things(&conn, text)
        };
        erase().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Conversations that gained a message after the one with this id.
    pub fn conversations_with_messages_after(&self, id: i64) -> Result<Vec<i64>, MemoryError> {
        self.ids(
            "SELECT DISTINCT conversation_id FROM conversation_messages
             WHERE id > ?1 ORDER BY conversation_id",
            params![id],
        )
    }

    /// Every conversation that still exists.
    pub fn conversation_ids(&self) -> Result<Vec<i64>, MemoryError> {
        self.ids("SELECT id FROM conversations ORDER BY id", params![])
    }

    fn ids(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<i64>, MemoryError> {
        let conn = self.open_conn()?;
        let read = || -> rusqlite::Result<Vec<i64>> {
            conn.prepare(sql)?.query_map(args, |r| r.get(0))?.collect()
        };
        read().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Archive the current active conversation and start a new one
    pub fn archive_active_conversation(&self) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;

        // Mark all active conversations as inactive
        conn.execute(
            r#"UPDATE conversations SET is_active = 0 WHERE is_active = 1"#,
            [],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Create new conversation
        self.create_conversation()
    }

    /// Get conversation metadata
    pub fn get_conversation(
        &self,
        conversation_id: i64,
    ) -> Result<Option<Conversation>, MemoryError> {
        let conn = self.open_conn()?;

        let result = conn
            .query_row(
                r#"
                SELECT id, created_at, updated_at, is_active, title, message_count,
                       parent_id, branch_point_message_id, branch_name
                FROM conversations
                WHERE id = ?1
                "#,
                params![conversation_id],
                |row| {
                    Ok(Conversation {
                        id: row.get(0)?,
                        created_at: row.get(1)?,
                        updated_at: row.get(2)?,
                        is_active: row.get::<_, i64>(3)? == 1,
                        title: row.get(4)?,
                        message_count: row.get(5)?,
                        parent_id: row.get(6)?,
                        branch_point_message_id: row.get(7)?,
                        branch_name: row.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(result)
    }

    /// List recent conversations
    pub fn list_conversations(&self, limit: usize) -> Result<Vec<Conversation>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, created_at, updated_at, is_active, title, message_count,
                       parent_id, branch_point_message_id, branch_name
                FROM conversations
                ORDER BY updated_at DESC
                LIMIT ?1
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    updated_at: row.get(2)?,
                    is_active: row.get::<_, i64>(3)? == 1,
                    title: row.get(4)?,
                    message_count: row.get(5)?,
                    parent_id: row.get(6)?,
                    branch_point_message_id: row.get(7)?,
                    branch_name: row.get(8)?,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut conversations = Vec::new();
        for row in rows {
            conversations.push(row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(conversations)
    }

    /// Delete a conversation and all its messages
    pub fn delete_conversation(&self, conversation_id: i64) -> Result<(), MemoryError> {
        let pictures = self.chat_pictures(Some(&[conversation_id]))?;
        let conn = self.open_conn()?;

        // CASCADE delete will handle messages automatically
        conn.execute(
            r#"DELETE FROM conversations WHERE id = ?1"#,
            params![conversation_id],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        chat_pictures::delete(&pictures);

        Ok(())
    }

    /// Delete conversations with all that belongs to them. A copy brought in
    /// from elsewhere can be read again afterwards.
    pub fn delete_conversations(&self, ids: &[i64]) -> Result<(), MemoryError> {
        let pictures = self.chat_pictures(Some(ids))?;
        let mut conn = self.open_conn()?;
        let mut delete = || -> rusqlite::Result<()> {
            let tx = conn.transaction()?;
            for id in ids {
                tx.execute(
                    "DELETE FROM conversation_messages WHERE conversation_id = ?1",
                    [id],
                )?;
                tx.execute("DELETE FROM old_chats WHERE conversation_id = ?1", [id])?;
                tx.execute("DELETE FROM timeline WHERE chat = ?1", [id])?;
                tx.execute("DELETE FROM conversations WHERE id = ?1", [id])?;
            }
            tx.commit()
        };
        delete().map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        chat_pictures::delete(&pictures);
        Ok(())
    }

    /// The copies of pictures that belong to these chats, or to any.
    pub fn chat_pictures(&self, of: Option<&[i64]>) -> Result<Vec<PathBuf>, MemoryError> {
        let conn = self.open_conn()?;
        let read = || -> rusqlite::Result<Vec<PathBuf>> {
            let mut ask = conn.prepare(
                "SELECT conversation_id, things FROM conversation_messages
                 WHERE role = 'user' AND things IS NOT NULL",
            )?;
            let all = ask.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut pictures = Vec::new();
            for one in all {
                let (chat, things) = one?;
                if of.is_none_or(|ids| ids.contains(&chat)) {
                    pictures.extend(chat_pictures::named_in(&things));
                }
            }
            Ok(pictures)
        };
        read().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Add finished chats from somewhere else, with their own dates. Says how
    /// many were new: a chat that came in before is left as it is.
    pub fn add_old_chats(&self, chats: &[OldChat]) -> Result<usize, MemoryError> {
        let mut conn = self.open_conn()?;
        let mut add = || -> rusqlite::Result<usize> {
            let tx = conn.transaction()?;
            let mut new = 0;
            for chat in chats {
                let known = tx
                    .query_row("SELECT 1 FROM old_chats WHERE id = ?1", [&chat.id], |_| {
                        Ok(())
                    })
                    .optional()?
                    .is_some();
                let (Some(first), Some(last)) = (chat.messages.first(), chat.messages.last())
                else {
                    continue;
                };
                if known {
                    continue;
                }
                tx.execute(
                    "INSERT INTO conversations
                     (created_at, updated_at, is_active, title, message_count)
                     VALUES (?1, ?2, 0, ?3, ?4)",
                    params![
                        first.when,
                        last.when,
                        chat.title,
                        chat.messages.len() as i64
                    ],
                )?;
                let conversation = tx.last_insert_rowid();
                let title = format!("An old chat called \"{}\".", chat.title);
                let messages = chat
                    .messages
                    .iter()
                    .map(|m| (m.role, m.text.as_str(), m.when.as_str()))
                    // It stands in for a summary, so that none has to be made.
                    .chain([("summary", title.as_str(), last.when.as_str())]);
                for (role, text, when) in messages {
                    tx.execute(
                        "INSERT INTO conversation_messages
                         (conversation_id, role, message, timestamp, token_count)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![conversation, role, text, when, (text.len() / 4) as i64],
                    )?;
                }
                tx.execute(
                    "INSERT INTO old_chats (id, conversation_id) VALUES (?1, ?2)",
                    params![chat.id, conversation],
                )?;
                new += 1;
            }
            tx.commit()?;
            Ok(new)
        };
        add().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Whether this chat came in from a file.
    pub fn is_from_elsewhere(&self, conversation: i64) -> bool {
        let found = self.ids(
            "SELECT conversation_id FROM old_chats WHERE conversation_id = ?1",
            params![conversation],
        );
        found.is_ok_and(|found| !found.is_empty())
    }

    /// Delete every chat that came from somewhere else, and say which.
    pub fn forget_old_chats(&self) -> Result<Vec<i64>, MemoryError> {
        let gone = self.ids(
            "SELECT conversation_id FROM old_chats ORDER BY conversation_id",
            params![],
        )?;
        let conn = self.open_conn()?;
        conn.execute_batch(
            "BEGIN;
             DELETE FROM conversation_messages
             WHERE conversation_id IN (SELECT conversation_id FROM old_chats);
             DELETE FROM conversations
             WHERE id IN (SELECT conversation_id FROM old_chats);
             DELETE FROM old_chats;
             COMMIT;",
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        Ok(gone)
    }

    /// Call a chat after the first thing in it that says what it is about.
    fn maybe_set_conversation_title(&self, conversation_id: i64) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let failed = |e: rusqlite::Error| MemoryError::SqlFailed(e.to_string());
        let has_title: bool = conn
            .query_row(
                "SELECT title IS NOT NULL FROM conversations WHERE id = ?1",
                params![conversation_id],
                |row| row.get(0),
            )
            .map_err(failed)?;
        if has_title {
            return Ok(());
        }
        let mut statement = conn
            .prepare(
                "SELECT message FROM conversation_messages
                 WHERE conversation_id = ?1 AND role = 'user'
                 ORDER BY id ASC LIMIT 50",
            )
            .map_err(failed)?;
        let said = statement
            .query_map(params![conversation_id], |row| row.get::<_, String>(0))
            .map_err(failed)?;
        let title = said.flatten().find_map(|text| chat_name::guess(&text));
        if let Some(title) = title {
            conn.execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![title, conversation_id],
            )
            .map_err(failed)?;
        }
        Ok(())
    }

    /// A better first guess, which leaves the naming to others.
    pub fn guess_again(&self, id: i64, title: &str) -> Result<(), MemoryError> {
        self.open_conn()?
            .execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2
                 AND id NOT IN (SELECT conversation_id FROM chat_names)",
                params![title, id],
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        Ok(())
    }

    /// Give a chat a name. What the user called it is never replaced by what
    /// a model would call it.
    pub fn name_chat(&self, id: i64, name: &str, by: NamedBy) -> Result<(), MemoryError> {
        if by == NamedBy::Model && self.chat_named(id)?.is_some_and(|(by, _)| by == "user") {
            return Ok(());
        }
        let conn = self.open_conn()?;
        let write = || -> rusqlite::Result<()> {
            conn.execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![name, id],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO chat_names (conversation_id, named_by, said)
                 SELECT id, ?1, message_count FROM conversations WHERE id = ?2",
                params![by.as_str(), id],
            )?;
            Ok(())
        };
        write().map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    /// Who named a chat, and how much had been said by then. `None` while it
    /// only has the first guess.
    pub fn chat_named(&self, id: i64) -> Result<Option<(String, i64)>, MemoryError> {
        self.open_conn()?
            .query_row(
                "SELECT named_by, said FROM chat_names WHERE conversation_id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))
    }

    // ---------------------------------------------------------
    // CONVERSATION BRANCHING (NEW in v3.0)
    // ---------------------------------------------------------

    /// Fork a conversation from a specific message point
    /// Creates a new branch with messages copied up to the fork point
    pub fn fork_conversation(
        &self,
        parent_conversation_id: i64,
        branch_from_message_id: Option<i64>,
        branch_name: Option<String>,
    ) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;
        let now = Utc::now().to_rfc3339();

        // Get the branch point (last message if not specified)
        let branch_point = match branch_from_message_id {
            Some(id) => id,
            None => {
                // Get last message ID from parent conversation
                conn.query_row(
                    "SELECT id FROM conversation_messages
                     WHERE conversation_id = ?1
                     ORDER BY id DESC LIMIT 1",
                    params![parent_conversation_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| MemoryError::SqlFailed(e.to_string()))?
                .unwrap_or(0)
            }
        };

        // Deactivate all conversations
        conn.execute("UPDATE conversations SET is_active = 0", [])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Create new conversation as a branch
        conn.execute(
            r#"
            INSERT INTO conversations
            (created_at, updated_at, is_active, parent_id, branch_point_message_id, branch_name, message_count, title)
            VALUES (?1, ?2, 1, ?3, ?4, ?5, 0, NULL)
            "#,
            params![now, now, parent_conversation_id, branch_point, branch_name],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let new_conversation_id = conn.last_insert_rowid();

        // Copy messages up to branch point
        if branch_point > 0 {
            conn.execute(
                r#"
                INSERT INTO conversation_messages (conversation_id, role, message, timestamp, token_count)
                SELECT ?1, role, message, ?2, token_count
                FROM conversation_messages
                WHERE conversation_id = ?3 AND id <= ?4
                ORDER BY id
                "#,
                params![new_conversation_id, now, parent_conversation_id, branch_point],
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

            // Update message count
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM conversation_messages WHERE conversation_id = ?1",
                    params![new_conversation_id],
                    |row| row.get(0),
                )
                .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

            conn.execute(
                "UPDATE conversations SET message_count = ?1 WHERE id = ?2",
                params![count, new_conversation_id],
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        }

        Ok(new_conversation_id)
    }

    /// Switch active conversation (deactivate current, activate target)
    pub fn switch_to_conversation(&self, conversation_id: i64) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let now = Utc::now().to_rfc3339();

        // Verify conversation exists
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations WHERE id = ?1)",
                params![conversation_id],
                |row| row.get(0),
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        if !exists {
            return Err(MemoryError::SqlFailed(format!(
                "Conversation {} does not exist",
                conversation_id
            )));
        }

        // Deactivate all conversations
        conn.execute("UPDATE conversations SET is_active = 0", [])
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Activate target conversation and update timestamp
        conn.execute(
            "UPDATE conversations SET is_active = 1, updated_at = ?1 WHERE id = ?2",
            params![now, conversation_id],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Get all child branches of a conversation
    pub fn get_conversation_branches(
        &self,
        parent_id: i64,
    ) -> Result<Vec<Conversation>, MemoryError> {
        let conn = self.open_conn()?;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT id, created_at, updated_at, is_active, title, message_count,
                       parent_id, branch_point_message_id, branch_name
                FROM conversations
                WHERE parent_id = ?1
                ORDER BY created_at DESC
                "#,
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let rows = stmt
            .query_map(params![parent_id], |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    updated_at: row.get(2)?,
                    is_active: row.get::<_, i64>(3)? == 1,
                    title: row.get(4)?,
                    message_count: row.get(5)?,
                    parent_id: row.get(6)?,
                    branch_point_message_id: row.get(7)?,
                    branch_name: row.get(8)?,
                })
            })
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        let mut branches = Vec::new();
        for row in rows {
            branches.push(row.map_err(|e| MemoryError::SqlFailed(e.to_string()))?);
        }

        Ok(branches)
    }

    /// Get the root conversation (traverse up the parent chain)
    pub fn get_root_conversation(&self, conversation_id: i64) -> Result<i64, MemoryError> {
        let conn = self.open_conn()?;

        let mut current_id = conversation_id;
        let mut depth = 0;
        const MAX_DEPTH: usize = 100; // Prevent infinite loops

        loop {
            if depth >= MAX_DEPTH {
                return Err(MemoryError::SqlFailed(
                    "Max tree depth exceeded".to_string(),
                ));
            }

            let parent_id: Option<i64> = conn
                .query_row(
                    "SELECT parent_id FROM conversations WHERE id = ?1",
                    params![current_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| MemoryError::SqlFailed(e.to_string()))?
                .flatten();

            match parent_id {
                Some(parent) => {
                    current_id = parent;
                    depth += 1;
                }
                None => return Ok(current_id),
            }
        }
    }

    /// Get the entire conversation tree starting from a root conversation
    pub fn get_conversation_tree(&self, root_id: i64) -> Result<ConversationTree, MemoryError> {
        let mut branches = Vec::new();

        // Recursive helper function
        fn collect_branches(
            cache: &MemoryCache,
            conversation_id: i64,
            depth: usize,
            branches: &mut Vec<ConversationBranch>,
        ) -> Result<(), MemoryError> {
            const MAX_DEPTH: usize = 50;
            if depth >= MAX_DEPTH {
                return Err(MemoryError::SqlFailed(
                    "Max tree depth exceeded".to_string(),
                ));
            }

            let conversation = cache
                .get_conversation(conversation_id)?
                .ok_or_else(|| MemoryError::SqlFailed("Conversation not found".to_string()))?;

            let children_convos = cache.get_conversation_branches(conversation_id)?;
            let child_ids: Vec<i64> = children_convos.iter().map(|c| c.id).collect();

            branches.push(ConversationBranch {
                conversation,
                branch_depth: depth,
                children: child_ids.clone(),
            });

            for child_id in child_ids {
                collect_branches(cache, child_id, depth + 1, branches)?;
            }

            Ok(())
        }

        collect_branches(self, root_id, 0, &mut branches)?;

        Ok(ConversationTree { root_id, branches })
    }

    // ---------------------------------------------------------
    // CHARACTER SETTINGS
    // ---------------------------------------------------------

    /// Load character settings from database
    pub fn load_character_settings(
        &self,
    ) -> Result<crate::core::characters::CharacterSettings, MemoryError> {
        let conn = self.open_conn()?;

        let result = conn
            .query_row(
                r#"
            SELECT active_character, humor_override, verbosity_override,
                   directness_override, energy_override, proactivity_override,
                   no_jokes, serious_mode, temp_instructions
            FROM character_settings
            WHERE user_id = 1
            "#,
                [],
                |row| {
                    Ok(crate::core::characters::CharacterSettings {
                        active_character: row.get(0)?,
                        humor_override: row.get(1)?,
                        verbosity_override: row.get(2)?,
                        directness_override: row.get(3)?,
                        energy_override: row.get(4)?,
                        proactivity_override: row.get(5)?,
                        no_jokes: row.get::<_, i64>(6)? != 0,
                        serious_mode: row.get::<_, i64>(7)? != 0,
                        temp_instructions: row.get(8)?,
                    })
                },
            )
            .optional()
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(result.unwrap_or_default())
    }

    /// Save character settings to database
    pub fn save_character_settings(
        &self,
        settings: &crate::core::characters::CharacterSettings,
    ) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let now = chrono::Utc::now().to_rfc3339();

        conn.execute(
            r#"
            UPDATE character_settings
            SET active_character = ?1,
                humor_override = ?2,
                verbosity_override = ?3,
                directness_override = ?4,
                energy_override = ?5,
                proactivity_override = ?6,
                no_jokes = ?7,
                serious_mode = ?8,
                temp_instructions = ?9,
                updated_at = ?10
            WHERE user_id = 1
            "#,
            params![
                &settings.active_character,
                settings.humor_override,
                settings.verbosity_override,
                settings.directness_override,
                settings.energy_override,
                settings.proactivity_override,
                if settings.no_jokes { 1 } else { 0 },
                if settings.serious_mode { 1 } else { 0 },
                &settings.temp_instructions,
                now,
            ],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Set active character
    pub fn set_active_character(&self, character_id: &str) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        let now = chrono::Utc::now().to_rfc3339();

        conn.execute(
            "UPDATE character_settings SET active_character = ?1, updated_at = ?2 WHERE user_id = 1",
            params![character_id, now],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(())
    }

    /// Toggle no_jokes mode
    pub fn toggle_no_jokes(&self) -> Result<bool, MemoryError> {
        let conn = self.open_conn()?;
        let now = chrono::Utc::now().to_rfc3339();

        // Get current value
        let current: bool = conn
            .query_row(
                "SELECT no_jokes FROM character_settings WHERE user_id = 1",
                [],
                |row| Ok(row.get::<_, i64>(0)? != 0),
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Toggle it
        let new_value = !current;
        conn.execute(
            "UPDATE character_settings SET no_jokes = ?1, updated_at = ?2 WHERE user_id = 1",
            params![if new_value { 1 } else { 0 }, now],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(new_value)
    }

    /// Toggle serious_mode
    pub fn toggle_serious_mode(&self) -> Result<bool, MemoryError> {
        let conn = self.open_conn()?;
        let now = chrono::Utc::now().to_rfc3339();

        // Get current value
        let current: bool = conn
            .query_row(
                "SELECT serious_mode FROM character_settings WHERE user_id = 1",
                [],
                |row| Ok(row.get::<_, i64>(0)? != 0),
            )
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Toggle it
        let new_value = !current;
        conn.execute(
            "UPDATE character_settings SET serious_mode = ?1, updated_at = ?2 WHERE user_id = 1",
            params![if new_value { 1 } else { 0 }, now],
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        Ok(new_value)
    }

    // ---------------------------------------------------------
    // INTERNAL DB HELPERS
    // ---------------------------------------------------------

    /// Initialize tables if they do not exist.
    ///
    /// NOTE: No migrations yet. In early development,
    /// deleting memory.db is safe.
    fn init_tables(&self) -> Result<(), MemoryError> {
        let conn = self.open_conn()?;
        conn.execute_batch(super::exec::journal::TABLE)
            .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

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

            CREATE TABLE IF NOT EXISTS conversations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                is_active INTEGER NOT NULL DEFAULT 1,
                title TEXT,
                message_count INTEGER NOT NULL DEFAULT 0,
                parent_id INTEGER DEFAULT NULL,
                branch_point_message_id INTEGER DEFAULT NULL,
                branch_name TEXT DEFAULT NULL,
                FOREIGN KEY (parent_id) REFERENCES conversations(id) ON DELETE SET NULL,
                FOREIGN KEY (branch_point_message_id) REFERENCES conversation_messages(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS conversation_messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id INTEGER NOT NULL,
                role TEXT NOT NULL,
                message TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                token_count INTEGER NOT NULL,
                FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS chat_names (
                conversation_id INTEGER PRIMARY KEY,
                named_by TEXT NOT NULL,
                said INTEGER NOT NULL,
                FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS old_chats (
                id TEXT PRIMARY KEY,
                conversation_id INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS character_settings (
                user_id INTEGER PRIMARY KEY DEFAULT 1,
                active_character TEXT NOT NULL DEFAULT 'paco',

                humor_override INTEGER,
                verbosity_override INTEGER,
                directness_override INTEGER,
                energy_override INTEGER,
                proactivity_override INTEGER,

                no_jokes INTEGER NOT NULL DEFAULT 0,
                serious_mode INTEGER NOT NULL DEFAULT 0,

                temp_instructions TEXT,

                updated_at TEXT NOT NULL
            );

            INSERT OR IGNORE INTO character_settings (user_id, active_character, updated_at)
            VALUES (1, 'paco', datetime('now'));

            CREATE INDEX IF NOT EXISTS idx_messages_conversation
            ON conversation_messages(conversation_id, id);

            CREATE INDEX IF NOT EXISTS idx_active_conversation
            ON conversations(is_active, updated_at DESC);
            "#,
        )
        .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;

        // Chats from before 0.5.8 don't know it.
        let has_it = conn
            .prepare("SELECT cloud FROM conversation_messages LIMIT 0")
            .is_ok();
        if !has_it {
            conn.execute_batch("alter table conversation_messages add column cloud TEXT")
                .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        }
        let shows = conn
            .prepare("SELECT things FROM conversation_messages LIMIT 0")
            .is_ok();
        if !shows {
            conn.execute_batch("alter table conversation_messages add column things TEXT")
                .map_err(|e| MemoryError::SqlFailed(e.to_string()))?;
        }

        Ok(())
    }
}

/// What stood under an answer said it as well: a list, a file, what a command
/// printed. Only the pieces with these words in them go, so the rest, like the
/// pictures of that chat, is still known.
fn erase_from_things(conn: &Connection, text: &str) -> rusqlite::Result<()> {
    let mut ask = conn.prepare(
        "SELECT id, things FROM conversation_messages
         WHERE instr(lower(things), lower(?1)) > 0",
    )?;
    let found = ask.query_map([as_in_json(text)], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    let found: Vec<(i64, String)> = found.collect::<Result<_, _>>()?;
    for (id, things) in found {
        let left = serde_json::from_str(&things).ok().map(|mut things| {
            forget_in(&mut things, &text.to_lowercase());
            things.to_string()
        });
        conn.execute(
            "UPDATE conversation_messages SET things = ?2 WHERE id = ?1",
            params![id, left],
        )?;
    }
    Ok(())
}

/// The way a text stands inside of JSON, without the quotes around it.
pub fn as_in_json(text: &str) -> String {
    let quoted = serde_json::Value::from(text).to_string();
    quoted[1..quoted.len() - 1].to_string()
}

fn forget_in(value: &mut serde_json::Value, low: &str) {
    use serde_json::Value;
    match value {
        Value::String(text) if text.to_lowercase().contains(low) => {
            *text = "[forgotten]".to_string()
        }
        Value::Array(all) => all.iter_mut().for_each(|one| forget_in(one, low)),
        Value::Object(all) => all.values_mut().for_each(|one| forget_in(one, low)),
        _ => {}
    }
}

// -------------------------------------------------------------
// OS DIRECTORY HELPERS
// -------------------------------------------------------------

/// Resolve filesystem path for memory.db.
fn resolve_db_path() -> Result<PathBuf, MemoryError> {
    ensure_dir_exists(&super::paths::data_dir())?;
    Ok(super::stores::at("memory.db"))
}

/// Ensure target directory exists, creating it if needed.
fn ensure_dir_exists(path: &Path) -> Result<(), MemoryError> {
    if !path.exists() {
        fs::create_dir_all(path).map_err(|e| MemoryError::OpenDbFailed(e.to_string()))?;
    }
    Ok(())
}
