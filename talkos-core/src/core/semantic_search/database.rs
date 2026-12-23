// ============================================================================
// File: talkos-core/src/core/semantic_search/database.rs
// Module: Semantic Search Database
// ----------------------------------------------------------------------------
// PURPOSE (ST-0201)
// --------
// SQLite schema for semantic search chunks and vectors with versioning.
//
// Features:
//   - Schema versioning using PRAGMA user_version
//   - Deterministic chunk IDs using blake3 hash
//   - Foreign key constraints for data integrity
//   - Migration support for future schema changes
// ============================================================================

use std::fs;
use std::path::PathBuf;
use std::sync::Once;

use blake3;
use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};

use crate::core::fs::repo_root::repo_root;
use crate::interprocess_communication::messages::SearchSource;

// ============================================================================
// Constants
// ============================================================================

/// Current schema version
const CURRENT_SCHEMA_VERSION: u32 = 5;

/// Chunker version constant for deterministic IDs (backward compat, use CHUNKER_VERSION_LINE)
const CHUNKER_VERSION: &str = "mvp_line_v1";

// ============================================================================
// Chunker Version Constants
// ============================================================================

/// Chunker version for line-based chunks
pub const CHUNKER_VERSION_LINE: &str = "mvp_line_v1";

/// Chunker version for AST-based chunks (Tree-sitter)
pub const CHUNKER_VERSION_AST: &str = "mvp_ast_v1";

/// Vector version constant
const VECTOR_VERSION: u32 = 1;

/// Database filename
const DB_FILENAME: &str = "semantic_search.sqlite";

static DB_PATH_LOG_ONCE: Once = Once::new();

// ============================================================================
// Error Types
// ============================================================================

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

/// Get the path to the semantic search database file.
///
/// Returns: `<repo_root>/.talkos/semantic_index/semantic_search.sqlite`
///
/// For testing: If `TALKOS_TEST_DB_PATH` environment variable is set,
/// use that path directly (useful for self-contained tests).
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

    // ST-0595: Use centralized repo_root with caching and env override
    let repo_root_path = repo_root();
    let index_dir = repo_root_path.join(".talkos").join("semantic_index");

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

