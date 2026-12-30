// ============================================================================
// File: talkos-core/src/core/semantic_search/log_chunker.rs
// Module: Log Chunker
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Cuts a log file into pieces that help to find a problem (ST-0802). The
// search service calls it for every log that it indexes.
//
//   - A log with errors: only the errors become chunks, each with the lines
//     that follow it. The rest of that log is not indexed.
//   - A build log without errors is cut into blocks of 200 lines.
//   - A runtime log without errors is cut into pieces of up to 30 seconds.
//   - An error block that is too big is cut at its end, never dropped.
//   - Every chunk knows its exact bytes in the file.
//
// The caller has to check first that the file is valid UTF-8. The functions
// that cut the text panic otherwise.
// ============================================================================

use chrono::{Local, TimeZone, Utc};

const MAX_CHUNK_BYTES: usize = 10_000; // 10 KB
const MAX_CHUNK_LINES: usize = 500;
const ERROR_CONTEXT_LINES: usize = 5; // Trailing lines after blank line

// For a build log that has no errors.
const FIXED_BLOCK_LINES: usize = 200;
// For a runtime log that has no errors.
const TIME_WINDOW_SECS: u64 = 30;

/// One piece of a log: its text, its first and last moment, and its bytes in
/// the file (`byte_end` is the first byte after it).
#[derive(Debug, Clone)]
pub struct LogChunk {
    pub text: String,
    pub time_start: i64, // UTC epoch ms
    pub time_end: i64,   // UTC epoch ms
    pub byte_start: u64,
    pub byte_end: u64,
}

// ============================================================================
// Internal Helpers: Lines and Bytes
// ============================================================================

/// Returns where each line begins: the value at index n is the byte offset of
/// line n, counted from zero.
///
/// If the file ends with a line break, there is one more entry, for the empty
/// rest after it.
pub fn build_line_offset_table(content: &[u8]) -> Vec<usize> {
    let mut offsets = vec![0]; // Line 0 starts at byte 0

    for (i, &byte) in content.iter().enumerate() {
        if byte == b'\n' {
            offsets.push(i + 1); // Next line starts after newline
        }
    }

    offsets
}

/// Returns the bytes that a range of lines takes, as (start, end).
///
/// The ends do not belong to the ranges: `line_end` is the first line after
/// them, and the returned end is the first byte after them. A line beyond the
/// last one counts as the end of the file, `content_len`.
pub fn line_range_to_byte_range(
    line_start: usize,
    line_end: usize, // Exclusive
    line_offsets: &[usize],
    content_len: usize,
) -> (u64, u64) {
    let byte_start = if line_start < line_offsets.len() {
        line_offsets[line_start]
    } else {
        content_len // Beyond last line
    };
    let byte_end = if line_end < line_offsets.len() {
        line_offsets[line_end]
    } else {
        content_len // Last line extends to EOF
    };

    (byte_start as u64, byte_end as u64)
}

/// Cuts a chunk to at most `max_bytes` and returns its text and its new end in
/// the file.
///
/// The cut comes after the last complete line that fits. A single line that is
/// longer than the limit is cut inside, but never inside a character.
/// `byte_start` is where the chunk begins in the file.
pub fn truncate_chunk_deterministically(
    chunk_bytes: &[u8],
    byte_start: u64,
    max_bytes: usize,
) -> (String, u64) {
    // Truncate to max_bytes (prefer byte cap)
    let truncate_at = chunk_bytes.len().min(max_bytes);

    // Find last newline before truncate point (newline-safe end)
    let safe_truncate = match chunk_bytes[..truncate_at].iter().rposition(|&b| b == b'\n') {
        Some(pos) => pos + 1, // Include the newline
        None => {
            // No newline found: walk backward to last valid UTF-8 boundary
            let mut candidate = truncate_at;
            while candidate > 0 {
                if std::str::from_utf8(&chunk_bytes[..candidate]).is_ok() {
                    break;
                }
                candidate -= 1;
            }
            candidate
        }
    };

    let truncated_bytes = &chunk_bytes[..safe_truncate];
    // The caller has checked the whole file, and a cut after a line break or at
    // a checked place keeps it valid.
    let truncated_text = std::str::from_utf8(truncated_bytes)
        .expect("UTF-8 validated at pipeline level")
        .to_string();
    let truncated_byte_end = byte_start + safe_truncate as u64;

    (truncated_text, truncated_byte_end)
}

