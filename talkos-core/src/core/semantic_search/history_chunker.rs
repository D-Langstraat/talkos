// ============================================================================
// File: talkos-core/src/core/semantic_search/history_chunker.rs
// Module: History Chunker
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns the file with the command history into chunks for the search index:
// one line of JSON becomes one chunk (ST-0803).
//
// history_ingestion.rs reads the file, this module cuts it up, and
// history_indexer.rs saves the result.
//
//   - Text of a chunk: always the same three lines, with the time, the command
//     and the first part of its output.
//   - Long output is cut, but never in the middle of a character.
//   - Every chunk knows its exact place in the file, in bytes. Its id is made
//     from that place.
//   - A line that can not be read is skipped and counted. It never stops the
//     rest.
// ============================================================================

use serde::{Deserialize, Serialize};

// Two kilobytes of output are enough to recognize a command by.
const OUTPUT_SNIPPET_MAX_BYTES: usize = 2048;
const NORMALIZED_FIELD_NEWLINE_REPLACEMENT: &str = "\\n"; // Literal two ASCII chars

// ============================================================================
// Data Structures
// ============================================================================

/// One line of the history file, as the JSON says it. The output may be
/// missing.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryEvent {
    timestamp_utc_ms: i64,
    command: String,
    #[serde(default)]
    output_snippet: Option<String>,
}

