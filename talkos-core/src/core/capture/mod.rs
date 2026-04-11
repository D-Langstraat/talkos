// ============================================================================
// File: talkos-core/src/core/capture/mod.rs
// Module: Capture Infrastructure
// ----------------------------------------------------------------------------
// PURPOSE (ST-0801.5)
// --------
// Provides infrastructure for capturing runtime logs, build logs, and shell
// history to disk under `.talkos/` directories.
//
// Features:
//   - Runtime session log capture
//   - Shell history JSONL capture
//   - Build log capture (conditional)
//   - Best-effort error handling (never crashes)
// ============================================================================

pub mod runtime_log;
pub mod history;
pub mod build_log;

use std::fs;
use std::path::PathBuf;
use crate::core::fs::repo_root::repo_root;

/// Ensure all capture directories exist.
///
/// Creates:
/// - `.talkos/logs/runtime/`
/// - `.talkos/logs/build/`
/// - `.talkos/history/`
///
/// Returns error if directory creation fails, but callers should handle
/// gracefully (best-effort rule).
pub fn ensure_capture_dirs() -> Result<(), String> {
    let root = repo_root();

    let runtime_dir = root.join(".talkos").join("logs").join("runtime");
    let build_dir = root.join(".talkos").join("logs").join("build");
    let history_dir = root.join(".talkos").join("history");

    fs::create_dir_all(&runtime_dir)
        .map_err(|e| format!("Failed to create runtime log dir: {}", e))?;

    fs::create_dir_all(&build_dir)
        .map_err(|e| format!("Failed to create build log dir: {}", e))?;

    fs::create_dir_all(&history_dir)
        .map_err(|e| format!("Failed to create history dir: {}", e))?;

    Ok(())
}

/// Generate session log file path with pattern: `session_<YYYY-MM-DD_HH-MM-SS>_<pid>.log`
///
/// Uses LOCAL time for filename timestamp (no timezone marker).
pub fn create_session_log_path() -> PathBuf {
    let root = repo_root();
    let runtime_dir = root.join(".talkos").join("logs").join("runtime");

    // Get LOCAL time (not UTC)
    let now = chrono::Local::now();
    let timestamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let pid = std::process::id();

    let filename = format!("session_{}_{}.log", timestamp, pid);
    runtime_dir.join(filename)
}

/// Generate build log file path with pattern: `build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log`
///
/// Uses LOCAL time for filename timestamp (no timezone marker).
pub fn create_build_log_path() -> PathBuf {
    let root = repo_root();
    let build_dir = root.join(".talkos").join("logs").join("build");

    // Get LOCAL time (not UTC)
    let now = chrono::Local::now();
    let timestamp = now.format("%Y-%m-%d_%H-%M-%S").to_string();
    let pid = std::process::id();

    let filename = format!("build_{}_{}.log", timestamp, pid);
    build_dir.join(filename)
}

/// Get history file path: `.talkos/history/shell.jsonl`
pub fn get_history_path() -> PathBuf {
    let root = repo_root();
    root.join(".talkos").join("history").join("shell.jsonl")
}
