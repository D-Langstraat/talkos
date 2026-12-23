// ============================================================================
// File: talkos-core/src/core/skills/builtin/system_list_dir.rs
// Module: Built-in Skill - system.list_dir (v3.1)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Enumerates files and directories at a given filesystem path.
//
// Features:
//   * file + directory entries
//   * canonical absolute paths
//   * size for files
//   * RFC 3339 modified timestamps
//   * optional recursion (args["recursive"] = true)
//   * protection against symlink loops
//
// Supported args:
//   * args["path"]       : explicit path string
//   * args["raw"]        : alternate input path
//   * args["recursive"]  : boolean (default false)
// ============================================================================

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use chrono::{DateTime, Local};
use serde_json::{json, Value};

use crate::core::skills::skill::{SkillBackend, SkillResult};

// ============================================================================
// Helper: metadata for a single filesystem entry
// ============================================================================
// Note: Scaffolded for future detailed file metadata feature, not currently used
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

// ============================================================================
// Recursive directory walk (loop-safe)
// ----------------------------------------------------------------------------
// Uses visited set of canonical paths to avoid infinite loops caused by
// symlinks or unusual directory structures.
// ============================================================================
// Note: Scaffolded for future recursive listing feature, not currently used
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

    for entry_res in read {
        if let Ok(entry) = entry_res {
            let path = entry.path();
            out.push(entry_metadata(&path));

            if path.is_dir() {
                walk_recursive(&path, out, visited);
            }
        }
    }
}

// ============================================================================
// Skill Implementation
// ============================================================================

pub struct ListDirSkill;

impl SkillBackend for ListDirSkill {
    fn id(&self) -> &'static str {
        "list_dir"
    }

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

            for entry_res in read {
                if let Ok(entry) = entry_res {
                    entries.push(entry_metadata(&entry.path()));
                }
            }
        }

        // Order alphabetically by name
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

// ============================================================================
// END OF FILE
// ============================================================================
