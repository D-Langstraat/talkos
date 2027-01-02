// ============================================================================
// File: talkos-core/src/core/capture/build_log.rs
// Module: Build Log Capture
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Writes the output of a build or tool to `<data>/logs/build/build_*.log`.
//
// Features:
//   - Canonical 4-line header format
//   - Each piece of output is written to the file at once
//   - Best-effort error handling
//
// Status: nothing in TalkOS starts such a capture at the moment. The search
// already reads the files in that folder, see core/semantic_search.
// ============================================================================

use super::{create_build_log_path, ensure_capture_dirs};
use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::sync::Mutex;

/// Build log capture for tool process output.
///
/// The file is behind a Mutex, so the output and the errors of a program can be
/// written from two threads.
pub struct BuildLogCapture {
    file: Mutex<BufWriter<std::fs::File>>,
}

impl BuildLogCapture {
    /// Create new build log capture and write header.
    ///
    /// Creates build log file and writes canonical 4-line header:
    /// ```text
    /// Build started: [YYYY-MM-DD HH:MM:SS] UTC
    /// Command: {full_command_line}
    /// Working directory: {cwd}
    ///
    /// ```
    ///
    /// Best-effort: if initialization fails, returns None (caller should continue).
    ///
    /// `command` and `cwd` are only written into the header. Nothing is run
    /// here.
    pub fn new(command: &str, cwd: &str) -> Option<Self> {
        // Ensure directories exist
        if let Err(e) = ensure_capture_dirs() {
            eprintln!("[WARN] capture_failed kind=\"build\" err=\"{}\"", e);
            return None;
        }

        let log_path = create_build_log_path();

        // Open file for writing (create if doesn't exist, truncate if exists)
        let file = match OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&log_path)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!(
                    "[WARN] capture_failed kind=\"build\" err=\"Failed to open build log: {}\"",
                    e
                );
                return None;
            }
        };

        let mut writer = BufWriter::new(file);

        // Write canonical header (4 lines: 3 header + 1 blank)
        let now_utc = chrono::Utc::now();
        let timestamp = now_utc.format("%Y-%m-%d %H:%M:%S").to_string();

        let header = format!(
            "Build started: [{}] UTC\nCommand: {}\nWorking directory: {}\n\n",
            timestamp, command, cwd
        );

        if let Err(e) = writer.write_all(header.as_bytes()) {
            eprintln!(
                "[WARN] capture_failed kind=\"build\" err=\"Failed to write header: {}\"",
                e
            );
            return None;
        }

        if let Err(e) = writer.flush() {
            eprintln!(
                "[WARN] capture_failed kind=\"build\" err=\"Failed to flush header: {}\"",
                e
            );
            return None;
        }

        Some(BuildLogCapture {
            file: Mutex::new(writer),
        })
    }

    /// Append a line of tool output to the build log.
    ///
    /// Best-effort: catches errors and emits warnings, never panics.
    ///
    /// `line` is written as it is, so the line break has to be in it already.
    pub fn tee_output(&self, line: &str) {
        if let Ok(mut file) = self.file.lock() {
            if let Err(e) = file.write_all(line.as_bytes()) {
                eprintln!(
                    "[WARN] capture_failed kind=\"build\" err=\"Failed to write output: {}\"",
                    e
                );
            } else if let Err(e) = file.flush() {
                eprintln!(
                    "[WARN] capture_failed kind=\"build\" err=\"Failed to flush output: {}\"",
                    e
                );
            }
        }
    }
}

// END OF FILE
