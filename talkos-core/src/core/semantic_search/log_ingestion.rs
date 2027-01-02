// ============================================================================
// File: talkos-core/src/core/semantic_search/log_ingestion.rs
// Module: Log Ingestion
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads a log file so that a line which is just being written is not indexed
// half finished (ST-0802). The search service uses it for every log.
//
//   - What is returned ends at a line break.
//   - A log that was changed in the last two seconds also loses its last
//     kilobyte, because more may be on its way to the disk.
//   - A file without any line break is taken whole if it is older than that.
//   - The size is not limited here; log_discovery.rs has done that. The caller
//     checks if the text is valid UTF-8.
// ============================================================================

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const TAIL_GUARD_SIZE: u64 = 1024; // bytes
const RECENTLY_MODIFIED_THRESHOLD: u64 = 2_000; // 2 seconds in milliseconds

/// Reads a log and returns its bytes up to a safe end, and how many those are.
///
/// The caller gets an error when the file can not be read. A change time before
/// 1970 gives an error of the kind InvalidData.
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

    // Choose where the text ends, always at a line break if there is one
    let safe_end = if is_recent {
        let safe_region_end = buffer.len().saturating_sub(TAIL_GUARD_SIZE as usize);
        match buffer[..safe_region_end].iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => 0, // No newline in guarded region -> index nothing this pass
        }
    } else {
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => buffer.len(), // No newline at all -> index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok((buffer, safe_end as u64))
}

// END OF FILE