// ============================================================================
// Internal Helpers: Times
// ============================================================================

/// Returns the start time of a build from the header of its log, in
/// milliseconds since 1970, or None when there is none.
///
/// The line looks like "Build started: [YYYY-MM-DD HH:MM:SS] UTC" and has to
/// be one of the first 20.
pub fn parse_build_header(content: &str) -> Option<i64> {
    // Scan first 20 lines for "Build started:" line
    for line in content.lines().take(20) {
        if let Some(rest) = line.strip_prefix("Build started:") {
            // Try to parse timestamp: [YYYY-MM-DD HH:MM:SS] UTC
            if let Some(ts_start) = rest.find('[') {
                let after_bracket = &rest[ts_start + 1..];
                if let Some(ts_end) = after_bracket.find(']') {
                    let timestamp_str = &after_bracket[..ts_end];
                    // Parse as UTC (explicit in header)
                    if let Ok(naive) =
                        chrono::NaiveDateTime::parse_from_str(timestamp_str, "%Y-%m-%d %H:%M:%S")
                    {
                        // Treat as UTC (header says "UTC")
                        let utc_dt = chrono::DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
                        return Some(utc_dt.timestamp_millis());
                    }
                }
            }
        }
    }
    None
}

/// Returns the last time in a runtime log, or None.
///
/// Looks from the end for a line that begins with "[" and reads the time in
/// those brackets. If it is not a time, the answer is None and no earlier line
/// is tried. The log holds local time; the result is UTC, in milliseconds.
pub fn parse_last_timestamp(text: &str) -> Option<i64> {
    for line in text.lines().rev() {
        if let Some(ts_str) = line.strip_prefix('[').and_then(|s| s.split(']').next()) {
            // The log does not say its time zone, so it is taken as local time. When
            // the clocks go back, one hour happens twice: the earlier one is used.
            let naive = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S").ok()?;
            let local_dt = Local.from_local_datetime(&naive).earliest()?;
            return Some(local_dt.with_timezone(&Utc).timestamp_millis());
        }
    }
    None
}

/// Returns the first and the last time in a piece of a runtime log, as UTC
/// milliseconds.
///
/// Every line that begins with "[" must hold a time there. None if one does
/// not, or if there is no such line at all.
pub fn parse_timestamps_from_content(text: &str) -> Option<(i64, i64)> {
    let mut first: Option<i64> = None;
    let mut last: Option<i64> = None;

    for line in text.lines() {
        if let Some(ts_str) = line.strip_prefix('[').and_then(|s| s.split(']').next()) {
            let naive = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S").ok()?;
            let local_dt = Local.from_local_datetime(&naive).earliest()?;
            let utc_ms = local_dt.with_timezone(&Utc).timestamp_millis();
            if first.is_none() {
                first = Some(utc_ms);
            }
            last = Some(utc_ms);
        }
    }

    first.map(|start| (start, last.unwrap_or(start)))
}

/// Returns the time in the name of a log file, or None.
///
/// The names look like `session_<YYYY-MM-DD_HH-MM-SS>_<pid>.log` or
/// `build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log`, in local time. The result is UTC,
/// in milliseconds.
pub fn parse_timestamp_from_filename(filename: &str) -> Option<i64> {
    let parts: Vec<&str> = filename.split('_').collect();
    if parts.len() < 4 {
        return None;
    }

    // Reconstruct timestamp string: "YYYY-MM-DD HH:MM:SS"
    let date_part = parts[1];
    let time_part = parts[2].replace('-', ":");
    let timestamp_str = format!("{} {}", date_part, time_part);

    // No time zone in the name, so it is local time.
    let naive = chrono::NaiveDateTime::parse_from_str(&timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&Utc).timestamp_millis())
}

