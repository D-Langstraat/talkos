// ============================================================================
// File: talkos-core/src/core/semantic_search/log_ingestion.rs
// Module: Log Ingestion
// ----------------------------------------------------------------------------
// PURPOSE (ST-0802)
// --------
// Safe reading of log files with conditional tail guard to prevent
// indexing partial trailing writes.
//
// Features:
//   - Conditional tail guard (only if mtime <= 2s)
//   - Safe-end at last newline (never partial trailing writes)
//   - UTF-8 validation happens at pipeline level (not here)
// ============================================================================

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const TAIL_GUARD_SIZE: u64 = 1024;  // bytes
const RECENTLY_MODIFIED_THRESHOLD: u64 = 2_000;  // 2 seconds in milliseconds

/// Safely read a log file with conditional tail guard.
///
/// Returns the file content (as bytes) and the safe byte count.
/// If the file was recently modified (mtime <= 2s), applies tail guard
/// to prevent indexing partial trailing writes.
///
/// LOCKED: Convert any SystemTimeError to io::ErrorKind::InvalidData deterministically.
pub fn safe_read_log(path: &Path) -> io::Result<(Vec<u8>, u64)> {
    let metadata = fs::metadata(path)?;
    let file_size = metadata.len();
    let mtime_ms = metadata
        .modified()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as u64;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as u64;

    let is_recent = now_ms.saturating_sub(mtime_ms) <= RECENTLY_MODIFIED_THRESHOLD;

    // Read full file (size already bounded by discovery)
    let mut file = File::open(path)?;
    let mut buffer = Vec::with_capacity(file_size as usize);
    file.read_to_end(&mut buffer)?;

    // Safe-end selection (LOCKED, newline-based, deterministic):
    let safe_end = if is_recent {
        let safe_region_end = buffer.len().saturating_sub(TAIL_GUARD_SIZE as usize);
        match buffer[..safe_region_end].iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => 0,  // No newline in guarded region → index nothing this pass
        }
    } else {
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => buffer.len(),  // No newline at all → index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok((buffer, safe_end as u64))
}
