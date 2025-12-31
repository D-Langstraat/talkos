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

use blake3;
use rusqlite::{params, Connection, OptionalExtension, Result as SqlResult};

use crate::core::semantic_search::indexer::find_repo_root;
use crate::interprocess_communication::messages::SearchSource;

// ============================================================================
// Constants
// ============================================================================

/// Current schema version
const CURRENT_SCHEMA_VERSION: u32 = 2;

/// Chunker version constant for deterministic IDs
const CHUNKER_VERSION: &str = "mvp_line_v1";

/// Vector version constant
const VECTOR_VERSION: u32 = 1;

/// Database filename
const DB_FILENAME: &str = "semantic_search.sqlite";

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
pub fn get_db_path() -> Result<PathBuf, DatabaseError> {
    let repo_root = find_repo_root().map_err(|e| DatabaseError::RepoRootNotFound(e))?;
    let index_dir = repo_root.join(".talkos").join("semantic_index");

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
            // Fresh database - create schema v2
            create_schema_v2(conn)?;
            Ok(())
        }
        1 => {
            // Migrate from v1 to v2: add files table
            migrate_v1_to_v2(conn)?;
            Ok(())
        }
        v if v < CURRENT_SCHEMA_VERSION => {
            // Future: run migrations sequentially
            Err(DatabaseError::SqlFailed(format!(
                "Database schema version {} is older than current {}, but migrations not implemented yet",
                v, CURRENT_SCHEMA_VERSION
            )))
        }
        2 => {
            // Schema is up to date (v2)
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

// ============================================================================
// Chunk ID Generation
// ============================================================================

/// Generate a deterministic chunk ID using blake3 hash.
///
/// Format: `hex(blake3(source|workspace|path|start_line|end_line|chunker_version))`
pub fn generate_chunk_id(
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
) -> String {
    // Convert SearchSource to string
    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

    // Build input string
    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source_str, workspace, path, start_line, end_line, CHUNKER_VERSION
    );

    // Hash and return hex
    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())
}

// ============================================================================
// Database Operations
// ============================================================================

/// Insert a chunk into the database.
pub fn insert_chunk(
    conn: &Connection,
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
    text: &str,
) -> Result<String, DatabaseError> {
    let chunk_id = generate_chunk_id(source, workspace, path, start_line, end_line);
    let updated_at = chrono::Utc::now().timestamp_millis();

    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

    conn.execute(
        r#"
        INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ON CONFLICT(id) DO UPDATE SET
            source=excluded.source,
            workspace=excluded.workspace,
            path=excluded.path,
            start_line=excluded.start_line,
            end_line=excluded.end_line,
            text=excluded.text,
            updated_at=excluded.updated_at
        "#,
        params![
            chunk_id,
            source_str,
            workspace,
            path,
            start_line as i64,
            end_line as i64,
            text,
            updated_at
        ],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to upsert chunk: {}", e)))?;

    Ok(chunk_id)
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
        "SELECT id, source, workspace, path, start_line, end_line, text, updated_at FROM chunks WHERE id = ?1",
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
            })
        },
    )
    .optional()
}