/// Returns the first and the last moment of a chunk, as UTC milliseconds.
///
/// The best source that is there wins. For a runtime log these are the times in
/// the text, then the one in the file name, then the change time of the file.
/// For a build log it is the time in the header instead of those in the text.
pub fn resolve_log_chunk_times(
    subtype: &str, // "runtime" | "build"
    chunk_text: &str,
    rel_path_filename: &str, // file name only, not full path
    file_mtime_ms: i64,
    build_header_ts_opt: Option<i64>,
) -> (i64, i64) {
    match subtype {
        "runtime" => {
            // Priority 1: parse first+last per-line timestamps from chunk text (LOCAL -> UTC)
            if let Some((start, end)) = parse_timestamps_from_content(chunk_text) {
                return (start, end);
            }
            // Priority 2: parse timestamp from filename (LOCAL -> UTC)
            if let Some(ts) = parse_timestamp_from_filename(rel_path_filename) {
                return (ts, ts);
            }
            // Priority 3: file mtime (UTC ms)
            (file_mtime_ms, file_mtime_ms)
        }
        "build" => {
            // Priority 1: header timestamp (explicit UTC)
            if let Some(ts) = build_header_ts_opt {
                return (ts, ts);
            }
            // Priority 2: filename timestamp (LOCAL -> UTC)
            if let Some(ts) = parse_timestamp_from_filename(rel_path_filename) {
                return (ts, ts);
            }
            // Priority 3: file mtime (UTC ms)
            (file_mtime_ms, file_mtime_ms)
        }
        _ => (file_mtime_ms, file_mtime_ms),
    }
}

// ============================================================================
// Internal Helpers: Build Logs
// ============================================================================

/// Returns the lines of every error block in a build log, as (first, first
/// line after it).
///
/// A block begins at a line with "error:" or "error[e" (in any case, so that
/// the compiler's error[E0425] fits). It goes on to the next empty line and a
/// few lines beyond, which often hold the hint.
fn find_error_block_line_ranges(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Find next error line
        if lines[i].to_lowercase().contains("error:") || lines[i].to_lowercase().contains("error[e")
        {
            let start = i;
            let mut end = i;

            // Find blank line (or EOF)
            while end < lines.len() && !lines[end].trim().is_empty() {
                end += 1;
            }

            // Include up to 5 trailing lines after blank line
            let context_end = (end + 1 + ERROR_CONTEXT_LINES).min(lines.len());

            blocks.push((start, context_end));
            i = context_end;
        } else {
            i += 1;
        }
    }

    blocks
}

// ============================================================================
// Public API: Build Logs
// ============================================================================

/// Cuts a build log into its error blocks, or into blocks of 200 lines if it
/// has no errors.
///
/// `content_bytes` must be valid UTF-8, or this panics. A build log has only
/// one time, so every chunk gets `header_timestamp`.
pub fn chunk_build_log(content_bytes: &[u8], header_timestamp: i64) -> Vec<LogChunk> {
    // Step 1: Note where each line begins, for the byte offsets below
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // UTF-8 was checked by the caller
    let content_str =
        std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // A block that is too big is cut at its end. It is not dropped and not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) =
                line_range_to_byte_range(start, end, &line_offsets, content_bytes.len());

            // Extract text from byte range (preserves exact bytes)
            // Lines begin and end between characters, so the slice is valid too
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // Too big: keep what fits into MAX_CHUNK_BYTES
            if chunk_text.len() <= MAX_CHUNK_BYTES && (end - start) <= MAX_CHUNK_LINES {
                // Within caps - use as-is
                chunks.push(LogChunk {
                    text: chunk_text,
                    time_start: header_timestamp,
                    time_end: header_timestamp,
                    byte_start,
                    byte_end,
                });
            } else {
                // Oversize - truncate deterministically (prefer byte cap, newline-safe)
                let (truncated_text, truncated_byte_end) =
                    truncate_chunk_deterministically(chunk_bytes, byte_start, MAX_CHUNK_BYTES);

                chunks.push(LogChunk {
                    text: truncated_text,
                    time_start: header_timestamp,
                    time_end: header_timestamp,
                    byte_start,
                    byte_end: truncated_byte_end,
                });
            }
        }

        return chunks;
    }

    // Fallback: Fixed-block chunking (200 lines)
    chunk_by_fixed_blocks_with_offsets(
        &lines,
        &line_offsets,
        content_bytes,
        FIXED_BLOCK_LINES,
        header_timestamp,
    )
}

