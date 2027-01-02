// ============================================================================
// File: talkos-core/src/core/semantic_search/history_discovery.rs
// Module: History Discovery
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows where the one file with the command history is, and whether it is
// there (ST-0803). core/capture writes the file, history_indexer.rs reads it.
//
//   - It is always this one file. No folder is searched.
//   - It has two names. The real path lies in the data folder of TalkOS. The
//     short one (.talkos/history/shell.jsonl) is only a label for the index:
//     it goes into the chunk ids and is shown with a result.
// ============================================================================

use crate::core::stores;
use std::path::PathBuf;

/// The name of the history file in the index. It is not where the file lies.
const HISTORY_PATH_REL: &str = ".talkos/history/shell.jsonl";

/// Returns the absolute path to the history file.
///
/// It lives with the rest of the user's data, wherever TalkOS was started.
pub fn history_path_abs() -> PathBuf {
    stores::at("history").join("shell.jsonl")
}

/// Returns the name under which the history file stands in the index. It is
/// the same on every computer, so the chunk ids do not depend on the folder.
pub fn history_path_rel() -> &'static str {
    HISTORY_PATH_REL
}

/// Returns true if the history file exists and is a regular file.
pub fn history_exists() -> bool {
    let path = history_path_abs();
    path.exists() && path.is_file()
}

// END OF FILE
