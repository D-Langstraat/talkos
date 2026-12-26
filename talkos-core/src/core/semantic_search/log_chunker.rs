// ============================================================================
// File: talkos-core/src/core/semantic_search/log_chunker.rs
// Module: Log Chunker
// ----------------------------------------------------------------------------
// PURPOSE (ST-0802)
// --------
// Chunks log files into self-contained troubleshooting blocks using
// error-block boundaries with deterministic fallback.
//
// Features:
//   - Build logs: error-block chunking with fixed-block fallback
//   - Runtime logs: error-block chunking with time-window fallback
//   - Byte offset calculation from line offset table
//   - Deterministic truncation of oversize error blocks (never drop)
// ============================================================================

use chrono::{Local, TimeZone, Utc};

const MAX_CHUNK_BYTES: usize = 10_000; // 10 KB
const MAX_CHUNK_LINES: usize = 500;
const ERROR_CONTEXT_LINES: usize = 5; // Trailing lines after blank line
const FIXED_BLOCK_LINES: usize = 200;
const TIME_WINDOW_SECS: u64 = 30;

/// Internal representation of a log chunk during chunking
#[derive(Debug, Clone)]
pub struct LogChunk {
    pub text: String,
    pub time_start: i64, // UTC epoch ms
    pub time_end: i64,   // UTC epoch ms
    pub byte_start: u64,
    pub byte_end: u64,
}

/// Build line start offset table from byte buffer.
///
/// Returns: Vec where index = line number, value = byte offset of line start.
pub fn build_line_offset_table(content: &[u8]) -> Vec<usize> {
    let mut offsets = vec![0]; // Line 0 starts at byte 0

    for (i, &byte) in content.iter().enumerate() {
        if byte == b'\n' {
            offsets.push(i + 1); // Next line starts after newline
        }
    }

    offsets
}

/// Convert line range to byte range using offset table.
///
/// Returns: (byte_start, byte_end) where byte_end is exclusive.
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

/// Truncate chunk deterministically to fit within byte cap (newline-safe, UTF-8 safe).
///
/// Returns: (truncated_text, truncated_byte_end)
/// LOCKED: Always truncate at last complete line before byte cap.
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
    // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8 (boundary-checked above)
    let truncated_text = std::str::from_utf8(truncated_bytes)
        .expect("UTF-8 validated at pipeline level")
        .to_string();
    let truncated_byte_end = byte_start + safe_truncate as u64;

    (truncated_text, truncated_byte_end)
}

/// Parse build header timestamp from content.
///
/// Tolerant scan: inspect the first N lines (e.g., 20) and find a line that starts with
/// "Build started:" (key-prefix scan; order does not matter).
/// Parse "Build started: [YYYY-MM-DD HH:MM:SS] UTC" → timestamp_utc_ms if possible.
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

/// Parse last timestamp in text (runtime format, LOCAL time).
/// Returns UTC epoch ms if found, else None.
pub fn parse_last_timestamp(text: &str) -> Option<i64> {
    for line in text.lines().rev() {
        if let Some(ts_str) = line.strip_prefix('[').and_then(|s| s.split(']').next()) {
            // LOCKED: Interpret as LOCAL time (no timezone marker), then convert to UTC epoch ms.
            // If ambiguous (DST), choose earliest valid instant deterministically.
            let naive = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S").ok()?;
            let local_dt = Local.from_local_datetime(&naive).earliest()?;
            return Some(local_dt.with_timezone(&Utc).timestamp_millis());
        }
    }
    None
}

/// Parse first and last timestamps from runtime log chunk text.
/// Returns (time_start, time_end) in UTC epoch ms.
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

/// Parse timestamp from filename (LOCAL time).
/// Pattern: session_<YYYY-MM-DD_HH-MM-SS>_<pid>.log or build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log
pub fn parse_timestamp_from_filename(filename: &str) -> Option<i64> {
    let parts: Vec<&str> = filename.split('_').collect();
    if parts.len() < 4 {
        return None;
    }

    // Reconstruct timestamp string: "YYYY-MM-DD HH:MM:SS"
    let date_part = parts[1];
    let time_part = parts[2].replace('-', ":");
    let timestamp_str = format!("{} {}", date_part, time_part);

    // LOCKED: Filename timestamps are LOCAL time (no timezone marker), then convert to UTC epoch ms.
    let naive = chrono::NaiveDateTime::parse_from_str(&timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&Utc).timestamp_millis())
}

