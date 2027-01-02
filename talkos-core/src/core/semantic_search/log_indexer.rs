// ============================================================================
// File: talkos-core/src/core/semantic_search/log_indexer.rs
// Module: Log Indexer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Builds the chunk that is saved in the search index for one piece of a log
// (ST-0802). log_chunker.rs cuts the piece out, the search service saves the
// chunk that comes from here.
//
//   - Ids: the hash of the file and the bytes in it. Indexing the same log
//     again replaces its rows and adds none.
//   - Every chunk also carries its times and its bytes, so that a search can be
//     limited to a time and a result can be traced back.
//   - An offset that does not fit into the database gives an error, never a
//     wrong number.
// ============================================================================

use crate::core::semantic_search::chunker::Chunk;
use crate::interprocess_communication::messages::SearchSource;
use std::path::Path;

// Part of every chunk id. A new version gives all chunks new ids.
pub const CHUNKER_VERSION_LOG: &str = "logs_v1";

/// Error type for log indexing operations
///
/// An offset that is too big for the database, a wrong time, or a problem with
/// the database or with finding the logs.
#[derive(Debug)]
pub enum IndexError {
    InvalidByteOffset,
    TimeError,
    Database(String),
    Discovery(String),
}

impl std::fmt::Display for IndexError {
    /// Writes the error as one line, with its cause.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IndexError::InvalidByteOffset => write!(f, "Invalid byte offset (overflow)"),
            IndexError::TimeError => write!(f, "Time conversion error"),
            IndexError::Database(msg) => write!(f, "Database error: {}", msg),
            IndexError::Discovery(msg) => write!(f, "Discovery error: {}", msg),
        }
    }
}

impl std::error::Error for IndexError {}

/// Generate deterministic chunk ID for log chunks (per ST-0801).
///
/// Format: blake3(source|subtype|path|byte_start|byte_end|CHUNKER_VERSION_LOG)
/// path = repo-relative (e.g., ".talkos/logs/build/build_2026-01-06_14-00.log")
///
/// Returns the hash as 64 hex characters.
pub fn generate_log_chunk_id(
    source: &SearchSource, // Use source.db_str() for DB convention
    source_subtype: &str,  // "runtime" or "build"
    path: &str,            // Repo-relative path
    byte_start: u64,       // Start byte offset in file
    byte_end: u64,         // End byte offset in file
) -> String {
    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source.db_str(),
        source_subtype,
        path,
        byte_start,
        byte_end,
        CHUNKER_VERSION_LOG
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes()) // Returns 64-character hex string
}

/// Builds the chunk for one piece of a log, with its id.
///
/// `now_utc_ms` is when it is indexed, the other two times say when the things
/// in it happened. The same bytes of the same file always give the same id.
/// Lines are not counted for logs, so both line numbers are 0. The caller gets
/// `InvalidByteOffset` when an offset does not fit into an i64.
#[allow(clippy::too_many_arguments)]
pub fn build_log_chunk(
    chunk_text: &str,
    path_rel: &Path, // MUST be repo-relative (".talkos/<path>")
    subtype: &str,   // "runtime" | "build"
    byte_start: u64,
    byte_end: u64,
    time_start_utc_ms: i64,
    time_end_utc_ms: i64,
    now_utc_ms: u64, // index-time (not event-time)
) -> Result<Chunk, IndexError> {
    let source = SearchSource::Logs;
    let path = path_rel.to_string_lossy().to_string();

    let id = generate_log_chunk_id(&source, subtype, &path, byte_start, byte_end);

    // Convert byte offsets to i64 with checked conversion
    // On overflow, skip chunk deterministically (return error)
    let byte_start_i64: i64 = byte_start
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;
    let byte_end_i64: i64 = byte_end
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;

    Ok(Chunk {
        id,
        source,
        workspace: "global".to_string(),
        path,
        start_line: 0,
        end_line: 0,
        text: chunk_text.to_string(),
        updated_at_ms: now_utc_ms,
        symbol_kind: None,
        symbol_name: None,
        module_path: None,
        time_start_utc_ms: Some(time_start_utc_ms),
        time_end_utc_ms: Some(time_end_utc_ms),
        source_subtype: Some(subtype.to_string()),
        byte_start: Some(byte_start_i64),
        byte_end: Some(byte_end_i64),
    })
}

// END OF FILE