/// One chunk, before it has an id: its place in the file (`byte_end` is the
/// first byte after it), the time of the command, and the text to index.
#[derive(Debug, Clone)]
pub struct HistoryChunkCandidate {
    pub byte_start: u64,
    pub byte_end: u64,
    pub timestamp_utc_ms: i64,
    pub normalized_text: String,
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the beginning of `s`, at most `max_bytes` long.
///
/// A character can take up to four bytes. If the limit falls inside one, the
/// text ends before it, because Rust panics on a slice that splits a
/// character.
fn truncate_utf8_safe(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Returns the command on one line.
///
/// Every line break (\r\n, \n or \r) becomes the two characters \ and n, so
/// that the chunk keeps its three lines.
fn normalize_command(command: &str) -> String {
    command
        .replace("\r\n", NORMALIZED_FIELD_NEWLINE_REPLACEMENT)
        .replace(['\n', '\r'], NORMALIZED_FIELD_NEWLINE_REPLACEMENT)
}

/// Returns the beginning of the output on one line.
///
/// It is cut to OUTPUT_SNIPPET_MAX_BYTES first, and the line breaks are
/// replaced after that. The result can be a little longer than the limit,
/// and that is intended.
fn normalize_output_snippet(output_snippet: &str) -> String {
    // Step 1: Truncate to max bytes (UTF-8 safe)
    let truncated = truncate_utf8_safe(output_snippet, OUTPUT_SNIPPET_MAX_BYTES);

    // Step 2: Replace newlines with literal \\n
    truncated
        .replace("\r\n", NORMALIZED_FIELD_NEWLINE_REPLACEMENT)
        .replace(['\n', '\r'], NORMALIZED_FIELD_NEWLINE_REPLACEMENT)
}

/// Build normalized chunk text (3 lines exactly).
///
/// Format:
/// ts_utc_ms=<timestamp>
/// cmd=<sanitized_command>
/// out=<sanitized_output_or_empty>
///
/// The normalized chunk text does not end with a trailing newline.
/// If output_snippet is absent: out= is an empty string (still include the line).
fn build_normalized_text(
    timestamp_utc_ms: i64,
    command: &str,
    output_snippet: Option<&str>,
) -> String {
    let cmd_normalized = normalize_command(command);
    let out_normalized = output_snippet
        .map(normalize_output_snippet)
        .unwrap_or_default();

    format!(
        "ts_utc_ms={}\ncmd={}\nout={}",
        timestamp_utc_ms, cmd_normalized, out_normalized
    )
}

// ============================================================================
// Public API
// ============================================================================

/// Cuts the contents of the history file into chunks, one for each line.
///
/// These lines are left out:
/// - empty lines
/// - lines that are not UTF-8 or not JSON
/// - lines without a time or a command, or with one of the wrong type
/// - lines whose command is only spaces
///
/// All but the empty ones are counted, and the counts go to stderr. A chunk
/// covers its whole line, with the line break if there is one.
pub fn chunk_history_jsonl(buffer: &[u8]) -> Vec<HistoryChunkCandidate> {
    let mut candidates = Vec::new();
    let mut skipped_invalid_utf8 = 0u64;
    let mut skipped_invalid_json = 0u64;
    let mut skipped_missing_fields = 0u64;
    let mut skipped_empty_command = 0u64;

    let mut cursor = 0usize;

    // The lines are found by their bytes and not with `lines()`, because that
    // needs valid UTF-8 for the whole file and does not tell the byte offsets.
    while cursor < buffer.len() {
        // Find next newline (or EOF)
        let line_end = match buffer[cursor..].iter().position(|&b| b == b'\n') {
            Some(pos) => cursor + pos + 1, // Include the newline
            None => buffer.len(),          // Last line (no trailing newline)
        };

        let line_bytes = &buffer[cursor..line_end];

        // Skip empty/whitespace-only lines
        if line_bytes
            .iter()
            .all(|&b| b == b'\n' || b == b'\r' || b.is_ascii_whitespace())
        {
            cursor = line_end;
            continue;
        }

        // Attempt UTF-8 decode
        let line_str = match std::str::from_utf8(line_bytes) {
            Ok(s) => s.trim_end(), // Remove trailing newline for JSON parsing
            Err(_) => {
                skipped_invalid_utf8 += 1;
                cursor = line_end;
                continue;
            }
        };

        // Attempt JSON parse (first as Value to check for missing fields)
        let json_value: serde_json::Value = match serde_json::from_str(line_str) {
            Ok(v) => v,
            Err(_) => {
                skipped_invalid_json += 1;
                cursor = line_end;
                continue;
            }
        };

        // Check for required fields (missing or wrong type)
        let has_timestamp = json_value
            .get("timestamp_utc_ms")
            .and_then(|v| v.as_i64())
            .is_some();
        let has_command = json_value.get("command").and_then(|v| v.as_str()).is_some();

        if !has_timestamp || !has_command {
            skipped_missing_fields += 1;
            cursor = line_end;
            continue;
        }

        // Now deserialize into HistoryEvent (fields are present and correct type)
        let event: HistoryEvent = match serde_json::from_value(json_value) {
            Ok(e) => e,
            Err(_) => {
                // Should not happen since we checked fields, but handle gracefully
                skipped_invalid_json += 1;
                cursor = line_end;
                continue;
            }
        };

        // Validate command is not empty/whitespace-only
        if event.command.trim().is_empty() {
            skipped_empty_command += 1;
            cursor = line_end;
            continue;
        }

        // Build normalized text
        let normalized_text = build_normalized_text(
            event.timestamp_utc_ms,
            &event.command,
            event.output_snippet.as_deref(),
        );

        // Record exact byte offsets (byte_start inclusive, byte_end exclusive)
        let byte_start = cursor as u64;
        let byte_end = line_end as u64;

        candidates.push(HistoryChunkCandidate {
            byte_start,
            byte_end,
            timestamp_utc_ms: event.timestamp_utc_ms,
            normalized_text,
        });

        cursor = line_end;
    }

    // Emit debug logs (aggregated per file to avoid spam)
    if skipped_invalid_utf8 > 0 {
        eprintln!(
            "[DEBUG] Skipped {} invalid UTF-8 lines in history",
            skipped_invalid_utf8
        );
    }
    if skipped_invalid_json > 0 {
        eprintln!(
            "[DEBUG] Skipped {} invalid JSON lines in history",
            skipped_invalid_json
        );
    }
    if skipped_missing_fields > 0 {
        eprintln!(
            "[DEBUG] Skipped {} lines with missing fields in history",
            skipped_missing_fields
        );
    }
    if skipped_empty_command > 0 {
        eprintln!(
            "[DEBUG] Skipped {} empty command lines in history",
            skipped_empty_command
        );
    }

    candidates
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A text is cut at the limit, left alone when it is short, and never cut
    /// inside a character.
    #[test]
    fn test_truncate_utf8_safe() {
        // Test normal truncation
        let s = "hello world";
        assert_eq!(truncate_utf8_safe(s, 5), "hello");

        // Test no truncation needed
        assert_eq!(truncate_utf8_safe(s, 20), s);

        // Test UTF-8 boundary (multi-byte char)
        let s_multi = "hello 世界";
        let truncated = truncate_utf8_safe(s_multi, 10);
        assert!(truncated.len() <= 10);
        assert!(truncated.is_char_boundary(truncated.len()));
    }

    /// Each kind of line break in a command becomes the same two characters.
    #[test]
    fn test_normalize_command() {
        assert_eq!(normalize_command("echo hello"), "echo hello");
        assert_eq!(normalize_command("echo\nhello"), "echo\\nhello");
        assert_eq!(normalize_command("echo\r\nhello"), "echo\\nhello");
        assert_eq!(normalize_command("echo\rhello"), "echo\\nhello");
    }

    /// Line breaks in the output are replaced, and a long output is cut.
    #[test]
    fn test_normalize_output_snippet() {
        assert_eq!(normalize_output_snippet("output"), "output");
        assert_eq!(normalize_output_snippet("output\nline2"), "output\\nline2");

        // Test truncation
        let long = "x".repeat(3000);
        let truncated = normalize_output_snippet(&long);
        assert!(truncated.len() <= OUTPUT_SNIPPET_MAX_BYTES + 100); // Allow some overhead from escaping
    }

    /// The text has exactly three lines, also when there is no output.
    #[test]
    fn test_build_normalized_text() {
        let text = build_normalized_text(1234567890, "cargo build", Some("Compiling..."));
        assert!(text.contains("ts_utc_ms=1234567890"));
        assert!(text.contains("cmd=cargo build"));
        assert!(text.contains("out=Compiling..."));
        assert_eq!(text.matches('\n').count(), 2); // Exactly 2 newlines (3 lines total)

        // Test without output_snippet
        let text_no_out = build_normalized_text(1234567890, "cargo build", None);
        assert!(text_no_out.contains("out="));
        assert!(text_no_out.ends_with("out=")); // Empty out= at end
    }

    /// Two good lines give two chunks with their times and texts.
    #[test]
    fn test_chunk_history_jsonl_valid() {
        let jsonl = r#"{"timestamp_utc_ms":1234567890,"command":"cargo build","output_snippet":"Compiling..."}
{"timestamp_utc_ms":1234567891,"command":"cargo test"}
"#;
        let buffer = jsonl.as_bytes();
        let chunks = chunk_history_jsonl(buffer);

        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].timestamp_utc_ms, 1234567890);
        assert_eq!(chunks[0].byte_start, 0);
        assert!(chunks[0].byte_end > chunks[0].byte_start);
        assert!(chunks[0].normalized_text.contains("cargo build"));

        assert_eq!(chunks[1].timestamp_utc_ms, 1234567891);
    }