/// Resolve log chunk event time with locked priority.
/// Returns (time_start_utc_ms, time_end_utc_ms), both non-NULL.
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

/// Find error block line ranges in build log.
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

/// Chunk build log into error blocks with deterministic fallback.
pub fn chunk_build_log(content_bytes: &[u8], header_timestamp: i64) -> Vec<LogChunk> {
    // Step 1: Build line offset table (LOCKED - must be first)
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // LOCKED: UTF-8 is validated at pipeline level, safe to unwrap here
    let content_str =
        std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // LOCKED: Never drop oversize error blocks - truncate deterministically (byte cap, newline-safe). Do not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) =
                line_range_to_byte_range(start, end, &line_offsets, content_bytes.len());

            // Extract text from byte range (preserves exact bytes)
            // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // LOCKED: Truncate if oversize, never drop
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

/// Chunk by fixed blocks with byte offsets.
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

/// Parse runtime timestamp from a line.
fn parse_runtime_timestamp(line: &str) -> Option<i64> {
    // Parse [YYYY-MM-DD HH:MM:SS] format
    // Example: [2026-01-06 14:30:45][ERROR] message
    let start = line.find('[')?;
    let end = line.find(']')?;
    let timestamp_str = &line[start + 1..end];

    // LOCKED: Interpret as LOCAL time (no timezone marker), then convert to UTC epoch ms.
    // If ambiguous (DST), choose earliest valid instant deterministically.
    let naive = chrono::NaiveDateTime::parse_from_str(timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&Utc).timestamp_millis())
}

/// Find runtime error block line ranges.
///
/// LOCKED: Runtime error block definition includes continuation lines.
/// Start at [ERROR]/[PANIC], include ALL subsequent non-timestamped lines until
/// next timestamped line, blank line, next error marker, or EOF.
fn find_runtime_error_block_line_ranges(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Find next [ERROR] or [PANIC] line (LOCKED: these trigger error blocks)
        if lines[i].contains("[ERROR]") || lines[i].contains("[PANIC]") {
            let start = i;
            let mut end = i + 1;

            // LOCKED RULE: Runtime error block definition
            // Include ALL subsequent continuation lines (non-timestamped stack traces, backtraces, etc.)
            // Stop when encountering:
            //    - Next timestamped line of ANY level ([DEBUG], [INFO], [ERROR], [PANIC])
            //    - Blank line
            //    - End of file
            while end < lines.len() && !lines[end].trim().is_empty() {
                // Check if this line is timestamped (starts with [YYYY-MM-DD and contains level marker)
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

/// Chunk runtime log into error blocks with time-window fallback.
pub fn chunk_runtime_log(content_bytes: &[u8]) -> Vec<LogChunk> {
    // Step 1: Build line offset table (LOCKED - must be first)
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // LOCKED: UTF-8 is validated at pipeline level, safe to unwrap here
    let content_str =
        std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_runtime_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // LOCKED: Never drop oversize error blocks - truncate deterministically (byte cap, newline-safe). Do not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) =
                line_range_to_byte_range(start, end, &line_offsets, content_bytes.len());

            // Extract text from byte range (preserves exact bytes)
            // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // Parse timestamps from first and last line
            let time_start = parse_runtime_timestamp(lines[start]).unwrap_or(0);
            let time_end =
                parse_runtime_timestamp(lines[end.saturating_sub(1)]).unwrap_or(time_start);

            // LOCKED: Truncate if oversize, never drop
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

                // LOCKED: After truncation, recompute time_end from the truncated text
                // Use last timestamp present in truncated_text; if none, fall back to time_start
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

/// Chunk by time windows with byte offsets.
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
            // Find end of window (30s later or next timestamped line)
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
            // No timestamp - fallback to fixed blocks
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
