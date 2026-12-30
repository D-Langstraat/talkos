// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_list_dir.rs
// Module: Built-in Skill: List Directory
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lists the files and folders in a folder, with their full path, their size and
// the time they were last changed.
//
// Arguments:
//   - "path", or else "raw": the folder. It is needed.
//   - "recursive": true lists everything below it too. Usually false.
//
// Limits: the size is only given for files. A folder that can not be read is
// skipped in a recursive listing.
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use chrono::{DateTime, Local};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

// ============================================================================
// Internal Helpers
// ============================================================================
/// Returns what is known about one file or folder, as JSON. If it can not be
/// looked at, it still gets an entry, with "unknown" for the kind and the time.
#[allow(dead_code)]
fn entry_metadata(path: &Path) -> Value {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let abs_path = match path.canonicalize() {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => path.to_string_lossy().to_string(),
    };

    let metadata = fs::metadata(path);

    let mut kind = "unknown";
    let mut size = 0_u64;
    let mut modified = "unknown".to_string();

    if let Ok(md) = metadata {
        if md.is_dir() {
            kind = "directory";
        } else if md.is_file() {
            kind = "file";
            size = md.len();
        }

        if let Ok(ts) = md.modified() {
            let dt: DateTime<Local> = ts.into();
            modified = dt.to_rfc3339();
        }
    }

    json!({
        "name": name,
        "kind": kind,
        "absolute_path": abs_path,
        "size_bytes": size,
        "modified": modified
    })
}

/// Adds everything below `root` to `out`.
///
/// `visited` holds the real path of each folder that was read. A link can lead
/// back to a folder above it, and without this list the walk would never end.
#[allow(dead_code)]
fn walk_recursive(root: &Path, out: &mut Vec<Value>, visited: &mut HashSet<String>) {
    let canonical = match root.canonicalize() {
        Ok(p) => p,
        Err(_) => return,
    };

    let canon_str = canonical.to_string_lossy().to_string();

    // Skip already-visited nodes (symlink loop protection)
    if visited.contains(&canon_str) {
        return;
    }
    visited.insert(canon_str);

    let read = match fs::read_dir(&canonical) {
        Ok(r) => r,
        Err(_) => return,
    };

    for entry in read.flatten() {
        let path = entry.path();
        out.push(entry_metadata(&path));

        if path.is_dir() {
            walk_recursive(&path, out, visited);
        }
    }
}

// ============================================================================
// Public API
// ============================================================================

/// The skill that lists a folder. It holds no data.
pub struct ListDirSkill;

impl SkillBackend for ListDirSkill {
    /// Returns the fixed name of this skill.
    fn id(&self) -> &'static str {
        "list_dir"
    }

    /// Returns the entries of the folder, sorted by name. A missing or unknown
    /// path gives an error, and so does a folder that can not be read, unless
    /// the listing is recursive.
    fn execute(&self, args: Value) -> SkillResult {
        // Extract path string
        let path_str = args
            .get("path")
            .and_then(|v| v.as_str())
            .or_else(|| args.get("raw").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim()
            .to_string();

        if path_str.is_empty() {
            return SkillResult::error("Missing required argument: path");
        }

        let root = Path::new(&path_str);

        if !root.exists() {
            return SkillResult::error(format!("Path does not exist: {}", path_str));
        }

        // Recursive mode
        let recursive = args
            .get("recursive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // Collect entries
        let mut entries: Vec<Value> = Vec::new();

        if recursive {
            let mut visited: HashSet<String> = HashSet::new();
            walk_recursive(root, &mut entries, &mut visited);
        } else {
            let read = match fs::read_dir(root) {
                Ok(r) => r,
                Err(err) => {
                    return SkillResult::error(format!("Failed to read directory: {}", err));
                }
            };

            for entry in read.flatten() {
                entries.push(entry_metadata(&entry.path()));
            }
        }

        // Sorted, because the disk gives them in no useful order
        entries.sort_by(|a, b| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .cmp(b["name"].as_str().unwrap_or(""))
        });

        let data = json!({
            "path": path_str,
            "recursive": recursive,
            "entries": entries
        });

        SkillResult::ok(
            if recursive {
                "Directory listing (recursive)."
            } else {
                "Directory listing."
            },
            data,
        )
    }
}

// END OF FILE
