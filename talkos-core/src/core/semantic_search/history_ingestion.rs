// ============================================================================
// File: talkos-core/src/core/semantic_search/history_ingestion.rs
// Module: History Ingestion
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads the history file so that a line which is just being written is not
// indexed half finished (ST-0803). history_indexer.rs uses it.
//
//   - What is returned ends at the last line break.
//   - A file without any line break is taken whole if nobody has written to it
//     for more than two seconds. Before that, nothing of it is taken.
//   - A file over 8 MB is not read at all.
// ============================================================================

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

const RECENTLY_MODIFIED_THRESHOLD_MS: u64 = 2_000; // 2 seconds in milliseconds
const HISTORY_MAX_BYTES: u64 = 8_388_608; // 8 MB hard cap

/// Reads the history file and returns its bytes up to a safe end.
///
/// `now_ms` is the time now, in milliseconds since 1970. It is compared with
/// the change time of the file to see if someone may still be writing.
///
/// A file over HISTORY_MAX_BYTES gives an empty result and a note on stderr,
/// not an error. A change time before 1970 gives an error of the kind
/// InvalidData.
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

    // Choose where the text ends. The two cases differ only for a file without
    // any line break.
    let safe_end = if is_recent {
        // Recently modified: only index through last newline
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1, // Include the newline
            None => 0,            // No newline anywhere -> index nothing this pass
        }
    } else {
        // Stable file: index through last newline, or full buffer if no newline
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1, // Include the newline
            None => buffer.len(), // No newline at all -> index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok(buffer)
}

// END OF FILE
