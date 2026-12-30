// ============================================================================
// File: talkos-core/src/core/semantic_search/database.rs
// Module: Semantic Search Database
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps the search index in one SQLite file: the pieces of text ("chunks"),
// the vectors made from them, and what was known about each indexed file
// (ST-0201).
//
// The indexers for code, logs, history and chats write here, and the search
// service reads from here.
//
//   - Schema version: PRAGMA user_version holds it. An older file is brought
//     up to date step by step when it is opened, a newer one is refused.
//   - Chunk ids: a blake3 hash of where the chunk comes from, so indexing the
//     same place again replaces the row and never makes a second one.
//   - Vectors belong to their chunk by a foreign key. Deleting a chunk deletes
//     its vectors too, but only while PRAGMA foreign_keys is on.
//   - Room: a vector of words is almost all zeros, so packed.rs stores it
//     without them.
// ============================================================================

use super::packed::{self, Packed};
use crate::interprocess_communication::messages::SearchSource;
use blake3;
use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};
use std::fs;
use std::path::PathBuf;

// ============================================================================
// Constants
// ============================================================================

/// Current schema version
const CURRENT_SCHEMA_VERSION: u32 = 5;

// ============================================================================
// Chunker Version Constants
// ============================================================================

/// Chunker version for line-based chunks
pub const CHUNKER_VERSION_LINE: &str = "mvp_line_v1";

/// Chunker version for AST-based chunks (Tree-sitter)
pub const CHUNKER_VERSION_AST: &str = "mvp_ast_v1";

/// Database filename
const DB_FILENAME: &str = "semantic_search.sqlite";

// ============================================================================
// Error Types
// ============================================================================

/// What can go wrong with the index. Each case carries the text of the cause.
#[derive(Debug)]
pub enum DatabaseError {
    /// Failed to find repository root
    RepoRootNotFound(String),
    /// Failed to create directory
    DirectoryCreationFailed(String),
    /// SQLite operation failed
    SqlFailed(String),
    /// Database file operation failed
    FileOperationFailed(String),
}

impl std::fmt::Display for DatabaseError {
    /// Writes the error as one line for a log or for the caller, with its cause
    /// at the end.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DatabaseError::RepoRootNotFound(msg) => write!(f, "Repository root not found: {}", msg),
            DatabaseError::DirectoryCreationFailed(msg) => {
                write!(f, "Failed to create directory: {}", msg)
            }
            DatabaseError::SqlFailed(msg) => write!(f, "SQL error: {}", msg),
            DatabaseError::FileOperationFailed(msg) => write!(f, "File operation failed: {}", msg),
        }
    }
}

impl std::error::Error for DatabaseError {}

// ============================================================================
// Database Path Resolution
// ============================================================================

/// Returns the path of the index file and makes its folder if needed.
///
/// This is `<data>/semantic_index/semantic_search.sqlite`. Tests can set the
/// environment variable `TALKOS_TEST_DB_PATH` to use a file of their own
/// instead. The caller gets an error when the folder can not be made.
pub fn get_db_path() -> Result<PathBuf, DatabaseError> {
    // Test override: allow tests to specify a custom DB path
    if let Ok(test_db_path) = std::env::var("TALKOS_TEST_DB_PATH") {
        let path = PathBuf::from(test_db_path);
        // Ensure parent directory exists
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)
                    .map_err(|e| DatabaseError::DirectoryCreationFailed(e.to_string()))?;
            }
        }
        return Ok(path);
    }

    let index_dir = crate::core::stores::at("semantic_index");

    // Ensure directory exists
    if !index_dir.exists() {
        fs::create_dir_all(&index_dir)
            .map_err(|e| DatabaseError::DirectoryCreationFailed(e.to_string()))?;
    }

    Ok(index_dir.join(DB_FILENAME))
}

// ============================================================================
// Schema Management
// ============================================================================

/// Opens the usual index file and brings its schema up to date.
///
/// Returns the open connection, or an error when the file can not be opened,
/// changed or was written by a newer version.
pub fn open_database() -> Result<Connection, DatabaseError> {
    open_database_at(&get_db_path()?)
}