/// Get a vector by chunk_id and version.
pub fn get_vector(
    conn: &Connection,
    chunk_id: &str,
    version: u32,
) -> SqlResult<Option<VectorRow>> {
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
    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

    if new_chunk_ids.is_empty() {
        // Delete all chunks for this file
        let deleted = conn.execute(
            "DELETE FROM chunks WHERE source = ?1 AND workspace = ?2 AND path = ?3",
            params![source_str, workspace, path],
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to delete stale chunks: {}", e)))?;
        Ok(deleted)
    } else {
        // Use a temporary table approach for better scalability
        conn.execute("CREATE TEMP TABLE IF NOT EXISTS temp_new_ids (id TEXT PRIMARY KEY)", [])
            .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create temp table: {}", e)))?;

        // Insert new chunk IDs into temp table
        for chunk_id in new_chunk_ids {
            conn.execute("INSERT OR IGNORE INTO temp_new_ids (id) VALUES (?1)", [chunk_id])
                .map_err(|e| DatabaseError::SqlFailed(format!("Failed to insert temp id: {}", e)))?;
        }

        // Delete chunks not in temp table
        let deleted = conn.execute(
            r#"
            DELETE FROM chunks
            WHERE source = ?1 AND workspace = ?2 AND path = ?3
            AND id NOT IN (SELECT id FROM temp_new_ids)
            "#,
            params![source_str, workspace, path],
        )
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to delete stale chunks: {}", e)))?;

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
    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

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
    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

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
        params![source_str, workspace, path, mtime_ns, size_bytes as i64, updated_at],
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
    let tx = conn.transaction()
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to start transaction: {}", e)))?;

    // Create temp table
    tx.execute(
        "CREATE TEMP TABLE IF NOT EXISTS temp_current_files (source TEXT NOT NULL, workspace TEXT NOT NULL, path TEXT NOT NULL, PRIMARY KEY (source, workspace, path))",
        [],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to create temp table: {}", e)))?;

    // Bulk insert current file keys
    for (source, workspace, path) in current_files {
        let source_str = match source {
            SearchSource::Code => "code",
            SearchSource::Docs => "docs",
            SearchSource::Logs => "logs",
            SearchSource::History => "history",
        };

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
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to delete chunks for removed files: {}", e)))?;

    // Delete file metadata for missing files
    let files_removed = tx.execute(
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
    tx.commit()
        .map_err(|e| DatabaseError::SqlFailed(format!("Failed to commit cleanup transaction: {}", e)))?;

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

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// Helper to create a test database in a temporary directory
    fn create_test_db() -> (Connection, TempDir) {
        let temp_dir = TempDir::new().expect("Failed to create temp dir");
        let db_path = temp_dir.path().join(DB_FILENAME);

        // Create the database
        let conn = Connection::open(&db_path).expect("Failed to open test database");
        conn.execute("PRAGMA foreign_keys = ON", [])
            .expect("Failed to enable foreign keys");

        // Create schema
        create_schema_v1(&conn).expect("Failed to create schema");

        (conn, temp_dir)
    }

    #[test]
    fn test_schema_creation() {
        let (conn, _temp_dir) = create_test_db();

        // Verify schema version
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Failed to read schema version");
        assert_eq!(version, 1, "Schema version should be 1");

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
            .query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |row| {
                row.get(0)
            })
            .expect("Failed to read schema_version");
        assert_eq!(schema_version, "1");

        let chunker_version: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'chunker_version'", [], |row| {
                row.get(0)
            })
            .expect("Failed to read chunker_version");
        assert_eq!(chunker_version, "mvp_line_v1");

        let vector_version: String = conn
            .query_row("SELECT value FROM meta WHERE key = 'vector_version'", [], |row| {
                row.get(0)
            })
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
        assert_ne!(id1, id3, "Different line ranges should produce different IDs");

        // Should be hex string
        assert!(id1.len() == 64, "Chunk ID should be 64 hex characters (32 bytes)");
        assert!(id1.chars().all(|c| c.is_ascii_hexdigit()), "Chunk ID should be hex");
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
        let chunk_id = insert_chunk(&conn, &source, workspace, path, start_line, end_line, text)
            .expect("Failed to insert chunk");

        // Verify chunk ID matches generated ID
        let expected_id = generate_chunk_id(&source, workspace, path, start_line, end_line);
        assert_eq!(chunk_id, expected_id, "Returned chunk ID should match generated ID");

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

        let chunk_id = insert_chunk(&conn, &source, workspace, path, start_line, end_line, text)
            .expect("Failed to insert chunk");

        // Insert vector
        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let version = 1;

        insert_vector(&conn, &chunk_id, dims, &vector, version)
            .expect("Failed to insert vector");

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

        let chunk_id = insert_chunk(&conn, &source, workspace, path, start_line, end_line, text)
            .expect("Failed to insert chunk");

        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        insert_vector(&conn, &chunk_id, dims, &vector, 1)
            .expect("Failed to insert vector");

        // Verify vector exists
        let vector_row = get_vector(&conn, &chunk_id, 1)
            .expect("Failed to read vector");
        assert!(vector_row.is_some(), "Vector should exist before deletion");

        // Delete chunk
        delete_chunk(&conn, &chunk_id).expect("Failed to delete chunk");

        // Verify chunk is gone
        let chunk = get_chunk(&conn, &chunk_id).expect("Failed to query chunk");
        assert!(chunk.is_none(), "Chunk should be deleted");

        // Verify vector is cascade deleted
        let vector_row = get_vector(&conn, &chunk_id, 1)
            .expect("Failed to query vector");
        assert!(vector_row.is_none(), "Vector should be cascade deleted");
    }

    #[test]
    fn test_vector_dimension_validation() {
        let (conn, _temp_dir) = create_test_db();

        let source = SearchSource::Code;
        let chunk_id = insert_chunk(
            &conn,
            &source,
            "talkos-core",
            "test.rs",
            1,
            5,
            "test",
        )
        .expect("Failed to insert chunk");

        // Try to insert vector with wrong dimensions
        let dims = 8;
        let vector = vec![0.1, 0.2, 0.3]; // Only 3 elements, not 8

        let result = insert_vector(&conn, &chunk_id, dims, &vector, 1);
        assert!(result.is_err(), "Should fail when vector length doesn't match dims");
    }
}