/// Open database connection and ensure schema is up to date.
pub fn open_database() -> Result<Connection, DatabaseError> {
    let db_path = get_db_path()?;
    DB_PATH_LOG_ONCE.call_once(|| {
        eprintln!("Semantic DB path: {}", db_path.display());
    });

    let conn = Connection::open(&db_path)
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to open database: {}", e)))?;

    // Enable foreign keys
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

/// Ensure database schema is at the current version.
fn ensure_schema(conn: &Connection) -> Result<(), DatabaseError> {
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to read schema version: {}", e)))?;

    match version {
        0 => {
            // Fresh database: create latest schema (v5)
            create_schema_v5(conn)?;
            Ok(())
        }
        1 => {
            // v1→v2→v3→v4→v5
            migrate_v1_to_v2(conn)?;
            migrate_v2_to_v3(conn)?;
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        2 => {
            // v2→v3→v4→v5
            migrate_v2_to_v3(conn)?;
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        3 => {
            // v3→v4→v5
            migrate_v3_to_v4(conn)?;
            migrate_v4_to_v5(conn)?;
            Ok(())
        }
        4 => {
            // v4→v5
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

/// Create schema version 1.
fn create_schema_v1(conn: &Connection) -> Result<(), DatabaseError> {
    conn.execute_batch(
        r#"
        -- Chunks table: stores code/documentation chunks
        CREATE TABLE IF NOT EXISTS chunks (
            id TEXT PRIMARY KEY,
            source TEXT NOT NULL,
            workspace TEXT NOT NULL,
            path TEXT NOT NULL,
            start_line INTEGER NOT NULL,
            end_line INTEGER NOT NULL,
            text TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            UNIQUE(source, workspace, path, start_line, end_line)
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

        -- Indexes for performance
        CREATE INDEX IF NOT EXISTS idx_chunks_workspace_path
        ON chunks(workspace, path);

        CREATE INDEX IF NOT EXISTS idx_chunks_source
        ON chunks(source);

        CREATE INDEX IF NOT EXISTS idx_vectors_version
        ON vectors(version);

        -- Set schema version
        PRAGMA user_version = 1;

        -- Insert initial metadata
        INSERT OR IGNORE INTO meta (key, value) VALUES
            ('schema_version', '1'),
            ('chunker_version', 'mvp_line_v1'),
            ('vector_version', '1');
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create schema: {}", e)))?;

    Ok(())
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

/// Create schema version 2 (includes files table from the start).
fn create_schema_v2(conn: &Connection) -> Result<(), DatabaseError> {
    // First create v1 schema
    create_schema_v1(conn)?;

    // Then add v2 additions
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
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v2 schema: {}", e)))?;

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

    // Add temporal metadata
    conn.execute(
        "ALTER TABLE chunks ADD COLUMN time_start_utc_ms INTEGER NULL",
        [],
    )
    .map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to add time_start_utc_ms column: {}", e))
    })?;

    conn.execute(
        "ALTER TABLE chunks ADD COLUMN time_end_utc_ms INTEGER NULL",
        [],
    )
    .map_err(|e| {
        DatabaseError::SqlFailed(format!("Failed to add time_end_utc_ms column: {}", e))
    })?;

    // Add source subtype discriminator
    conn.execute("ALTER TABLE chunks ADD COLUMN source_subtype TEXT NULL", [])
        .map_err(|e| {
            DatabaseError::SqlFailed(format!("Failed to add source_subtype column: {}", e))
        })?;

    // Add byte offset storage
    conn.execute("ALTER TABLE chunks ADD COLUMN byte_start INTEGER NULL", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to add byte_start column: {}", e)))?;

    conn.execute("ALTER TABLE chunks ADD COLUMN byte_end INTEGER NULL", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to add byte_end column: {}", e)))?;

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

/// Create schema version 3 (includes files table and symbol metadata columns from the start).
fn create_schema_v3(conn: &Connection) -> Result<(), DatabaseError> {
    // First create v1 schema
    create_schema_v1(conn)?;

    // Then add v2 additions (files table)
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
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v2 additions: {}", e)))?;

    // Then add v3 additions (symbol metadata columns)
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
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v3 schema: {}", e)))?;

    Ok(())
}

/// Create schema version 4 (includes files table, symbol metadata columns, and log/history metadata columns from the start).
fn create_schema_v4(conn: &Connection) -> Result<(), DatabaseError> {
    // First create v1 schema
    create_schema_v1(conn)?;

    // Then add v2 additions (files table)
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
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v2 additions: {}", e)))?;

    // Then add v3 additions (symbol metadata columns)
    conn.execute_batch(
        r#"
        -- Add symbol metadata columns to chunks table (nullable for backward compatibility)
        ALTER TABLE chunks ADD COLUMN symbol_kind TEXT;
        ALTER TABLE chunks ADD COLUMN symbol_name TEXT;
        ALTER TABLE chunks ADD COLUMN module_path TEXT;
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v3 additions: {}", e)))?;

    // Then add v4 additions (log/history metadata columns)
    conn.execute_batch(
        r#"
        -- Add log/history metadata columns to chunks table (nullable for backward compatibility)
        ALTER TABLE chunks ADD COLUMN time_start_utc_ms INTEGER;
        ALTER TABLE chunks ADD COLUMN time_end_utc_ms INTEGER;
        ALTER TABLE chunks ADD COLUMN source_subtype TEXT;
        ALTER TABLE chunks ADD COLUMN byte_start INTEGER;
        ALTER TABLE chunks ADD COLUMN byte_end INTEGER;

        -- Set schema version
        PRAGMA user_version = 4;

        -- Update meta table to reflect new schema version
        UPDATE meta SET value = '4' WHERE key = 'schema_version';
        "#,
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create v4 schema: {}", e)))?;

    Ok(())
}

/// Migrate schema from version 4 to version 5.
///
/// Removes composite UNIQUE constraint (source, workspace, path, start_line, end_line) and adds
/// performance indexes including time scoping index for ST-0804 filtering.
fn migrate_v4_to_v5(conn: &Connection) -> Result<(), DatabaseError> {
    println!("🔄 Migrating schema v4 → v5 (removing composite UNIQUE constraint, adding performance indexes).");

    // Temporarily disable foreign key enforcement during table rebuild
    conn.execute("PRAGMA foreign_keys = OFF", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to disable foreign keys: {}", e)))?;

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

    // Re-enable foreign key enforcement
    conn.execute("PRAGMA foreign_keys = ON", [])
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to enable foreign keys: {}", e)))?;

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

/// Generate chunk ID with explicit chunker version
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

/// Insert a chunk into the database.
///
/// Takes pre-computed chunk ID and optional symbol metadata.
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

/// Insert a vector for a chunk.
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

    // Convert f32 slice to little-endian bytes
    let mut bytes = Vec::with_capacity(dims * 4);
    for &val in vector {
        bytes.extend_from_slice(&val.to_le_bytes());
    }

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

/// Get a chunk by ID.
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

/// Get a vector by chunk_id and version.
pub fn get_vector(conn: &Connection, chunk_id: &str, version: u32) -> SqlResult<Option<VectorRow>> {
    conn.query_row(
        "SELECT chunk_id, dims, vector, version, updated_at FROM vectors WHERE chunk_id = ?1 AND version = ?2",
        params![chunk_id, version as i64],
        |row| {
            let dims: i64 = row.get(1)?;
            let vector_bytes: Vec<u8> = row.get(2)?;

            // Convert bytes back to f32 slice
            let mut vector = Vec::with_capacity(dims as usize);
            for chunk in vector_bytes.chunks_exact(4) {
                let val = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                vector.push(val);
            }

            Ok(VectorRow {
                chunk_id: row.get(0)?,
                dims: dims as usize,
                vector,
                version: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Delete a chunk (vectors will be cascade deleted).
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

/// Get count of chunks in the database.
pub fn count_chunks(conn: &Connection) -> Result<usize, DatabaseError> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM chunks", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to count chunks: {}", e)))?;
    Ok(count as usize)
}

/// Get count of vectors in the database.
pub fn count_vectors(conn: &Connection) -> Result<usize, DatabaseError> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM vectors", [], |row| row.get(0))
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to count vectors: {}", e)))?;
    Ok(count as usize)
}

/// Fetch candidate chunks with vectors that match the search scope (ST-0301).
///
/// Filters candidates by workspace, source, and path_prefix before cosine similarity ranking.
/// Returns candidates ordered deterministically for stable tests/debugging.
///
/// # Arguments
/// * `conn` - Database connection
/// * `scope` - Search scope filters (workspace, sources, path_prefix)
/// * `vector_version` - Vector version to fetch (typically 1)
///
/// # Returns
/// Tuple of (candidate rows with chunk metadata and decoded vectors, count of skipped invalid vectors)
/// ST-0304F: Returns skipped count for log throttling
pub fn fetch_candidates(
    conn: &Connection,
    scope: &crate::interprocess_communication::messages::SearchScope,
    vector_version: u32,
) -> Result<(Vec<CandidateRow>, u32), DatabaseError> {
    use crate::interprocess_communication::messages::SearchSource;

    // Build SQL query incrementally
    let mut sql = String::from(
        r#"
        SELECT c.id, c.source, c.workspace, c.path, c.start_line, c.end_line, c.text, v.dims, v.vector
        FROM chunks c
        JOIN vectors v ON v.chunk_id = c.id
        WHERE v.version = ?1
        "#,
    );

    // Track parameter index
    let mut param_idx = 2;

    // Add workspace filter if present
    if let Some(ref workspace) = scope.workspace {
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
                .filter(|s| !s.is_empty())
                .last()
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
    if let Some(min_time) = scope.min_time_utc_ms {
        // Filter Logs/History rows by event time (overlap semantics)
        // Leaves Code/Docs rows unaffected
        sql.push_str(&format!(" AND (c.source NOT IN ('logs', 'history') OR (c.time_start_utc_ms IS NOT NULL AND c.time_end_utc_ms IS NOT NULL AND c.time_end_utc_ms >= ?{}))", param_idx));
        param_idx += 1;
    }

    // Add deterministic ordering
    sql.push_str(" ORDER BY c.path ASC, c.start_line ASC");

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

    let rows = stmt
        .query_map(rusqlite::params_from_iter(param_refs.iter()), |row| {
            let chunk_id: String = row.get(0)?;
            let source: String = row.get(1)?;
            let workspace: String = row.get(2)?;
            let path: String = row.get(3)?;
            let start_line: i64 = row.get(4)?;
            let end_line: i64 = row.get(5)?;
            let text: String = row.get(6)?;
            let dims: i64 = row.get(7)?;
            let vector_bytes: Vec<u8> = row.get(8)?;

            // Decode vector from bytes
            let mut vector = Vec::with_capacity(dims as usize);
            for chunk in vector_bytes.chunks_exact(4) {
                let val = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                vector.push(val);
            }

            Ok(CandidateRow {
                chunk_id,
                source,
                workspace,
                path,
                start_line,
                end_line,
                text,
                dims: dims as usize,
                vector,
            })
        })
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to execute query: {}", e)))?;

    // Collect results with dims/version sanity checks (ST-0304F: count skipped invalid vectors)
    use crate::core::semantic_search::vectorizer::VECTOR_DIMS;
    let mut candidates = Vec::new();
    let mut skipped_invalid_vectors: u32 = 0;

    for row_result in rows {
        let row = row_result.map_err(|e| {
            DatabaseError::SqlFailed(format!("Failed to read candidate row: {}", e))
        })?;

        // Guard: Skip candidates with wrong dims or version (sanity check)
        // Note: version is already filtered in SQL, but we double-check dims here
        if row.dims != VECTOR_DIMS {
            // Skip this candidate (don't crash, don't log per-row - ST-0304F)
            skipped_invalid_vectors += 1;
            continue;
        }

        // Verify vector length matches dims
        if row.vector.len() != VECTOR_DIMS {
            // Skip this candidate (don't crash, don't log per-row - ST-0304F)
            skipped_invalid_vectors += 1;
            continue;
        }

        candidates.push(row);
    }

    // Return candidates and skipped count
    Ok((candidates, skipped_invalid_vectors))
}

/// Check if a file is unchanged (same mtime_ns and size_bytes).
///
/// Returns Some((mtime_ns, size_bytes)) if file exists and matches, None if new/changed.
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

/// Upsert file metadata in the files table.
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

/// Clean up deleted files using temp-table set diff (Approach B).
///
/// Removes chunks, vectors, and file metadata for files that no longer exist.
/// Returns the number of files removed.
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

    // Delete chunks for missing files (vectors cascade automatically)
    tx.execute(
        r#"
        DELETE FROM chunks
        WHERE NOT EXISTS (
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
        WHERE NOT EXISTS (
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

/// Chunk row from database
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

/// Vector row from database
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
/// Represents a chunk with its vector, ready for cosine similarity ranking.
#[derive(Debug, Clone)]
pub struct CandidateRow {
    /// Chunk ID (primary key)
    pub chunk_id: String,
    /// Source type (code, docs, logs, history)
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
    /// Decoded vector (f32 values)
    pub vector: Vec<f32>,
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;
    use tempfile::TempDir;

    // Global lock for test environment variable access
    static TEST_ENV_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();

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
        fn drop(&mut self) {
            if let Some(ref prev) = self.prev {
                std::env::set_var("TALKOS_TEST_DB_PATH", prev);
            } else {
                std::env::remove_var("TALKOS_TEST_DB_PATH");
            }
        }
    }

    /// Helper to create a test database in a temporary directory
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

    #[test]
    fn test_get_db_path_defaults_when_env_unset() {
        // Remove env var
        std::env::remove_var("TALKOS_TEST_DB_PATH");

        // Call get_db_path()
        let db_path = get_db_path().expect("get_db_path should succeed");
        let db_path_str = db_path.to_string_lossy().to_string();

        // Assert returned path string contains .talkos/semantic_index/
        assert!(
            db_path_str.contains(".talkos/semantic_index"),
            "Path should contain .talkos/semantic_index, got: {}",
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
}
