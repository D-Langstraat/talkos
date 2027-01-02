// ============================================================================
// File: talkos-core/src/core/capture/runtime_log.rs
// Module: Runtime Log Capture
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Writes what happens in one run of TalkOS to
// `<data>/logs/runtime/session_*.log`.
//
// Features:
//   - One file for each start, named after the time and the process
//   - Keeps file handle open for entire session
//   - Emits structured events (shell_start, input_received, route_decision, etc.)
//   - Best-effort error handling: a log that fails never stops TalkOS
//
// The file is on the list in core/stores.rs, so the user can see it and have it
// cleared like everything else that is kept.
// ============================================================================

use super::{create_session_log_path, ensure_capture_dirs};
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::sync::{Arc, Mutex};

/// Runtime log capture for session events. A clone writes to the same file.
#[derive(Clone)]
pub struct RuntimeLogCapture {
    file: Arc<Mutex<BufWriter<std::fs::File>>>,
}

impl RuntimeLogCapture {
    /// Create new runtime log capture and initialize session file.
    ///
    /// Creates session log file and emits `shell_start` event.
    /// Best-effort: if initialization fails, returns None (caller should continue).
    pub fn new() -> Option<Self> {
        // Ensure directories exist
        if let Err(e) = ensure_capture_dirs() {
            eprintln!("[WARN] capture_failed kind=\"runtime\" err=\"{}\"", e);
            return None;
        }

        let log_path = create_session_log_path();

        // Open file for writing (create if doesn't exist, append if exists)
        let file = match OpenOptions::new().create(true).append(true).open(&log_path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!(
                    "[WARN] capture_failed kind=\"runtime\" err=\"Failed to open session log: {}\"",
                    e
                );
                return None;
            }
        };

        let writer = BufWriter::new(file);
        let capture = RuntimeLogCapture {
            file: Arc::new(Mutex::new(writer)),
        };

        // Emit shell_start event
        capture.log_event("INFO", "shell_start");

        Some(capture)
    }

    /// Log a generic event with level and message.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][LEVEL]  message`
    /// Uses LOCAL time for timestamp. `level` is a word like "INFO" or "WARN".
    pub fn log_event(&self, level: &str, message: &str) {
        let now = chrono::Local::now();
        let timestamp = now.format("%Y-%m-%d %H:%M:%S").to_string();
        let line = format!("[{}][{}]  {}\n", timestamp, level, message);

        if let Ok(mut file) = self.file.lock() {
            if let Err(e) = file.write_all(line.as_bytes()) {
                eprintln!(
                    "[WARN] capture_failed kind=\"runtime\" err=\"Failed to write log: {}\"",
                    e
                );
            } else if let Err(e) = file.flush() {
                eprintln!(
                    "[WARN] capture_failed kind=\"runtime\" err=\"Failed to flush log: {}\"",
                    e
                );
            }
        }
    }

    /// Log input received event.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][INFO]  input_received cmd="<command>"`
    ///
    /// Quotes in the command get a backslash before them.
    pub fn log_input_received(&self, cmd: &str) {
        // Escape quotes in command
        let escaped_cmd = cmd.replace('"', "\\\"");
        self.log_event("INFO", &format!("input_received cmd=\"{}\"", escaped_cmd));
    }

    /// Log route decision event.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][INFO]  route_decision type="<type>"`
    ///
    /// `decision_type` is the name of the way that was chosen.
    pub fn log_route_decision(&self, decision_type: &str) {
        self.log_event(
            "INFO",
            &format!("route_decision type=\"{}\"", decision_type),
        );
    }

    /// Log skill start event.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][INFO]  skill_start id="<skill_id>"`
    ///
    /// `skill_id` is the name of the skill that starts.
    pub fn log_skill_start(&self, skill_id: &str) {
        self.log_event("INFO", &format!("skill_start id=\"{}\"", skill_id));
    }

    /// Log skill end event.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][INFO]  skill_end id="<skill_id>" status="<ok|err>"`
    ///
    /// `status` is "ok" or "err".
    pub fn log_skill_end(&self, skill_id: &str, status: &str) {
        self.log_event(
            "INFO",
            &format!("skill_end id=\"{}\" status=\"{}\"", skill_id, status),
        );
    }

    /// Log capture failure event.
    ///
    /// Format: `[YYYY-MM-DD HH:MM:SS][WARN]  capture_failed kind="<kind>" err="<error>"`
    ///
    /// `kind` is what could not be written, `error` the reason.
    pub fn log_capture_failed(&self, kind: &str, error: &str) {
        // Escape quotes in error message
        let escaped_err = error.replace('"', "\\\"");
        self.log_event(
            "WARN",
            &format!("capture_failed kind=\"{}\" err=\"{}\"", kind, escaped_err),
        );
    }
}

// END OF FILE
