// ============================================================================
// File: talkos-core/src/core/capture/history.rs
// Module: History Capture
// ----------------------------------------------------------------------------
// PURPOSE (ST-0801.5)
// --------
// Captures shell command history to `.talkos/history/shell.jsonl`
//
// Features:
//   - Append-only JSONL format (one JSON object per line)
//   - Best-effort error handling
//   - UTC milliseconds timestamps
// ============================================================================

use super::{ensure_capture_dirs, get_history_path};
use serde_json::json;
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// History capture for shell commands
#[derive(Clone)]
pub struct HistoryCapture {
    file: Arc<Mutex<BufWriter<std::fs::File>>>,
}

impl HistoryCapture {
    /// Create new history capture and initialize history file.
    ///
    /// Opens or creates `.talkos/history/shell.jsonl`.
    /// Best-effort: if initialization fails, returns None (caller should continue).
    pub fn new() -> Option<Self> {
        // Ensure directories exist
        if let Err(e) = ensure_capture_dirs() {
            eprintln!("[WARN] capture_failed kind=\"history\" err=\"{}\"", e);
            return None;
        }

        let history_path = get_history_path();

        // Open file for appending (create if doesn't exist)
        let file = match OpenOptions::new()
            .create(true)
            .append(true)
            .open(&history_path)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!("[WARN] capture_failed kind=\"history\" err=\"Failed to open history file: {}\"", e);
                return None;
            }
        };

        let writer = BufWriter::new(file);
        Some(HistoryCapture {
            file: Arc::new(Mutex::new(writer)),
        })
    }

    /// Append a command to history.
    ///
    /// Writes one JSON object per line:
    /// `{"timestamp_utc_ms": <i64>, "command": "<string>"}`
    ///
    /// Best-effort: catches errors and emits warnings, never panics.
    pub fn append_command(&self, timestamp_utc_ms: i64, command: &str) {
        let record = json!({
            "timestamp_utc_ms": timestamp_utc_ms,
            "command": command
        });

        let line = format!("{}\n", record.to_string());

        if let Ok(mut file) = self.file.lock() {
            if let Err(e) = file.write_all(line.as_bytes()) {
                eprintln!(
                    "[WARN] capture_failed kind=\"history\" err=\"Failed to write history: {}\"",
                    e
                );
            } else if let Err(e) = file.flush() {
                eprintln!(
                    "[WARN] capture_failed kind=\"history\" err=\"Failed to flush history: {}\"",
                    e
                );
            }
        }
    }
}
