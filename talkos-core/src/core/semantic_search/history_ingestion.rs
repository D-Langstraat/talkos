// ============================================================================
// File: talkos-core/src/core/semantic_search/history_ingestion.rs
// Module: History Ingestion
// ----------------------------------------------------------------------------
// PURPOSE (ST-0803)
// --------
// Safe reading of history JSONL file with conditional tail guard to prevent
// indexing partial trailing writes.
//
// Features:
//   - Conditional tail guard (only if mtime <= 2s)
//   - Safe-end at last newline (never partial trailing writes)
//   - File size cap enforcement
// ============================================================================

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const RECENTLY_MODIFIED_THRESHOLD_MS: u64 = 2_000; // 2 seconds in milliseconds
const HISTORY_MAX_BYTES: u64 = 8_388_608; // 8 MB hard cap

/// Safely read history JSONL file with conditional tail guard.
///
/// Returns the file content (as bytes) truncated to safe_end.
/// If the file was recently modified (mtime <= 2s), applies tail guard
/// to prevent indexing partial trailing writes.
///
/// LOCKED: If file size exceeds HISTORY_MAX_BYTES, return empty buffer
/// (increment counter + debug log) and skip indexing for this pass.
///
/// LOCKED: Convert any SystemTimeError to io::ErrorKind::InvalidData deterministically.
pub fn safe_read_history_jsonl(abs_path: &Path, now_ms: u64) -> io::Result<Vec<u8>> {
    let metadata = fs::metadata(abs_path)?;
    let file_size = metadata.len();

    // LOCKED: Check file size cap
    if file_size > HISTORY_MAX_BYTES {
        eprintln!(
            "[DEBUG] Skipping history file (exceeds {} bytes): {:?}",
            HISTORY_MAX_BYTES, abs_path
        );
        return Ok(Vec::new()); // Return empty buffer (not an error)
    }

    let mtime_ms = metadata
        .modified()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as u64;

    let is_recent = now_ms.saturating_sub(mtime_ms) <= RECENTLY_MODIFIED_THRESHOLD_MS;

    // Read full file (size already bounded by HISTORY_MAX_BYTES check)
    let mut file = File::open(abs_path)?;
    let mut buffer = Vec::with_capacity(file_size as usize);
    file.read_to_end(&mut buffer)?;

    // Safe-end selection (LOCKED, newline-based, deterministic):
    let safe_end = if is_recent {
        // Recently modified: only index through last newline
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1, // Include the newline
            None => 0,            // No newline anywhere → index nothing this pass
        }
    } else {
        // Stable file: index through last newline, or full buffer if no newline
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1, // Include the newline
            None => buffer.len(), // No newline at all → index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok(buffer)
}