// ============================================================================
// Internal Helpers: Blocks and Runtime Logs
// ============================================================================

/// Cuts a log into blocks of `block_lines` lines. The last one may be shorter.
///
/// `lines` and `line_offsets` belong to `content_bytes`. Every chunk gets the
/// same time, `timestamp_ms`.
fn chunk_by_fixed_blocks_with_offsets(
    lines: &[&str],
    line_offsets: &[usize],
    content_bytes: &[u8],
    block_lines: usize,
    timestamp_ms: i64,
) -> Vec<LogChunk> {
    let mut chunks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let start = i;
        let end = (i + block_lines).min(lines.len());

        let (byte_start, byte_end) =
            line_range_to_byte_range(start, end, line_offsets, content_bytes.len());

        let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
        let chunk_text = std::str::from_utf8(chunk_bytes)
            .expect("UTF-8 validated at pipeline level")
            .to_string();

        chunks.push(LogChunk {
            text: chunk_text,
            time_start: timestamp_ms,
            time_end: timestamp_ms,
            byte_start,
            byte_end,
        });

        i = end;
    }

    chunks
}

/// Returns the time in the first brackets of a line, like
/// "[2026-01-06 14:30:45][ERROR] message", as UTC milliseconds. None when they
/// hold no time.
fn parse_runtime_timestamp(line: &str) -> Option<i64> {
    // Parse [YYYY-MM-DD HH:MM:SS] format
    // Example: [2026-01-06 14:30:45][ERROR] message
    let start = line.find('[')?;
    // The first closing bracket after it: "a] b [c" has one before it.
    let (timestamp_str, _) = line[start + 1..].split_once(']')?;

    // Local time, as in `parse_last_timestamp`.
    let naive = chrono::NaiveDateTime::parse_from_str(timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&Utc).timestamp_millis())
}

/// Returns the lines of every error block in a runtime log, as (first, first
/// line after it).
///
/// A block begins at a line with [ERROR] or [PANIC]. The lines after it belong
/// to it as long as they are neither empty nor a new entry of the log, so a
/// backtrace stays with its error.
fn find_runtime_error_block_line_ranges(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Find next [ERROR] or [PANIC] line (LOCKED: these trigger error blocks)
        if lines[i].contains("[ERROR]") || lines[i].contains("[PANIC]") {
            let start = i;
            let mut end = i + 1;

            // A new entry begins with "[" and has one of the four levels below.
            // Everything else is a continuation, like a line of a backtrace.
            while end < lines.len() && !lines[end].trim().is_empty() {
                if lines[end].trim_start().starts_with('[')
                    && lines[end].contains(']')
                    && (lines[end].contains("[DEBUG]")
                        || lines[end].contains("[INFO]")
                        || lines[end].contains("[ERROR]")
                        || lines[end].contains("[PANIC]"))
                {
                    // Next timestamped line found - stop here (do not include this line)
                    break;
                }
                // Continuation line (non-timestamped: stack trace, panic info, backtrace, etc.)
                // Include this line in the error block
                end += 1;
            }

            blocks.push((start, end));
            i = end;
        } else {
            i += 1;
        }
    }

    blocks
}

// ============================================================================
// Public API: Runtime Logs
// ============================================================================

