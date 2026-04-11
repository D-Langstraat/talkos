// ============================================================================
// File: talkos-core/src/core/semantic_search/history_discovery.rs
// Module: History Discovery
// ----------------------------------------------------------------------------
// PURPOSE (ST-0803)
// --------
// Discovers the single history file (.talkos/history/shell.jsonl) from
// the repo root.
//
// Features:
//   - Single-file discovery (not directory scan)
//   - Repo-root-relative path resolution
// ============================================================================

use crate::core::fs::repo_root::repo_root;
use std::path::PathBuf;

/// Canonical repo-relative path to history file
const HISTORY_PATH_REL: &str = ".talkos/history/shell.jsonl";

/// Returns the absolute path to the history file.
///
/// Path is always derived from repo_root() (never CWD-based).
pub fn history_path_abs() -> PathBuf {
    repo_root().join(HISTORY_PATH_REL)
}

/// Returns the canonical repo-relative path to the history file.
///
/// Returns HISTORY_PATH_REL exactly.
pub fn history_path_rel() -> &'static str {
    HISTORY_PATH_REL
}

/// Checks if the history file exists and is a regular file.
///
/// Returns true only if file exists and is a regular file.
pub fn history_exists() -> bool {
    let path = history_path_abs();
    path.exists() && path.is_file()
}