    /// A line that is not JSON is skipped, and the ones around it stay.
    #[test]
    fn test_chunk_history_jsonl_skips_invalid() {
        // Invalid UTF-8 (not testable in Rust string literals, but would skip)
        // Invalid JSON
        let jsonl = r#"{"timestamp_utc_ms":1234567890,"command":"cargo build"}
invalid json
{"timestamp_utc_ms":1234567892,"command":"cargo test"}
"#;
        let buffer = jsonl.as_bytes();
        let chunks = chunk_history_jsonl(buffer);

        // Should skip invalid JSON line, keep valid ones
        assert_eq!(chunks.len(), 2);
    }

    /// A line whose command is only spaces is skipped.
    #[test]
    fn test_chunk_history_jsonl_skips_empty_command() {
        let jsonl = r#"{"timestamp_utc_ms":1234567890,"command":"cargo build"}
{"timestamp_utc_ms":1234567891,"command":"   "}
{"timestamp_utc_ms":1234567892,"command":"cargo test"}
"#;
        let buffer = jsonl.as_bytes();
        let chunks = chunk_history_jsonl(buffer);

        // Should skip empty command line
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].timestamp_utc_ms, 1234567890);
        assert_eq!(chunks[1].timestamp_utc_ms, 1234567892);
    }

    /// Bytes that are not UTF-8 cost only their own line.
    #[test]
    fn test_chunk_history_jsonl_skips_invalid_utf8_per_line() {
        // Create buffer with invalid UTF-8 bytes followed by valid JSONL
        let mut buffer = Vec::new();
        // Invalid UTF-8 sequence (0xFF 0xFE is not valid UTF-8)
        buffer.extend_from_slice(&[0xFF, 0xFE, b'\n']);
        // Valid JSONL line
        buffer.extend_from_slice(
            r#"{"timestamp_utc_ms":1234567890,"command":"cargo build"}
"#
            .as_bytes(),
        );

        let chunks = chunk_history_jsonl(&buffer);

        // Should skip invalid UTF-8 line, keep valid line
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].timestamp_utc_ms, 1234567890);
        assert!(chunks[0].normalized_text.contains("cargo build"));
    }

    /// A line is skipped when the time or the command is missing or has the
    /// wrong type.
    #[test]
    fn test_chunk_history_jsonl_skips_missing_fields() {
        // Missing command field
        let jsonl1 = r#"{"timestamp_utc_ms":1234567890}
{"timestamp_utc_ms":1234567891,"command":"cargo build"}
"#;
        let buffer1 = jsonl1.as_bytes();
        let chunks1 = chunk_history_jsonl(buffer1);
        assert_eq!(chunks1.len(), 1);
        assert_eq!(chunks1[0].timestamp_utc_ms, 1234567891);

        // Missing timestamp field
        let jsonl2 = r#"{"command":"cargo build"}
{"timestamp_utc_ms":1234567891,"command":"cargo test"}
"#;
        let buffer2 = jsonl2.as_bytes();
        let chunks2 = chunk_history_jsonl(buffer2);
        assert_eq!(chunks2.len(), 1);
        assert_eq!(chunks2[0].timestamp_utc_ms, 1234567891);

        // Wrong type for timestamp (string instead of integer)
        let jsonl3 = r#"{"timestamp_utc_ms":"1234567890","command":"cargo build"}
{"timestamp_utc_ms":1234567891,"command":"cargo test"}
"#;
        let buffer3 = jsonl3.as_bytes();
        let chunks3 = chunk_history_jsonl(buffer3);
        assert_eq!(chunks3.len(), 1);
        assert_eq!(chunks3[0].timestamp_utc_ms, 1234567891);

        // Wrong type for command (integer instead of string)
        let jsonl4 = r#"{"timestamp_utc_ms":1234567890,"command":12345}
{"timestamp_utc_ms":1234567891,"command":"cargo test"}
"#;
        let buffer4 = jsonl4.as_bytes();
        let chunks4 = chunk_history_jsonl(buffer4);
        assert_eq!(chunks4.len(), 1);
        assert_eq!(chunks4[0].timestamp_utc_ms, 1234567891);
    }

    /// The chunks lie one right after the other and cover the whole file.
    #[test]
    fn test_chunk_history_jsonl_byte_offsets() {
        let jsonl = r#"{"timestamp_utc_ms":1234567890,"command":"cmd1"}
{"timestamp_utc_ms":1234567891,"command":"cmd2"}
"#;
        let buffer = jsonl.as_bytes();
        let chunks = chunk_history_jsonl(buffer);

        assert_eq!(chunks.len(), 2);
        // First chunk should start at 0
        assert_eq!(chunks[0].byte_start, 0);
        // Second chunk should start where first ends
        assert_eq!(chunks[1].byte_start, chunks[0].byte_end);
        // Last chunk should end at buffer length
        assert_eq!(chunks[1].byte_end, buffer.len() as u64);
    }
}

// END OF FILE