/// Cuts a runtime log into its error blocks, or into pieces of up to 30 seconds
/// if it has no errors.
///
/// `content_bytes` must be valid UTF-8, or this panics.
pub fn chunk_runtime_log(content_bytes: &[u8]) -> Vec<LogChunk> {
    // Step 1: Note where each line begins, for the byte offsets below
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // UTF-8 was checked by the caller
    let content_str =
        std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_runtime_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // A block that is too big is cut at its end. It is not dropped and not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) =
                line_range_to_byte_range(start, end, &line_offsets, content_bytes.len());

            // Extract text from byte range (preserves exact bytes)
            // Lines begin and end between characters, so the slice is valid too
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // The block has its own times. A backtrace has none, so the end is then the
            // same as the beginning. 0 stands for "no time"; `resolve_log_chunk_times`
            // looks for a better one later.
            let time_start = parse_runtime_timestamp(lines[start]).unwrap_or(0);
            let time_end =
                parse_runtime_timestamp(lines[end.saturating_sub(1)]).unwrap_or(time_start);

            // Too big: keep what fits into MAX_CHUNK_BYTES
            if chunk_text.len() <= MAX_CHUNK_BYTES && (end - start) <= MAX_CHUNK_LINES {
                // Within caps - use as-is
                chunks.push(LogChunk {
                    text: chunk_text,
                    time_start,
                    time_end,
                    byte_start,
                    byte_end,
                });
            } else {
                // Oversize - truncate deterministically (prefer byte cap, newline-safe)
                let (truncated_text, truncated_byte_end) =
                    truncate_chunk_deterministically(chunk_bytes, byte_start, MAX_CHUNK_BYTES);

                // The end was cut off, so its time does not count any more. The last
                // time in what is left is taken, or else the first.
                let truncated_time_end =
                    parse_last_timestamp(&truncated_text).unwrap_or(time_start);

                chunks.push(LogChunk {
                    text: truncated_text,
                    time_start,
                    time_end: truncated_time_end,
                    byte_start,
                    byte_end: truncated_byte_end,
                });
            }
        }

        return chunks;
    }

    // Fallback: Time windows only (30s)
    chunk_by_time_windows_with_offsets(&lines, &line_offsets, content_bytes, TIME_WINDOW_SECS)
}

// ============================================================================
// Internal Helpers: Time Windows
// ============================================================================

/// Cuts a runtime log into pieces of up to `window_secs` seconds.
///
/// A line without a time belongs to the one before it. If the log does not
/// begin with a time, it is cut into blocks of 200 lines instead.
fn chunk_by_time_windows_with_offsets(
    lines: &[&str],
    line_offsets: &[usize],
    content_bytes: &[u8],
    window_secs: u64,
) -> Vec<LogChunk> {
    let mut chunks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let window_start = i;
        let window_start_time = parse_runtime_timestamp(lines[i]);

        if let Some(start_ts) = window_start_time {
            // The window ends at the first line that is later than this
            let window_end_ts = start_ts + (window_secs * 1000) as i64;
            let mut window_end = i + 1;

            // Find last line within time window
            while window_end < lines.len() {
                if let Some(line_ts) = parse_runtime_timestamp(lines[window_end]) {
                    if line_ts > window_end_ts {
                        break;
                    }
                }
                window_end += 1;
            }

            let (byte_start, byte_end) = line_range_to_byte_range(
                window_start,
                window_end,
                line_offsets,
                content_bytes.len(),
            );

            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            let time_end =
                parse_runtime_timestamp(lines[window_end.saturating_sub(1)]).unwrap_or(start_ts);

            chunks.push(LogChunk {
                text: chunk_text,
                time_start: start_ts,
                time_end,
                byte_start,
                byte_end,
            });

            i = window_end;
        } else {
            // Only the first line can get here: every later window begins at a line
            // that has a time.
            return chunk_by_fixed_blocks_with_offsets(
                lines,
                line_offsets,
                content_bytes,
                FIXED_BLOCK_LINES,
                0,
            );
        }
    }

    chunks
}

// END OF FILE
