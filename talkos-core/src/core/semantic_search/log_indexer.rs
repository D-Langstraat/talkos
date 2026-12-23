// ============================================================================
// File: talkos-core/src/core/semantic_search/log_indexer.rs
// Module: Log Indexer
// ----------------------------------------------------------------------------
// PURPOSE (ST-0802)
// --------
// Generates deterministic chunk IDs and builds Chunk structs with required
// schema v4 metadata for log chunks.
//
// Features:
//   - Deterministic chunk IDs (blake3 hash)
//   - Schema v4 metadata population
//   - Byte offset conversion with overflow handling
// ============================================================================

use std::path::Path;

use crate::core::semantic_search::chunker::Chunk;
use crate::interprocess_communication::messages::SearchSource;

pub const CHUNKER_VERSION_LOG: &str = "logs_v1";

/// Error type for log indexing operations
#[derive(Debug)]
pub enum IndexError {
    InvalidByteOffset,
    TimeError,
    Database(String),
    Discovery(String),
}

impl std::fmt::Display for IndexError {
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

/// Build a Chunk struct with required schema v4 metadata for log chunks.
///
/// CRITICAL: The `id` field is the PRIMARY IDENTITY for chunks.
/// It is deterministic (same byte range → same ID) and stable across re-indexing.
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
