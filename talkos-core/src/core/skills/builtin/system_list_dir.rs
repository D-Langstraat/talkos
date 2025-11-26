// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_list_dir.rs
// Module: Builtin Skill - system.list_dir
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lists files and directories inside a given path, returning detailed metadata.
//
// Features:
//   • file + directory entries
//   • absolute paths
//   • file size (for files only)
//   • modified timestamp (RFC 3339)
//   • optional recursion via args["recursive"] = true
//
// Inputs:
//   • args["path"]   : explicit path
//   • args["raw"]    : fallback (from /skill interface)
//   • args["recursive"] : boolean (default false)
//
// Example calls:
//   /skill system.list_dir C:/Users
//   /skill system.list_dir {"path": ".", "recursive": true}
// ============================================================================

use std::fs;
use std::path::{Path, PathBuf};
use serde_json::{json, Value};
use chrono::{DateTime, Local};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ----------------------------------------------------------------------------
// Helper: fetch metadata for a single entry
// ----------------------------------------------------------------------------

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

    // Defaults
    let mut kind = "unknown";
    let mut size: u64 = 0;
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

// ----------------------------------------------------------------------------
// Recursive directory walk
// ----------------------------------------------------------------------------

fn walk_recursive(root: &Path, out: &mut Vec<Value>) {
    if !root.exists() {
        return;
    }

    let read = fs::read_dir(root);
    if read.is_err() {
        return;
    }

    for entry in read.unwrap() {
        if let Ok(entry) = entry {
            let path = entry.path();
            out.push(entry_metadata(&path));

            if path.is_dir() {
                walk_recursive(&path, out);
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Skill Implementation
// ----------------------------------------------------------------------------

pub struct ListDirSkill;

impl SkillBackend for ListDirSkill {
    fn id(&self) -> &'static str {
        "system.list_dir"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // -------------------------------------------------------------
        // Extract path (args["path"] or args["raw"])
        // -------------------------------------------------------------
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

        // -------------------------------------------------------------
        // Recursive flag
        // -------------------------------------------------------------
        let recursive = args
            .get("recursive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let mut entries: Vec<Value> = Vec::new();

        // -------------------------------------------------------------
        // Directory walk: recursive or flat
        // -------------------------------------------------------------
        if recursive {
            walk_recursive(root, &mut entries);
        } else {
            let read = fs::read_dir(root);
            if let Err(err) = read {
                return SkillResult::error(format!("Failed to read directory: {}", err));
            }

            for entry_res in read.unwrap() {
                if let Ok(entry) = entry_res {
                    let path = entry.path();
                    entries.push(entry_metadata(&path));
                }
            }
        }

        // -------------------------------------------------------------
        // Sort results alphabetically by name
        // -------------------------------------------------------------
        entries.sort_by(|a, b| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .cmp(b["name"].as_str().unwrap_or(""))
        });

        // -------------------------------------------------------------
        // Return final structured response
        // -------------------------------------------------------------
        SkillResult::ok(
            format!(
                "Directory listing for {}{}",
                path_str,
                if recursive { " (recursive)" } else { "" }
            ),
            json!({
                "path": path_str,
                "recursive": recursive,
                "entries": entries
            }),
        )
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
