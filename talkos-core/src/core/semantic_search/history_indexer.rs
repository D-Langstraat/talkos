// ============================================================================
// File: talkos-core/src/core/semantic_search/history_indexer.rs
// Module: History Indexer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Puts the command history into the search index (ST-0803). The search
// service calls it.
//
// The way of the text: find the file, read it safely, cut it into chunks, make
// a vector of each, and save both.
//
//   - Ids: the hash of the place in the file. Indexing again replaces the same
//     rows and adds none, as long as the file only grows at its end.
//   - Every chunk also carries its time and its bytes in the file, so that a
//     search can be limited to a time and a result can be traced back.
//   - A chunk whose byte offset does not fit into the database is skipped.
// ============================================================================

use crate::core::semantic_search::chunker::Chunk;
use crate::core::semantic_search::database;
use crate::core::semantic_search::history_chunker::{chunk_history_jsonl, HistoryChunkCandidate};
use crate::core::semantic_search::history_discovery::{
    history_exists, history_path_abs, history_path_rel,
};
use crate::core::semantic_search::history_ingestion::safe_read_history_jsonl;
use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::SearchSource;
use std::time::{SystemTime, UNIX_EPOCH};

// Part of every chunk id. A new version gives all chunks new ids.
pub const CHUNKER_VERSION_HISTORY: &str = "history_v1";
// The only kind of history so far: commands from a shell.
pub const SOURCE_SUBTYPE_HISTORY: &str = "shell";
// The history belongs to no code folder, so it has this workspace.
pub const WORKSPACE_GLOBAL: &str = "global";

/// Error type for history indexing operations
///
/// An offset that is too big for the database, a problem with the database, or
/// a problem with the file.
#[derive(Debug)]
pub enum IndexError {
    InvalidByteOffset,
    Database(String),
    Discovery(String),
}

impl std::fmt::Display for IndexError {
    /// Writes the error as one line, with its cause.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IndexError::InvalidByteOffset => write!(f, "Invalid byte offset (overflow)"),
            IndexError::Database(msg) => write!(f, "Database error: {}", msg),
            IndexError::Discovery(msg) => write!(f, "Discovery error: {}", msg),
        }
    }
}

impl std::error::Error for IndexError {}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Generate deterministic chunk ID for history chunks (per ST-0801).
///
/// Format: blake3(source|subtype|path|byte_start|byte_end|CHUNKER_VERSION_HISTORY)
/// path = repo-relative (e.g., ".talkos/history/shell.jsonl")
///
/// Example input: "history|shell|.talkos/history/shell.jsonl|0|100|history_v1"
///
/// Returns the hash as 64 hex characters.
pub fn generate_history_chunk_id(
    source: &str,         // Use SearchSource::History.db_str() for DB convention
    source_subtype: &str, // "shell"
    rel_path: &str,       // Repo-relative path
    byte_start: u64,      // Start byte offset in file
    byte_end: u64,        // End byte offset in file
) -> String {
    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source, source_subtype, rel_path, byte_start, byte_end, CHUNKER_VERSION_HISTORY
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes()) // Returns 64-character hex string
}

/// Builds the chunk that goes into the database, with its id and its times.
///
/// `now_utc_ms` is when it was indexed; when the command ran is in the
/// candidate. The same bytes of the file always give the same id. Lines are
/// not counted for the history, so both line numbers are 0. The caller gets
/// `InvalidByteOffset` when an offset does not fit into an i64.
pub fn make_history_chunk_record(
    candidate: &HistoryChunkCandidate,
    now_utc_ms: u64, // index-time (not event-time)
) -> Result<Chunk, IndexError> {
    let source = SearchSource::History;
    let rel_path = history_path_rel();

    // Generate deterministic chunk ID
    let id = generate_history_chunk_id(
        source.db_str(),
        SOURCE_SUBTYPE_HISTORY,
        rel_path,
        candidate.byte_start,
        candidate.byte_end,
    );

    // Convert byte offsets to i64 with checked conversion
    // On overflow, skip chunk deterministically (return error)
    let byte_start_i64: i64 = candidate
        .byte_start
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;
    let byte_end_i64: i64 = candidate
        .byte_end
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;

    Ok(Chunk {
        id,
        source,
        workspace: WORKSPACE_GLOBAL.to_string(),
        path: rel_path.to_string(),
        start_line: 0,
        end_line: 0,
        text: candidate.normalized_text.clone(),
        updated_at_ms: now_utc_ms,
        symbol_kind: None,
        symbol_name: None,
        module_path: None,
        time_start_utc_ms: Some(candidate.timestamp_utc_ms),
        time_end_utc_ms: Some(candidate.timestamp_utc_ms),
        source_subtype: Some(SOURCE_SUBTYPE_HISTORY.to_string()),
        byte_start: Some(byte_start_i64),
        byte_end: Some(byte_end_i64),
    })
}

// ============================================================================
// Public API
// ============================================================================