/// Opens the index at `db_path`, or creates it there, and brings its schema up
/// to date. Returns the connection, set up the same way every time.
pub fn open_database_at(db_path: &std::path::Path) -> Result<Connection, DatabaseError> {
    let conn = Connection::open(db_path)
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to open database: {}", e)))?;

    // Deleted text is overwritten, not just marked as free.
    conn.pragma_update(None, "secure_delete", true)
        .map_err(|e| DatabaseError::SqlFailed(e.to_string()))?;

    // SQLite has foreign keys off by default, for every new connection. Without
    // this, deleting a chunk would leave its vectors behind.
    conn.execute("PRAGMA foreign_keys = ON", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to enable foreign keys: {}", e)))?;

    // Enable WAL mode for better concurrency (PRAGMA returns a value, so use query_row)
    let _journal_mode: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to set WAL mode: {}", e)))?;

    // Set synchronous mode (NORMAL is safe with WAL) - setting doesn't return a value, use execute
    conn.execute("PRAGMA synchronous=NORMAL", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to set synchronous mode: {}", e)))?;

    // Check schema version and migrate if needed
    ensure_schema(&conn)?;

    Ok(conn)
}

/// Brings the schema to the current version, one step at a time.
///
/// A new file (version 0) gets the newest schema at once. A file from a newer
/// version gives an error, because its tables may mean something else.
fn ensure_schema(conn: &Connection) -> Result<(), DatabaseError> {
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to read schema version: {}", e)))?;

    if !(1..CURRENT_SCHEMA_VERSION).contains(&version) {
        return bring_up(conn, version);
    }
    // All of the steps or none of them. A computer that goes off in the middle
    // would otherwise leave a database that no start can go on with. Keys
    // between tables can only be switched before it begins, and with them on,
    // rebuilding one table would empty the others.
    let run = |sql: &str| {
        conn.execute_batch(sql)
            .map_err(|e| DatabaseError::SqlFailed(format!("Failed at {sql}: {e}")))
    };
    run("PRAGMA foreign_keys = OFF")?;
    run("BEGIN IMMEDIATE")?;
    let done = bring_up(conn, version).and_then(|()| run("COMMIT"));
    if done.is_err() {
        // The first error is the one to tell.
        let _ = run("ROLLBACK");
    }
    run("PRAGMA foreign_keys = ON")?;
    done
}

/// Takes a database from `version` to the newest one, step by step.
fn bring_up(conn: &Connection, version: u32) -> Result<(), DatabaseError> {
    match version {
        0 => {
            // Fresh database: create latest schema (v5)
            create_schema_v5(conn)?;
            Ok(())
        }
        1 => {
            // v1 -> v2 -> v3 -> v4 -> v5
            migrate_v1_to_v2(conn)?;
            migrate_v2_to_v3(conn)?;
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        2 => {
            // v2 -> v3 -> v4 -> v5
            migrate_v2_to_v3(conn)?;
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        3 => {
            // v3 -> v4 -> v5
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        4 => {
            // v4 -> v5
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        5 => {
            // Already at v5, no migration needed
            Ok(())
        }
        v if v == CURRENT_SCHEMA_VERSION => {
            // Schema is up to date
            Ok(())
        }
        _ => {
            // Database is newer than code - this is an error
            Err(DatabaseError::SqlFailed(format!(
                "Database schema version {} is newer than code version {}",
                version, CURRENT_SCHEMA_VERSION
            )))
        }
    }
}

/// Migrate schema from version 1 to version 2.
///
/// Adds the files table for tracking file metadata (mtime-based incremental reindex).
fn migrate_v1_to_v2(conn: &Connection) -> Result<(), DatabaseError> {
    conn.execute_batch(
        r#"
        -- Files table: tracks file metadata for incremental reindexing
        CREATE TABLE IF NOT EXISTS files (
            source TEXT NOT NULL,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            mtime_ns INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (source, workspace, path)
        );

        -- Index for path lookups
        CREATE INDEX IF NOT EXISTS idx_files_path ON files(path);

        -- Set schema version
        PRAGMA user_version = 2;
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to migrate to v2: {}", e)))?;

    Ok(())
}

/// Migrate schema from version 2 to version 3.
///
/// Adds symbol metadata columns to chunks table (symbol_kind, symbol_name, module_path).
fn migrate_v2_to_v3(conn: &Connection) -> Result<(), DatabaseError> {
    conn.execute_batch(
        r#"
        -- Add symbol metadata columns to chunks table (nullable for backward compatibility)
        ALTER TABLE chunks ADD COLUMN symbol_kind TEXT;
        ALTER TABLE chunks ADD COLUMN symbol_name TEXT;
        ALTER TABLE chunks ADD COLUMN module_path TEXT;

        -- Set schema version
        PRAGMA user_version = 3;

        -- Update meta table to reflect new schema version
        UPDATE meta SET value = '3' WHERE key = 'schema_version';
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to migrate to v3: {}", e)))?;

    Ok(())
}

/// Migrate schema from version 3 to version 4.
///
/// Adds log/history metadata columns to chunks table (time_start_utc_ms, time_end_utc_ms, source_subtype, byte_start, byte_end).
fn migrate_v3_to_v4(conn: &Connection) -> Result<(), DatabaseError> {
    println!("🔄 Migrating schema v3 → v4 (adding log/history metadata columns).");

    // When something happened, what kind of source it is, and where in it. A
    // column can be there already when an older version stopped halfway.
    for (column, kind) in [
        ("time_start_utc_ms", "INTEGER"),
        ("time_end_utc_ms", "INTEGER"),
        ("source_subtype", "TEXT"),
        ("byte_start", "INTEGER"),
        ("byte_end", "INTEGER"),
    ] {
        let failed = |e| DatabaseError::SqlFailed(format!("Failed to add {column}: {e}"));
        let is_there: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('chunks') WHERE name = ?1",
                [column],
                |row| row.get(0),
            )
            .map_err(failed)?;
        if !is_there {
            let sql = format!("ALTER TABLE chunks ADD COLUMN {column} {kind} NULL");
            conn.execute(&sql, []).map_err(failed)?;
        }
    }

    // Update version metadata (CRITICAL: both places)
    conn.execute("PRAGMA user_version = 4", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to set user_version: {}", e)))?;

    conn.execute(
        "UPDATE meta SET value = '4' WHERE key = 'schema_version'",
        [],
    )
    .map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to update meta.schema_version: {}", e))
    })?;

    println!("✅ Schema v4 migration complete");
    Ok(())
}

/// Migrate schema from version 4 to version 5.
///
/// Removes composite UNIQUE constraint (source, workspace, path, start_line, end_line) and adds
/// performance indexes including time scoping index for ST-0804 filtering.
fn migrate_v4_to_v5(conn: &Connection) -> Result<(), DatabaseError> {
    println!("🔄 Migrating schema v4 → v5 (removing composite UNIQUE constraint, adding performance indexes).");

    // Left over from an older version that stopped halfway: a copy that isn't
    // whole, or the whole of it under its new name.
    let has = |table: &str| -> Result<bool, DatabaseError> {
        conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to look for {table}: {e}")))
    };
    let left_over = match (has("chunks")?, has("chunks_new")?) {
        (true, true) => Some("DROP TABLE chunks_new"),
        (false, true) => Some("ALTER TABLE chunks_new RENAME TO chunks"),
        _ => None,
    };
    if let Some(sql) = left_over {
        conn.execute_batch(sql)
            .map_err(|e| DatabaseError::SqlFailed(format!("Failed at {sql}: {e}")))?;
    }

    // Create new chunks table without composite UNIQUE constraint
    conn.execute_batch(
        r#"
        -- Create new chunks table without composite UNIQUE constraint
        CREATE TABLE chunks_new (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            text TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            symbol_kind TEXT,
            symbol_name TEXT,
            module_path TEXT,
            time_start_utc_ms INTEGER,
            time_end_utc_ms INTEGER,
            source_subtype TEXT,
            byte_start INTEGER,
            byte_end INTEGER
        );

        -- Copy all data from old table to new table
        INSERT INTO chunks_new SELECT * FROM chunks;

        -- Drop old table
        DROP TABLE chunks;

        -- Rename new table to original name
        ALTER TABLE chunks_new RENAME TO chunks;
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to rebuild chunks table: {}", e)))?;

    // Recreate indexes on chunks (including new ones)
    conn.execute_batch(
        r#"
        -- Recreate existing indexes
        CREATE INDEX IF NOT EXISTS idx_chunks_workspace_path ON chunks(workspace, path);
        CREATE INDEX IF NOT EXISTS idx_chunks_source ON chunks(source);

        -- Add non-unique composite index to replace old UNIQUE constraint for lookup performance
        CREATE INDEX IF NOT EXISTS idx_chunks_source_path_lines ON chunks(source, workspace, path, start_line, end_line);

        -- Add time scoping index for ST-0804 filtering (source, time_end_utc_ms)
        CREATE INDEX IF NOT EXISTS idx_chunks_source_time_end ON chunks(source, time_end_utc_ms);
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to recreate indexes: {}", e)))?;

    // Update version metadata (CRITICAL: both places)
    conn.execute("PRAGMA user_version = 5", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to set user_version: {}", e)))?;

    conn.execute(
        "UPDATE meta SET value = '5' WHERE key = 'schema_version'",
        [],
    )
    .map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to update meta.schema_version: {}", e))
    })?;

    println!("✅ Schema v5 migration complete");
    Ok(())
}

/// Create schema version 5 (includes files table, symbol metadata columns, log/history metadata columns,
/// and removes composite UNIQUE constraint from the start).
///
/// Every statement is harmless when its table or index is already there.
fn create_schema_v5(conn: &Connection) -> Result<(), DatabaseError> {
    conn.execute_batch(
        r#"
        -- Chunks table: stores code/documentation/logs/history chunks
        -- v5: No composite UNIQUE constraint; id is the sole uniqueness key
        CREATE TABLE IF NOT EXISTS chunks (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            text TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            symbol_kind TEXT,
            symbol_name TEXT,
            module_path TEXT,
            time_start_utc_ms INTEGER,
            time_end_utc_ms INTEGER,
            source_subtype TEXT,
            byte_start INTEGER,
            byte_end INTEGER
        );

        -- Vectors table: stores embeddings for chunks
        CREATE TABLE IF NOT EXISTS vectors (
            chunk_id TEXT NOT NULL,
            dims INTEGER NOT NULL,
            vector BLOB NOT NULL,
            version INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (chunk_id, version),
            FOREIGN KEY (chunk_id) REFERENCES chunks(id) ON DELETE CASCADE
        );

        -- Meta table: stores metadata about the index
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- Files table: tracks file metadata for incremental reindexing
        CREATE TABLE IF NOT EXISTS files (
            source TEXT NOT NULL,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            mtime_ns INTEGER NOT NULL,
            size_bytes INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (source, workspace, path)
        );

        -- Indexes for performance
        CREATE INDEX IF NOT EXISTS idx_chunks_workspace_path ON chunks(workspace, path);
        CREATE INDEX IF NOT EXISTS idx_chunks_source ON chunks(source);

        -- Non-unique composite index to replace old UNIQUE constraint for lookup performance
        CREATE INDEX IF NOT EXISTS idx_chunks_source_path_lines ON chunks(source, workspace, path, start_line, end_line);

        -- Time scoping index for ST-0804 filtering (source, time_end_utc_ms)
        CREATE INDEX IF NOT EXISTS idx_chunks_source_time_end ON chunks(source, time_end_utc_ms);

        CREATE INDEX IF NOT EXISTS idx_files_path ON files(path);
        CREATE INDEX IF NOT EXISTS idx_vectors_version ON vectors(version);

        -- Set schema version
        PRAGMA user_version = 5;

        -- Insert initial metadata
        INSERT OR IGNORE INTO meta (key, value) VALUES
            ('schema_version', '5'),
            ('chunker_version', 'mvp_line_v1'),
            ('vector_version', '1');
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v5 schema: {}", e)))?;

    Ok(())
}

// ============================================================================
// Chunk ID Generation
// ============================================================================

/// Returns the id for a chunk, made by the chunker named in `chunker_version`.
///
/// The id is the blake3 hash of all arguments, as 64 hex characters. The
/// version is part of it, so two chunkers never share an id for one place.
pub fn generate_chunk_id_with_version(
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
    chunker_version: &str,
) -> String {
    let source_str = source.db_str();

    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source_str, workspace, path, start_line, end_line, chunker_version
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())
}

/// Generate a deterministic chunk ID using blake3 hash (backward compat, uses LINE version).
///
/// Format: `hex(blake3(source|workspace|path|start_line|end_line|chunker_version))`
pub fn generate_chunk_id(
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
) -> String {
    generate_chunk_id_with_version(
        source,
        workspace,
        path,
        start_line,
        end_line,
        CHUNKER_VERSION_LINE,
    )
}

// ============================================================================
// Database Operations
// ============================================================================

/// Saves a chunk, or replaces the one that has the same id.
///
/// `chunk_id` was worked out by the chunker and is trusted as it is. The
/// symbol fields are for code, the time and byte fields for logs and history;
/// all of them may be None. Returns the id, or an error from SQLite.
#[allow(clippy::too_many_arguments)]
pub fn insert_chunk(
    conn: &Connection,
    chunk_id: &str, // Pre-computed by chunker
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
    text: &str,
    symbol_kind: Option<&str>,      // Symbol metadata
    symbol_name: Option<&str>,      // Symbol metadata
    module_path: Option<&str>,      // Symbol metadata
    time_start_utc_ms: Option<i64>, // v4: Event start time
    time_end_utc_ms: Option<i64>,   // v4: Event end time
    source_subtype: Option<&str>,   // v4: Source subtype
    byte_start: Option<i64>,        // v4: Byte offset start
    byte_end: Option<i64>,          // v4: Byte offset end
) -> Result<String, DatabaseError> {
    // Use provided chunk_id (trust the chunker)
    let updated_at = chrono::Utc::now().timestamp_millis();

    let source_str = source.db_str();

    conn.execute(
        r#"
        INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at, symbol_kind, symbol_name, module_path, time_start_utc_ms, time_end_utc_ms, source_subtype, byte_start, byte_end)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
        ON CONFLICT(id) DO UPDATE SET
            source=excluded.source,
            workspace=excluded.workspace,
            path=excluded.path,
            start_line=excluded.start_line,
            end_line=excluded.end_line,
            text=excluded.text,
            updated_at=excluded.updated_at,
            symbol_kind=excluded.symbol_kind,
            symbol_name=excluded.symbol_name,
            module_path=excluded.module_path,
            time_start_utc_ms=excluded.time_start_utc_ms,
            time_end_utc_ms=excluded.time_end_utc_ms,
            source_subtype=excluded.source_subtype,
            byte_start=excluded.byte_start,
            byte_end=excluded.byte_end
        "#,
        params![
            chunk_id,
            source_str,
            workspace,
            path,
            start_line as i64,
            end_line as i64,
            text,
            updated_at,
            symbol_kind,
            symbol_name,
            module_path,
            time_start_utc_ms,
            time_end_utc_ms,
            source_subtype,
            byte_start,
            byte_end,
        ],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to upsert chunk: {}", e)))?;

    Ok(chunk_id.to_string())
}

/// Saves a vector for a chunk, or replaces the one of the same `version`.
///
/// `dims` must be the length of `vector`, or nothing is saved and the caller
/// gets an error. The chunk itself has to be there already.
pub fn insert_vector(
    conn: &Connection,
    chunk_id: &str,
    dims: usize,
    vector: &[f32],
    version: u32,
) -> Result<(), DatabaseError> {
    // Validate dimensions
    if vector.len() != dims {
        return Err(DatabaseError::SqlFailed(format!(
            "Vector length {} does not match dims {}",
            vector.len(),
            dims
        )));
    }

    let bytes = packed::pack(vector);

    let updated_at = chrono::Utc::now().timestamp_millis();

    conn.execute(
        r#"
        INSERT INTO vectors (chunk_id, dims, vector, version, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(chunk_id, version) DO UPDATE SET
            dims=excluded.dims,
            vector=excluded.vector,
            version=excluded.version,
            updated_at=excluded.updated_at
        "#,
        params![chunk_id, dims as i64, bytes, version as i64, updated_at],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to upsert vector: {}", e)))?;

    Ok(())
}

/// Returns the chunk with this id, or None when there is none.
pub fn get_chunk(conn: &Connection, chunk_id: &str) -> SqlResult<Option<ChunkRow>> {
    conn.query_row(
        "SELECT id, source, workspace, path, start_line, end_line, text, updated_at, symbol_kind, symbol_name, module_path, time_start_utc_ms, time_end_utc_ms, source_subtype, byte_start, byte_end FROM chunks WHERE id = ?1",
        [chunk_id],
        |row| {
            Ok(ChunkRow {
                id: row.get(0)?,
                source: row.get(1)?,
                workspace: row.get(2)?,
                path: row.get(3)?,
                start_line: row.get(4)?,
                end_line: row.get(5)?,
                text: row.get(6)?,
                updated_at: row.get(7)?,
                symbol_kind: row.get(8)?,
                symbol_name: row.get(9)?,
                module_path: row.get(10)?,
                time_start_utc_ms: row.get(11)?,  // New (v4)
                time_end_utc_ms: row.get(12)?,     // New (v4)
                source_subtype: row.get(13)?,      // New (v4)
                byte_start: row.get(14)?,         // New (v4)
                byte_end: row.get(15)?,            // New (v4)
            })
        },
    )
    .optional()
}

/// Rewrites vectors from an older version, which still hold every zero, in the
/// short form.
///
/// At most `most` of them are read in one call, so that it can run between
/// questions. Returns true while there may be more of them. When none are
/// left, the file itself may be made smaller too.
pub fn pack_some(conn: &Connection, most: usize) -> SqlResult<bool> {
    // A vector that was written out in full takes four bytes for each number,
    // so its length alone tells the old form from the short one.
    let whole = crate::core::semantic_search::vectorizer::VECTOR_DIMS * 4;
    let old: Vec<(i64, Vec<u8>)> = conn
        .prepare_cached("SELECT rowid, vector FROM vectors WHERE length(vector) = ?1 LIMIT ?2")?
        .query_map(params![whole as i64, most as i64], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<SqlResult<_>>()?;
    let all = conn.unchecked_transaction()?;
    let mut smaller = 0;
    for (row, bytes) in &old {
        let packed = packed::pack(&Packed::of(bytes).unpack());
        if packed.len() < whole {
            all.execute(
                "UPDATE vectors SET vector = ?1 WHERE rowid = ?2",
                params![packed, row],
            )?;
            smaller += 1;
        }
    }
    all.commit()?;
    // A round that made nothing smaller would find the same rows again, so it
    // ends here and does not ask for another one.
    if smaller > 0 && old.len() == most {
        return Ok(true);
    }
    // "Most" is more than half, and files of 1000 pages or fewer are left
    // alone, because VACUUM copies the whole database.
    // The room is given back once most of the file is empty.
    let pages =
        |what: &str| conn.query_row(&["PRAGMA ", what].concat(), [], |r| r.get::<_, i64>(0));
    let (all, free) = (pages("page_count")?, pages("freelist_count")?);
    if all > 1_000 && free * 2 > all {
        conn.execute_batch("VACUUM")?;
    }
    Ok(false)
}

/// Returns the vector of a chunk in this version, written out in full, or None
/// when it has none.
pub fn get_vector(conn: &Connection, chunk_id: &str, version: u32) -> SqlResult<Option<VectorRow>> {
    conn.query_row(
        "SELECT chunk_id, dims, vector, version, updated_at FROM vectors WHERE chunk_id = ?1 AND version = ?2",
        params![chunk_id, version as i64],
        |row| {
            let dims: i64 = row.get(1)?;
            let vector_bytes: Vec<u8> = row.get(2)?;

            Ok(VectorRow {
                chunk_id: row.get(0)?,
                dims: dims as usize,
                vector: Packed::of(&vector_bytes).unpack(),
                version: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Deletes a chunk. Its vectors go with it by the foreign key. An id that does
/// not exist is not an error.
pub fn delete_chunk(conn: &Connection, chunk_id: &str) -> Result<(), DatabaseError> {
    conn.execute("DELETE FROM chunks WHERE id = ?1", [chunk_id])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to delete chunk: {}", e)))?;
    Ok(())
}

/// Delete stale chunks for a file (chunks not in the provided new_chunk_ids list).
///
/// This is used for targeted stale deletion per file during indexing.
/// Vectors are automatically cascade deleted via FK constraint.
///
/// # Arguments
/// * `conn` - Database connection
/// * `source` - Source type (Code, Docs, etc.)
/// * `workspace` - Workspace name
/// * `path` - Repository-relative path
/// * `new_chunk_ids` - List of chunk IDs that should be kept
///
/// # Returns
/// Number of chunks deleted
pub fn delete_stale_chunks_for_file(
    conn: &Connection,
    source: &SearchSource,
    workspace: &str,
    path: &str,
    new_chunk_ids: &[String],
) -> Result<usize, DatabaseError> {
    let source_str = source.db_str();

    if new_chunk_ids.is_empty() {
        // Delete all chunks for this file
        let deleted = conn
            .execute(
                "DELETE FROM chunks WHERE source = ?1 AND workspace = ?2 AND path = ?3",
                params![source_str, workspace, path],
            )
            .map_err(|e| {
                DatabaseError::SqlFailed(format!("Failed to delete stale chunks: {}", e))
            })?;
        Ok(deleted)
    } else {
        // The ids go into a temporary table and not into the query, because
        // SQLite limits how many values one query can take.
        // Use a temporary table approach for better scalability
        conn.execute(
            "CREATE TEMP TABLE IF NOT EXISTS temp_new_ids (id TEXT PRIMARY KEY)",
            [],
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create temp table: {}", e)))?;

        // Insert new chunk IDs into temp table
        for chunk_id in new_chunk_ids {
            conn.execute(
                "INSERT OR IGNORE INTO temp_new_ids (id) VALUES (?1)",
                [chunk_id],
            )
            .map_err(|e| DatabaseError::SqlFailed(format!("Failed to insert temp id: {}", e)))?;
        }

        // Delete chunks not in temp table
        let deleted = conn
            .execute(
                r#"
            DELETE FROM chunks
            WHERE source = ?1 AND workspace = ?2 AND path = ?3
            AND id NOT IN (SELECT id FROM temp_new_ids)
            "#,
                params![source_str, workspace, path],
            )
            .map_err(|e| {
                DatabaseError::SqlFailed(format!("Failed to delete stale chunks: {}", e))
            })?;

        // Clean up temp table
        conn.execute("DROP TABLE IF EXISTS temp_new_ids", [])
            .map_err(|e| DatabaseError::SqlFailed(format!("Failed to drop temp table: {}", e)))?;

        Ok(deleted)
    }
}

/// Returns how many chunks there are, from all sources.
pub fn count_chunks(conn: &Connection) -> Result<usize, DatabaseError> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM chunks", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to count chunks: {}", e)))?;
    Ok(count as usize)
}

/// Returns how many vectors there are, in all versions together.
pub fn count_vectors(conn: &Connection) -> Result<usize, DatabaseError> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM vectors", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to count vectors: {}", e)))?;
    Ok(count as usize)
}

/// Returns every chunk in `scope` together with its vector (ST-0301).
///
/// Only vectors of `vector_version` count. The rows are ordered by path and
/// line, so that tests always see the same order. The second value says how
/// many rows were left out because their vector has the wrong size (ST-0304F).
///
/// Everything is held in memory at once. For a real search use
/// `each_candidate`, which does not do that.
pub fn fetch_candidates(
    conn: &Connection,
    scope: &crate::interprocess_communication::messages::SearchScope,
    vector_version: u32,
) -> Result<(Vec<CandidateRow>, u32), DatabaseError> {
    let mut candidates = Vec::new();
    let skipped = each_candidate(conn, scope, vector_version, true, |seen| {
        let vector = seen.vector.unpack();
        candidates.push(CandidateRow {
            vector,
            ..seen.to_row()
        });
    })?;
    Ok((candidates, skipped))
}

/// Calls `each` for every chunk in `scope` that has a vector of
/// `vector_version`, one after the other, and keeps nothing.
///
/// After a year of talk all of them together are hundreds of megabytes, so
/// they are read where they lie. `in_order` sorts them by path and line, which
/// costs a copy of everything. Returns how many rows were left out because
/// their vector has the wrong size.
///
/// Of the two times in `scope` only `min_time_utc_ms` is used, and only for
/// logs, history and chats.
pub fn each_candidate(
    conn: &Connection,
    scope: &crate::interprocess_communication::messages::SearchScope,
    vector_version: u32,
    in_order: bool,
    mut each: impl FnMut(&Seen<'_>),
) -> Result<u32, DatabaseError> {
    // Build SQL query incrementally
    let mut sql = String::from(
        r#"
        SELECT c.id, c.source, c.workspace, c.path, c.start_line, c.end_line, c.text, v.dims, v.vector
        FROM chunks c
        JOIN vectors v ON v.chunk_id = c.id
        WHERE v.version = ?1
        "#,
    );

    // The placeholders in the SQL are numbered (?1, ?2, ...). The values have to
    // be pushed further down in exactly the order in which the filters are
    // added here.
    let mut param_idx = 2;

    // Add workspace filter if present
    if scope.workspace.is_some() {
        sql.push_str(&format!(" AND c.workspace = ?{}", param_idx));
        param_idx += 1;
    }

    // Add source filter if present and non-empty
    let source_strings: Option<Vec<String>> = if let Some(ref sources) = scope.sources {
        if !sources.is_empty() {
            // Convert SearchSource enum to DB strings
            let strings: Vec<String> = sources.iter().map(|s| s.db_str().to_string()).collect();

            // Build IN clause with placeholders
            let placeholders: Vec<String> = (0..strings.len())
                .map(|i| format!("?{}", param_idx + i))
                .collect();
            sql.push_str(&format!(" AND c.source IN ({})", placeholders.join(", ")));
            param_idx += strings.len();

            Some(strings)
        } else {
            None
        }
    } else {
        None
    };

    // Add path_prefix filter if present
    let like_pattern: Option<String> = if let Some(ref path_prefix) = scope.path_prefix {
        // Normalize prefix (ST-0304E):
        // - Remove leading "./"
        // - Remove leading "/"
        // - Convert backslashes to forward slashes
        let mut normalized = path_prefix
            .trim_start_matches("./")
            .trim_start_matches('/')
            .to_string();
        normalized = normalized.replace('\\', "/");

        // ST-0603: If workspace filter is present, ensure prefix is workspace-prefixed.
        if let Some(ref ws) = scope.workspace {
            let ws_prefix = format!("{}/", ws);
            if !normalized.starts_with(&ws_prefix) {
                normalized = format!("{}{}", ws_prefix, normalized);
            }
        }

        // Ensure it ends with / for directory prefix matching, but allow file-style prefixes
        if !normalized.ends_with('/') && !normalized.is_empty() {
            // Heuristic: if the last segment contains a '.', treat it as a file and do NOT append '/'
            let last_segment = normalized
                .split('/')
                .rfind(|s| !s.is_empty())
                .unwrap_or(&normalized);
            if !last_segment.contains('.') {
                normalized.push('/');
            }
        }

        // Escape LIKE meta characters (ST-0304E):
        // - '\' becomes '\\'
        // - '%' becomes '\%'
        // - '_' becomes '\_'
        let escaped: String = normalized
            .chars()
            .flat_map(|c| match c {
                '\\' => vec!['\\', '\\'],
                '%' => vec!['\\', '%'],
                '_' => vec!['\\', '_'],
                other => vec![other],
            })
            .collect();

        sql.push_str(&format!(" AND c.path LIKE ?{} ESCAPE '\\'", param_idx));
        param_idx += 1;

        // ST-0603 (Option B): If no workspace filter, allow any leading workspace segment.
        let pattern = if scope.workspace.is_some() {
            // Workspace-scoped: anchor at start of path
            format!("{}%", escaped)
        } else {
            // No workspace scope: allow prefix to appear anywhere (e.g., after any workspace segment)
            format!("%{}%", escaped)
        };

        // Bind the escaped prefix with wildcard(s)
        Some(pattern)
    } else {
        None
    };

    // ST-0804: Add time filtering for logs/history when since: is active
    if scope.min_time_utc_ms.is_some() {
        // A row passes if it ended at or after the given time. Code and docs have
        // no time and always pass; a log or chat without one never does.
        sql.push_str(&format!(" AND (c.source NOT IN ('logs', 'history', 'chat', 'chat_summary') OR (c.time_start_utc_ms IS NOT NULL AND c.time_end_utc_ms IS NOT NULL AND c.time_end_utc_ms >= ?{}))", param_idx));
    }

    // Add deterministic ordering
    if in_order {
        sql.push_str(" ORDER BY c.path ASC, c.start_line ASC");
    }

    // Execute query - build params vector with owned values
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to prepare query: {}", e)))?;

    // Build params vector with owned values to avoid lifetime issues
    let mut param_values: Vec<rusqlite::types::Value> =
        vec![rusqlite::types::Value::Integer(vector_version as i64)];

    if let Some(ref workspace) = scope.workspace {
        param_values.push(rusqlite::types::Value::Text(workspace.clone()));
    }

    if let Some(ref source_strings) = source_strings {
        for source_str in source_strings {
            param_values.push(rusqlite::types::Value::Text(source_str.clone()));
        }
    }

    if let Some(ref like_pattern) = like_pattern {
        param_values.push(rusqlite::types::Value::Text(like_pattern.clone()));
    }

    // ST-0804: Bind min_time_utc_ms parameter if present
    if let Some(min_time) = scope.min_time_utc_ms {
        param_values.push(rusqlite::types::Value::Integer(min_time));
    }

    // Convert to references for query_map
    let param_refs: Vec<&dyn rusqlite::ToSql> = param_values
        .iter()
        .map(|v| v as &dyn rusqlite::ToSql)
        .collect();

    // Rows with a vector of the wrong size are counted and left out
    // (ST-0304F): the version is checked above.
    use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
    let failed = |e| DatabaseError::SqlFailed(format!("Failed to read candidate row: {e}"));
    let mut rows = stmt
        .query(rusqlite::params_from_iter(param_refs.iter()))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to execute query: {}", e)))?;
    let mut skipped_invalid_vectors: u32 = 0;
    while let Some(row) = rows.next().map_err(failed)? {
        let seen = Seen::of(row).map_err(failed)?;
        let dims: i64 = row.get(7).map_err(failed)?;
        if dims != VECTOR_DIMS as i64 || seen.vector.len() != VECTOR_DIMS {
            skipped_invalid_vectors += 1;
            continue;
        }
        each(&seen);
    }
    Ok(skipped_invalid_vectors)
}

/// A chunk where it lies in the database, only for as long as it is looked at.
///
/// The texts are borrowed from the row that SQLite holds, so nothing is copied
/// until `to_row` is called.
pub struct Seen<'a> {
    pub chunk_id: &'a str,
    pub source: &'a str,
    pub workspace: &'a str,
    pub path: &'a str,
    pub start_line: i64,
    pub end_line: i64,
    pub text: &'a str,
    vector: Packed<'a>,
}

impl<'a> Seen<'a> {
    /// Reads a row of the query in `each_candidate`. The numbers are the places
    /// of the columns in its SELECT.
    fn of(row: &'a rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let words = |at: usize| row.get_ref(at)?.as_str().map_err(rusqlite::Error::from);
        Ok(Self {
            chunk_id: words(0)?,
            source: words(1)?,
            workspace: words(2)?,
            path: words(3)?,
            start_line: row.get(4)?,
            end_line: row.get(5)?,
            text: words(6)?,
            vector: Packed::of(row.get_ref(8)?.as_blob()?),
        })
    }

    /// Returns how close this chunk is to a question, 1.0 for the same direction.
    ///
    /// `question` holds only the places of the question's vector that are not
    /// zero, each with its weight. Both vectors have a length of one, so the sum
    /// of the products is already the cosine similarity.
    pub fn close_to(&self, question: &[(usize, f32)]) -> f32 {
        let shared = question
            .iter()
            .map(|(at, weight)| weight * self.vector.at(*at));
        shared.sum()
    }

    /// Copies the chunk so that it can be kept. Its `vector` is left empty, because
    /// whoever compares has done that by now.
    pub fn to_row(&self) -> CandidateRow {
        CandidateRow {
            chunk_id: self.chunk_id.to_string(),
            source: self.source.to_string(),
            workspace: self.workspace.to_string(),
            path: self.path.to_string(),
            start_line: self.start_line,
            end_line: self.end_line,
            text: self.text.to_string(),
            dims: self.vector.len(),
            vector: Vec::new(),
        }
    }
}

/// Checks if a file is the same as when it was indexed.
///
/// Same means the same change time and the same size; the contents are not
/// read. Returns both values then, and None for a new or changed file.
pub fn check_file_unchanged(
    conn: &Connection,
    source: &SearchSource,
    workspace: &str,
    path: &str,
    current_mtime_ns: i64,
    current_size_bytes: u64,
) -> SqlResult<Option<(i64, u64)>> {
    let source_str = source.db_str();

    conn.query_row(
        "SELECT mtime_ns, size_bytes FROM files WHERE source = ?1 AND workspace = ?2 AND path = ?3",
        params![source_str, workspace, path],
        |row| {
            let stored_mtime_ns: i64 = row.get(0)?;
            let stored_size_bytes: i64 = row.get(1)?;
            Ok((stored_mtime_ns, stored_size_bytes as u64))
        },
    )
    .optional()
    .map(|opt| {
        opt.and_then(|(stored_mtime_ns, stored_size_bytes)| {
            if stored_mtime_ns == current_mtime_ns && stored_size_bytes == current_size_bytes {
                Some((stored_mtime_ns, stored_size_bytes))
            } else {
                None // Changed
            }
        })
    })
}

/// Notes the change time and the size of a file that was just indexed, so that
/// `check_file_unchanged` can skip it the next time.
pub fn upsert_file_metadata(
    conn: &Connection,
    source: &SearchSource,
    workspace: &str,
    path: &str,
    mtime_ns: i64,
    size_bytes: u64,
) -> Result<(), DatabaseError> {
    let source_str = source.db_str();

    let updated_at = chrono::Utc::now().timestamp();

    conn.execute(
        r#"
        INSERT INTO files (source, workspace, path, mtime_ns, size_bytes, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ON CONFLICT(source, workspace, path) DO UPDATE SET
            mtime_ns=excluded.mtime_ns,
            size_bytes=excluded.size_bytes,
            updated_at=excluded.updated_at
        "#,
        params![
            source_str,
            workspace,
            path,
            mtime_ns,
            size_bytes as i64,
            updated_at
        ],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to upsert file metadata: {}", e)))?;

    Ok(())
}

/// Removes everything about code and docs files that no longer exist.
///
/// `current_files` lists every file there is now, as (source, workspace,
/// path). Chunks, vectors and file notes of any other are deleted, all in one
/// transaction. Returns the number of files removed.
pub fn cleanup_deleted_files(
    conn: &mut Connection,
    current_files: &[(SearchSource, String, String)], // (source, workspace, path)
) -> Result<usize, DatabaseError> {
    let tx = conn
        .transaction()
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to start transaction: {}", e)))?;

    // Create temp table
    tx.execute(
        "CREATE TEMP TABLE IF NOT EXISTS temp_current_files (source TEXT NOT NULL, workspace TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY (source, workspace, path))",
        [],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create temp table: {}", e)))?;

    // Bulk insert current file keys
    for (source, workspace, path) in current_files {
        let source_str = source.db_str();

        tx.execute(
            "INSERT OR IGNORE INTO temp_current_files (source, workspace, path) VALUES (?1, ?2, ?3)",
            params![source_str, workspace, path],
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to insert temp file key: {}", e)))?;
    }

    // Delete chunks for missing files (vectors cascade automatically). Logs,
    // history and chats are not in the file list and must survive this.
    tx.execute(
        r#"
        DELETE FROM chunks
        WHERE source IN ('code', 'docs') AND NOT EXISTS (
            SELECT 1 FROM temp_current_files t
            WHERE t.source = chunks.source
            AND t.workspace = chunks.workspace
            AND t.path = chunks.path
        )
        "#,
        [],
    )
    .map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to delete chunks for removed files: {}", e))
    })?;

    // Delete file metadata for missing files
    let files_removed = tx
        .execute(
            r#"
        DELETE FROM files
        WHERE source IN ('code', 'docs') AND NOT EXISTS (
            SELECT 1 FROM temp_current_files t
            WHERE t.source = files.source
            AND t.workspace = files.workspace
            AND t.path = files.path
        )
        "#,
            [],
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to delete file metadata: {}", e)))?;

    // Drop temp table (optional, but clean)
    tx.execute("DROP TABLE IF EXISTS temp_current_files", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to drop temp table: {}", e)))?;

    // Commit transaction
    tx.commit().map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to commit cleanup transaction: {}", e))
    })?;

    Ok(files_removed)
}

// ============================================================================
// Data Structures
// ============================================================================

/// One row of the table `chunks`.
#[derive(Debug, Clone)]
pub struct ChunkRow {
    pub id: String,
    pub source: String,
    pub workspace: String,
    pub path: String,
    pub start_line: i64,
    pub end_line: i64,
    pub text: String,
    pub updated_at: i64,
    pub symbol_kind: Option<String>,
    pub symbol_name: Option<String>,
    pub module_path: Option<String>,
    // New fields (v4)
    pub time_start_utc_ms: Option<i64>,
    pub time_end_utc_ms: Option<i64>,
    pub source_subtype: Option<String>,
    pub byte_start: Option<i64>,
    pub byte_end: Option<i64>,
}

/// One row of the table `vectors`, with the vector written out in full.
#[derive(Debug, Clone)]
pub struct VectorRow {
    pub chunk_id: String,
    pub dims: usize,
    pub vector: Vec<f32>,
    pub version: i64,
    pub updated_at: i64,
}

/// Candidate row for semantic search (ST-0301)
///
/// A chunk as the search compares it. `to_row` makes it without the vector,
/// `fetch_candidates` with it.
#[derive(Debug, Clone)]
pub struct CandidateRow {
    /// Chunk ID (primary key)
    pub chunk_id: String,
    /// Source type (code, docs, logs, history, chat, chat_summary)
    pub source: String,
    /// Workspace name (e.g., "talkos-core")
    pub workspace: String,
    /// Repository-relative path
    pub path: String,
    /// Starting line number (1-based)
    pub start_line: i64,
    /// Ending line number (1-based)
    pub end_line: i64,
    /// Chunk text content
    pub text: String,
    /// Vector dimensions
    pub dims: usize,
    /// Decoded vector (f32 values), empty when it was not kept
    pub vector: Vec<f32>,
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
pub mod tests {
    use super::*;

    use std::path::Path;

    use std::thread;

    use tempfile::TempDir;

    // Global lock for test environment variable access
    static TEST_ENV_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

    /// A computer that went off in the middle of an update left one of these.
    #[test]
    fn a_database_that_stopped_halfway_goes_on() {
        const BEFORE: &str = "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
            INSERT INTO meta VALUES ('schema_version', '3');
            CREATE TABLE chunks (id TEXT PRIMARY KEY, source TEXT NOT NULL,
                workspace TEXT NOT NULL, path TEXT NOT NULL, start_line INTEGER NOT NULL,
                end_line INTEGER NOT NULL, text TEXT NOT NULL, updated_at INTEGER NOT NULL,
                symbol_kind TEXT, symbol_name TEXT, module_path TEXT);
            INSERT INTO chunks VALUES ('a', 'chat', 'w', 'chat/1', 1, 2, 'the ferry', 7,
                NULL, NULL, NULL);
            PRAGMA user_version = 3;";
        for halfway in [
            "",
            "ALTER TABLE chunks ADD COLUMN time_start_utc_ms INTEGER NULL;",
            "CREATE TABLE chunks_new (id TEXT);",
        ] {
            let conn = Connection::open_in_memory().unwrap();
            conn.execute_batch(BEFORE).unwrap();
            conn.execute_batch(halfway).unwrap();
            ensure_schema(&conn).unwrap();
            let there: (u32, String) = conn
                .query_row(
                    "SELECT (SELECT user_version FROM pragma_user_version), text FROM chunks",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(there, (5, "the ferry".to_string()), "{halfway}");
        }
    }

    /// Helper function to get the test environment lock
    fn test_env_lock() -> &'static std::sync::Mutex<()> {
        TEST_ENV_LOCK.get_or_init(|| std::sync::Mutex::new(()))
    }

    /// RAII guard for test database path environment variable
    ///
    /// This guard ensures that the TALKOS_TEST_DB_PATH environment variable
    /// is properly set during tests and cleaned up afterward, even on panic.
    pub struct TestDbPathGuard {
        prev: Option<String>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl TestDbPathGuard {
        /// Create a new guard that sets TALKOS_TEST_DB_PATH to the given path
        ///
        /// The previous value (if any) is saved and will be restored on drop.
        pub fn new(path: &Path) -> Self {
            // Handle poison errors gracefully - if mutex is poisoned, recover from it
            let lock = test_env_lock().lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::env::var("TALKOS_TEST_DB_PATH").ok();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::remove_file(path);
            std::env::set_var("TALKOS_TEST_DB_PATH", path.to_string_lossy().to_string());
            TestDbPathGuard { prev, _lock: lock }
        }
    }

    impl Drop for TestDbPathGuard {
        /// Puts the old value back, or removes the variable if there was none.
        fn drop(&mut self) {
            if let Some(ref prev) = self.prev {
                std::env::set_var("TALKOS_TEST_DB_PATH", prev);
            } else {
                std::env::remove_var("TALKOS_TEST_DB_PATH");
            }
        }
    }

    /// Makes an empty index in a folder of its own. The folder is deleted when
    /// the returned TempDir goes away, so the test has to keep it.
    fn create_test_db() -> (Connection, TempDir) {
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join(DB_FILENAME);

        // Create the database
        let _ = std::fs::remove_file(&db_path);
        let conn = Connection::open(&db_path).expect("Failed to open test database");
        conn.execute("PRAGMA foreign_keys = ON", [])
            .expect("Failed to enable foreign keys");

        // Create schema v5 (includes symbol metadata columns, log/history metadata columns, and no composite UNIQUE)
        create_schema_v5(&conn).expect("Failed to create schema");

        (conn, temp_dir)
    }

    /// A new index has its tables, its indexes and the right version numbers.
    #[test]
    fn test_schema_creation() {
        let (conn, _temp_dir) = create_test_db();

        // Verify schema version
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Failed to read schema version");
        assert_eq!(version, 5, "Schema version should be 5");

        // Verify tables exist
        let chunks_exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='chunks'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to check chunks table");
        assert!(chunks_exists, "chunks table should exist");

        let vectors_exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='vectors'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to check vectors table");
        assert!(vectors_exists, "vectors table should exist");

        let meta_exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='meta'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to check meta table");
        assert!(meta_exists, "meta table should exist");

        // Verify indexes exist
        let idx_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name LIKE 'idx_%'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to count indexes");
        assert!(idx_count >= 3, "Should have at least 3 indexes");

        // Verify metadata
        let schema_version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to read schema_version");
        assert_eq!(schema_version, "5");

        let chunker_version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'chunker_version'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to read chunker_version");
        assert_eq!(chunker_version, "mvp_line_v1");

        let vector_version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'vector_version'",
                [],
                |row| row.get(0),
            )
            .expect("Failed to read vector_version");
        assert_eq!(vector_version, "1");
    }

    /// The same place always gives the same id, another place gives another
    /// one, and an id is 64 hex characters.
    #[test]
    fn test_chunk_id_generation() {
        let source = SearchSource::Code;
        let workspace = "talkos-core";
        let path = "talkos-core/src/main.rs";
        let start_line = 1;
        let end_line = 5;

        let id1 = generate_chunk_id(&source, workspace, path, start_line, end_line);
        let id2 = generate_chunk_id(&source, workspace, path, start_line, end_line);

        // Should be deterministic
        assert_eq!(id1, id2, "Chunk IDs should be deterministic");

        // Should be different for different inputs
        let id3 = generate_chunk_id(&source, workspace, path, 1, 6);
        assert_ne!(
            id1, id3,
            "Different line ranges should produce different IDs"
        );

        // Should be hex string
        assert!(
            id1.len() == 64,
            "Chunk ID should be 64 hex characters (32 bytes)"
        );
        assert!(
            id1.chars().all(|c| c.is_ascii_hexdigit()),
            "Chunk ID should be hex"
        );
    }

    /// A saved chunk can be read back with every value it had.
    #[test]
    fn test_insert_and_read_chunk() {
        let (conn, _temp_dir) = create_test_db();

        let source = SearchSource::Code;
        let workspace = "talkos-core";
        let path = "talkos-core/src/main.rs";
        let start_line = 1;
        let end_line = 5;
        let text = "hello world";

        // Insert chunk
        let expected_id = generate_chunk_id(&source, workspace, path, start_line, end_line);
        let chunk_id = insert_chunk(
            &conn,
            &expected_id,
            &source,
            workspace,
            path,
            start_line,
            end_line,
            text,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Verify chunk ID matches generated ID
        assert_eq!(
            chunk_id, expected_id,
            "Returned chunk ID should match generated ID"
        );

        // Read chunk back
        let chunk = get_chunk(&conn, &chunk_id)
            .expect("Failed to read chunk")
            .expect("Chunk should exist");

        assert_eq!(chunk.id, chunk_id);
        assert_eq!(chunk.source, "code");
        assert_eq!(chunk.workspace, workspace);
        assert_eq!(chunk.path, path);
        assert_eq!(chunk.start_line, start_line as i64);
        assert_eq!(chunk.end_line, end_line as i64);
        assert_eq!(chunk.text, text);
        assert!(chunk.updated_at > 0, "updated_at should be set");
    }

    /// A saved vector can be read back with the same numbers.
    #[test]
    fn test_insert_and_read_vector() {
        let (conn, _temp_dir) = create_test_db();

        // First insert a chunk
        let source = SearchSource::Code;
        let workspace = "talkos-core";
        let path = "talkos-core/src/main.rs";
        let start_line = 1;
        let end_line = 5;
        let text = "hello world";

        let chunk_id = generate_chunk_id(&source, workspace, path, start_line, end_line);
        insert_chunk(
            &conn, &chunk_id, &source, workspace, path, start_line, end_line, text, None, None,
            None, None, None, None, None, None,
        )
        .expect("Failed to insert chunk");

        // Insert vector
        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let version = 1;

        insert_vector(&conn, &chunk_id, dims, &vector, version).expect("Failed to insert vector");

        // Read vector back
        let vector_row = get_vector(&conn, &chunk_id, version)
            .expect("Failed to read vector")
            .expect("Vector should exist");

        assert_eq!(vector_row.chunk_id, chunk_id);
        assert_eq!(vector_row.dims, dims);
        assert_eq!(vector_row.vector.len(), dims);
        assert_eq!(vector_row.vector, vector);
        assert_eq!(vector_row.version, version as i64);
        assert!(vector_row.updated_at > 0, "updated_at should be set");
    }

    /// Deleting a chunk deletes its vector too.
    #[test]
    fn test_foreign_key_cascade() {
        let (conn, _temp_dir) = create_test_db();

        // Insert chunk and vector
        let source = SearchSource::Code;
        let workspace = "talkos-core";
        let path = "talkos-core/src/main.rs";
        let start_line = 1;
        let end_line = 5;
        let text = "hello world";

        let chunk_id = generate_chunk_id(&source, workspace, path, start_line, end_line);
        insert_chunk(
            &conn, &chunk_id, &source, workspace, path, start_line, end_line, text, None, None,
            None, None, None, None, None, None,
        )
        .expect("Failed to insert chunk");

        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        insert_vector(&conn, &chunk_id, dims, &vector, 1).expect("Failed to insert vector");

        // Verify vector exists
        let vector_row = get_vector(&conn, &chunk_id, 1).expect("Failed to read vector");
        assert!(vector_row.is_some(), "Vector should exist before deletion");

        // Delete chunk
        delete_chunk(&conn, &chunk_id).expect("Failed to delete chunk");

        // Verify chunk is gone
        let chunk = get_chunk(&conn, &chunk_id).expect("Failed to query chunk");
        assert!(chunk.is_none(), "Chunk should be deleted");

        // Verify vector is cascade deleted
        let vector_row = get_vector(&conn, &chunk_id, 1).expect("Failed to query vector");
        assert!(vector_row.is_none(), "Vector should be cascade deleted");
    }

    /// A vector whose length is not the given one is refused.
    #[test]
    fn test_vector_dimension_validation() {
        let (conn, _temp_dir) = create_test_db();

        let source = SearchSource::Code;
        let chunk_id = generate_chunk_id(&source, "talkos-core", "test.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk_id,
            &source,
            "talkos-core",
            "test.rs",
            1,
            5,
            "test",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Try to insert vector with wrong dimensions
        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3]; // Only 3 elements, not 8

        let result = insert_vector(&conn, &chunk_id, dims, &vector, 1);
        assert!(
            result.is_err(),
            "Should fail when vector length doesn't match dims"
        );
    }

    /// With a workspace in the scope, chunks of other workspaces stay out.
    #[test]
    fn test_fetch_candidates_workspace_filter() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert chunks from different workspaces
        let source = SearchSource::Code;
        let chunk1_id = generate_chunk_id(&source, "talkos-core", "talkos-core/src/main.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk1_id,
            &source,
            "talkos-core",
            "talkos-core/src/main.rs",
            1,
            5,
            "code1",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk2_id =
            generate_chunk_id(&source, "talkos-shell", "talkos-shell/src/main.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk2_id,
            &source,
            "talkos-shell",
            "talkos-shell/src/main.rs",
            1,
            5,
            "code2",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Insert vectors (use VECTOR_DIMS to avoid being skipped)
        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];
        insert_vector(&conn, &chunk1_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");
        insert_vector(&conn, &chunk2_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");

        // Test workspace filter
        let scope = SearchScope {
            workspace: Some("talkos-core".to_string()),
            sources: None,
            path_prefix: None,
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        assert_eq!(
            candidates.len(),
            1,
            "Should return only talkos-core candidates"
        );
        assert_eq!(candidates[0].workspace, "talkos-core");
        assert_eq!(candidates[0].chunk_id, chunk1_id);
    }

    /// With only docs in the scope, code stays out.
    #[test]
    fn test_fetch_candidates_source_filter() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert chunks from different sources
        let chunk1_id = generate_chunk_id(&SearchSource::Code, "talkos-core", "test.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk1_id,
            &SearchSource::Code,
            "talkos-core",
            "test.rs",
            1,
            5,
            "code",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk2_id = generate_chunk_id(&SearchSource::Docs, "talkos-core", "test.md", 1, 5);
        insert_chunk(
            &conn,
            &chunk2_id,
            &SearchSource::Docs,
            "talkos-core",
            "test.md",
            1,
            5,
            "docs",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Insert vectors (use VECTOR_DIMS to avoid being skipped)
        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];
        insert_vector(&conn, &chunk1_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");
        insert_vector(&conn, &chunk2_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");

        // Test source filter (Docs only)
        let scope = SearchScope {
            workspace: None,
            sources: Some(vec![SearchSource::Docs]),
            path_prefix: None,
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        assert_eq!(candidates.len(), 1, "Should return only Docs candidates");
        assert_eq!(candidates[0].source, "docs");
        assert_eq!(candidates[0].chunk_id, chunk2_id);
    }

    /// With a path prefix in the scope, only paths that begin with it are
    /// found.
    #[test]
    fn test_fetch_candidates_path_prefix_filter() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert chunks with different paths
        let source = SearchSource::Code;
        let chunk1_id = generate_chunk_id(&source, "talkos-core", "talkos-core/src/main.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk1_id,
            &source,
            "talkos-core",
            "talkos-core/src/main.rs",
            1,
            5,
            "code1",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk2_id =
            generate_chunk_id(&source, "talkos-core", "talkos-core/tests/test.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk2_id,
            &source,
            "talkos-core",
            "talkos-core/tests/test.rs",
            1,
            5,
            "code2",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Insert vectors (use VECTOR_DIMS to avoid being skipped)
        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];
        insert_vector(&conn, &chunk1_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");
        insert_vector(&conn, &chunk2_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");

        // Test path_prefix filter
        let scope = SearchScope {
            workspace: None,
            sources: None,
            path_prefix: Some("talkos-core/src/".to_string()),
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        assert_eq!(candidates.len(), 1, "Should return only src/ candidates");
        assert!(candidates[0].path.starts_with("talkos-core/src/"));
        assert_eq!(candidates[0].chunk_id, chunk1_id);
    }

    /// Workspace, source and path prefix work together, and the prefix may
    /// leave out the workspace folder.
    #[test]
    fn test_fetch_candidates_combined_filters() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert chunks with various combinations
        let chunk1_id = generate_chunk_id(
            &SearchSource::Code,
            "talkos-core",
            "talkos-core/src/main.rs",
            1,
            5,
        );
        insert_chunk(
            &conn,
            &chunk1_id,
            &SearchSource::Code,
            "talkos-core",
            "talkos-core/src/main.rs",
            1,
            5,
            "code1",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk2_id = generate_chunk_id(
            &SearchSource::Docs,
            "talkos-core",
            "talkos-core/src/README.md",
            1,
            5,
        );
        insert_chunk(
            &conn,
            &chunk2_id,
            &SearchSource::Docs,
            "talkos-core",
            "talkos-core/src/README.md",
            1,
            5,
            "docs1",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk3_id = generate_chunk_id(
            &SearchSource::Code,
            "talkos-shell",
            "talkos-shell/src/main.rs",
            1,
            5,
        );
        insert_chunk(
            &conn,
            &chunk3_id,
            &SearchSource::Code,
            "talkos-shell",
            "talkos-shell/src/main.rs",
            1,
            5,
            "code2",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        // Insert vectors (use VECTOR_DIMS to avoid being skipped)
        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];
        insert_vector(&conn, &chunk1_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");
        insert_vector(&conn, &chunk2_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");
        insert_vector(&conn, &chunk3_id, VECTOR_DIMS, &vector, 1).expect("Failed to insert vector");

        // Test combined filters: workspace + source + path_prefix
        let scope = SearchScope {
            workspace: Some("talkos-core".to_string()),
            sources: Some(vec![SearchSource::Code]),
            // Path prefix without workspace should be augmented by workspace filter
            path_prefix: Some("src/".to_string()),
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        assert_eq!(candidates.len(), 1, "Should return only matching candidate");
        assert_eq!(candidates[0].workspace, "talkos-core");
        assert_eq!(candidates[0].source, "code");
        assert!(candidates[0].path.starts_with("talkos-core/src/"));
        assert_eq!(candidates[0].chunk_id, chunk1_id);
    }

    /// Without a workspace, the prefix "src/" fits in every workspace.
    #[test]
    fn test_fetch_candidates_path_prefix_cross_workspace() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert chunks across workspaces
        let source = SearchSource::Code;
        let chunk_core = generate_chunk_id(&source, "talkos-core", "talkos-core/src/main.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk_core,
            &source,
            "talkos-core",
            "talkos-core/src/main.rs",
            1,
            5,
            "code1",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");
        let chunk_shell =
            generate_chunk_id(&source, "talkos-shell", "talkos-shell/src/main.rs", 1, 5);
        insert_chunk(
            &conn,
            &chunk_shell,
            &source,
            "talkos-shell",
            "talkos-shell/src/main.rs",
            1,
            5,
            "code2",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("Failed to insert chunk");

        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];
        insert_vector(&conn, &chunk_core, VECTOR_DIMS, &vector, 1)
            .expect("Failed to insert vector");
        insert_vector(&conn, &chunk_shell, VECTOR_DIMS, &vector, 1)
            .expect("Failed to insert vector");

        // No workspace filter; path prefix should match both workspaces
        let scope = SearchScope {
            workspace: None,
            sources: None,
            path_prefix: Some("src/".to_string()),
            min_time_utc_ms: None,
            max_time_utc_ms: None,
        };

        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        assert_eq!(
            candidates.len(),
            2,
            "Should return both workspaces for src/ prefix"
        );
        assert!(candidates.iter().any(|c| c.chunk_id == chunk_core));
        assert!(candidates.iter().any(|c| c.chunk_id == chunk_shell));
    }

    /// The rows come back by path and then by line, whatever order they were
    /// saved in.
    #[test]
    fn test_fetch_candidates_deterministic_ordering() {
        use crate::interprocess_communication::messages::SearchScope;

        let (conn, _temp_dir) = create_test_db();

        // Insert multiple chunks with same workspace/source
        let source = SearchSource::Code;
        let paths = vec![
            ("talkos-core/src/b.rs", 1, 5),
            ("talkos-core/src/a.rs", 1, 5),
            ("talkos-core/src/a.rs", 10, 15),
        ];

        let mut chunk_ids = Vec::new();
        // Use VECTOR_DIMS to avoid being skipped
        use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
        let vector = vec![0.1; VECTOR_DIMS];

        for (path, start, end) in paths {
            let chunk_id = generate_chunk_id(&source, "talkos-core", path, start, end);
            insert_chunk(
                &conn,
                &chunk_id,
                &source,
                "talkos-core",
                path,
                start,
                end,
                "code",
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .expect("Failed to insert chunk");
            insert_vector(&conn, &chunk_id, VECTOR_DIMS, &vector, 1)
                .expect("Failed to insert vector");
            chunk_ids.push((chunk_id, path.to_string(), start));
        }

        // Fetch candidates (no filters)
        let scope = SearchScope::default();
        let (candidates, _) =
            fetch_candidates(&conn, &scope, 1).expect("Failed to fetch candidates");

        // Should be ordered by path, then start_line
        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[0].path, "talkos-core/src/a.rs");
        assert_eq!(candidates[0].start_line, 1);
        assert_eq!(candidates[1].path, "talkos-core/src/a.rs");
        assert_eq!(candidates[1].start_line, 10);
        assert_eq!(candidates[2].path, "talkos-core/src/b.rs");
        assert_eq!(candidates[2].start_line, 1);
    }

    /// The guard removes the variable even when the test panics.
    #[test]
    fn test_test_db_path_guard_clears_on_panic() {
        // Ensure env var is removed first
        std::env::remove_var("TALKOS_TEST_DB_PATH");

        let result = std::panic::catch_unwind(|| {
            let temp_path = Path::new("/tmp/test_panic_db.sqlite");
            let _g = TestDbPathGuard::new(temp_path);
            panic!("boom");
        });

        // Assert panic was caught
        assert!(result.is_err());

        // Assert env var is cleaned up after panic
        assert!(std::env::var("TALKOS_TEST_DB_PATH").is_err());
    }

    /// While one thread holds the lock, another has to wait for it.
    #[test]
    fn test_env_lock_is_exclusive() {
        use std::sync::mpsc;
        use std::time::Duration;

        // Main thread acquires the global env mutex
        // Handle poison errors gracefully
        let _main_lock = test_env_lock().lock().unwrap_or_else(|e| e.into_inner());

        // Channel for thread B to signal when it acquires the lock
        let (tx, rx) = mpsc::channel();

        // Spawn thread B that attempts to lock the mutex
        let handle_b = thread::spawn(move || {
            // This will block until main thread releases the lock
            // Handle poison errors gracefully
            let _lock = test_env_lock().lock().unwrap_or_else(|e| e.into_inner());
            // Send message AFTER acquiring the lock
            tx.send(()).unwrap();
        });

        // While main still holds the lock, assert recv_timeout(50ms) times out
        // (B must NOT acquire)
        assert!(
            rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "Thread B should NOT acquire lock while main thread holds it"
        );

        // Drop the main lock
        drop(_main_lock);

        // Assert recv_timeout(250ms) succeeds (B must acquire after release)
        assert!(
            rx.recv_timeout(Duration::from_millis(250)).is_ok(),
            "Thread B should acquire lock after main thread releases it"
        );

        // Wait for thread B to complete
        handle_b.join().unwrap();
    }

    /// Without the variable, the path is the one in the data folder.
    #[test]
    fn test_get_db_path_defaults_when_env_unset() {
        // Remove env var
        std::env::remove_var("TALKOS_TEST_DB_PATH");

        // Call get_db_path()
        let db_path = get_db_path().expect("get_db_path should succeed");
        let db_path_str = db_path.to_string_lossy().to_string();

        // Assert returned path string contains talkos/semantic_index/
        assert!(
            db_path_str.contains("talkos/semantic_index"),
            "Path should contain talkos/semantic_index, got: {}",
            db_path_str
        );

        // Assert it ends with the DB filename
        assert!(
            db_path_str.ends_with("semantic_search.sqlite"),
            "Path should end with semantic_search.sqlite, got: {}",
            db_path_str
        );

        // Assert it is not equal to a temp override path
        let temp_path = "/tmp/test_override.sqlite";
        assert_ne!(
            db_path_str, temp_path,
            "Default path should not equal temp override path"
        );
    }

    /// Written by an older version, with every zero. It becomes shorter and
    /// says the same.
    #[test]
    fn an_old_vector_is_packed_and_stays_what_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_database_at(&dir.path().join("i.sqlite")).unwrap();
        let vector = crate::core::semantic_search::vectorizer::vectorize_text("a red kettle");
        let whole: Vec<u8> = vector.iter().flat_map(|n| n.to_le_bytes()).collect();
        for id in ["one", "two", "three"] {
            insert_chunk(
                &conn,
                id,
                &SearchSource::Chat,
                "global",
                "chat/1",
                1,
                1,
                "a red kettle",
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            insert_vector(&conn, id, vector.len(), &vector, 1).unwrap();
        }
        conn.execute("UPDATE vectors SET vector = ?1", [&whole])
            .unwrap();
        assert!(pack_some(&conn, 2).unwrap());
        assert!(!pack_some(&conn, 2).unwrap());
        let size = "SELECT MAX(length(vector)) FROM vectors";
        let size: i64 = conn.query_row(size, [], |row| row.get(0)).unwrap();
        assert!(size < 100, "{size}");
        for id in ["one", "two", "three"] {
            assert_eq!(get_vector(&conn, id, 1).unwrap().unwrap().vector, vector);
        }
    }
}

// END OF FILE