/// Indexes the whole history file and returns the number of chunks saved.
///
/// A missing file is not an error and gives 0. A file that is too big gives 0
/// as well. An error from the database stops the work; what was saved until
/// then stays.
pub fn index_history() -> Result<usize, IndexError> {
    // Open database
    let conn = database::open_database().map_err(|e| IndexError::Database(e.to_string()))?;

    // Check if history file exists
    if !history_exists() {
        // Missing file is not an error (indexes zero chunks, expected)
        return Ok(0);
    }

    // Get absolute path for I/O
    let abs_path = history_path_abs();
    let _rel_path = history_path_rel();

    // Get current time for safe-read and index-time
    let now_utc_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| IndexError::Database("Time conversion error".to_string()))?
        .as_millis() as u64;

    // Safe read (conditional tail guard)
    let buffer = safe_read_history_jsonl(&abs_path, now_utc_ms).map_err(|e| {
        IndexError::Discovery(format!(
            "Failed to read history file {}: {}",
            abs_path.display(),
            e
        ))
    })?;

    // If buffer is empty (file too large or no safe content), return 0
    if buffer.is_empty() {
        return Ok(0);
    }

    // Chunk history JSONL (per-line UTF-8 validation handled in chunker)
    let candidates = chunk_history_jsonl(&buffer);

    let mut indexed_count = 0;

    // Process each candidate
    for candidate in candidates {
        // Build chunk record (skip on byte offset overflow)
        let chunk_metadata = match make_history_chunk_record(&candidate, now_utc_ms) {
            Ok(chunk) => chunk,
            Err(IndexError::InvalidByteOffset) => {
                // Skip chunk deterministically on byte offset overflow
                continue;
            }
            Err(e) => {
                return Err(e);
            }
        };

        // Vectorize
        let embedding = vectorize_text(&chunk_metadata.text);

        // Store chunk + vector (uses DB upsert - deduplication handled by deterministic chunk_id)
        let chunk_id = chunk_metadata.id.clone();
        database::insert_chunk(
            &conn,
            &chunk_id,
            &chunk_metadata.source,
            &chunk_metadata.workspace,
            &chunk_metadata.path,
            chunk_metadata.start_line,
            chunk_metadata.end_line,
            &chunk_metadata.text,
            chunk_metadata.symbol_kind.as_deref(),
            chunk_metadata.symbol_name.as_deref(),
            chunk_metadata.module_path.as_deref(),
            chunk_metadata.time_start_utc_ms,
            chunk_metadata.time_end_utc_ms,
            chunk_metadata.source_subtype.as_deref(),
            chunk_metadata.byte_start,
            chunk_metadata.byte_end,
        )
        .map_err(|e| IndexError::Database(format!("Failed to upsert chunk: {}", e)))?;

        database::insert_vector(&conn, &chunk_id, VECTOR_DIMS, &embedding, VECTOR_VERSION)
            .map_err(|e| IndexError::Database(format!("Failed to upsert vector: {}", e)))?;

        indexed_count += 1;
    }

    Ok(indexed_count)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The same bytes give the same id, other bytes give another one.
    #[test]
    fn test_generate_history_chunk_id() {
        let id1 =
            generate_history_chunk_id("history", "shell", ".talkos/history/shell.jsonl", 0, 100);
        let id2 =
            generate_history_chunk_id("history", "shell", ".talkos/history/shell.jsonl", 0, 100);

        // Same inputs give the same ID (deterministic)
        assert_eq!(id1, id2);

        // Different byte ranges give different IDs
        let id3 =
            generate_history_chunk_id("history", "shell", ".talkos/history/shell.jsonl", 0, 200);
        assert_ne!(id1, id3);

        // ID is 64-character hex string
        assert_eq!(id1.len(), 64);
    }

    /// A chunk gets the times and bytes of its line and the fixed values of the
    /// history.
    #[test]
    fn test_make_history_chunk_record() {
        let candidate = HistoryChunkCandidate {
            byte_start: 0,
            byte_end: 100,
            timestamp_utc_ms: 1234567890,
            normalized_text: "ts_utc_ms=1234567890\ncmd=cargo build\nout=".to_string(),
        };

        let now_ms = 9876543210;
        let chunk = make_history_chunk_record(&candidate, now_ms).unwrap();

        assert_eq!(chunk.source, SearchSource::History);
        assert_eq!(chunk.workspace, WORKSPACE_GLOBAL);
        assert_eq!(chunk.path, history_path_rel());
        assert_eq!(chunk.start_line, 0);
        assert_eq!(chunk.end_line, 0);
        assert_eq!(chunk.time_start_utc_ms, Some(1234567890));
        assert_eq!(chunk.time_end_utc_ms, Some(1234567890));
        assert_eq!(
            chunk.source_subtype,
            Some(SOURCE_SUBTYPE_HISTORY.to_string())
        );
        assert_eq!(chunk.byte_start, Some(0));
        assert_eq!(chunk.byte_end, Some(100));
        assert_eq!(chunk.updated_at_ms, now_ms);
    }

    /// An offset that is too big for an i64 gives an error and no wrong number.
    #[test]
    fn test_make_history_chunk_record_byte_overflow() {
        // Test byte offset overflow (u64 > i64::MAX)
        let candidate = HistoryChunkCandidate {
            byte_start: 0,
            byte_end: u64::MAX, // Will overflow when converting to i64
            timestamp_utc_ms: 1234567890,
            normalized_text: "test".to_string(),
        };

        let now_ms = 9876543210;
        let result = make_history_chunk_record(&candidate, now_ms);

        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), IndexError::InvalidByteOffset));
    }
}

// END OF FILE
