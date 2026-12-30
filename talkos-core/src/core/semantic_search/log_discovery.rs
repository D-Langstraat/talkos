// ============================================================================
// File: talkos-core/src/core/semantic_search/log_discovery.rs
// Module: Log Discovery
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds the log files that are worth indexing, in the folders logs/runtime and
// logs/build of the TalkOS data folder (ST-0802). The search service reads and
// chunks what is returned here.
//
//   - Limits: each folder has its own, so many build logs never push out the
//     runtime logs. See `LogDiscoveryConfig`.
//   - Order: newest first, and by path when the times are equal. The limits
//     then leave out the oldest files, and every run gives the same list.
//   - Only names and sizes are looked at. Whether a file is valid text is
//     checked later, when it is read.
// ============================================================================

use crate::core::stores;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Limits for the search for logs. "Per subtype" means that the runtime logs
/// and the build logs are counted apart.
pub struct LogDiscoveryConfig {
    pub max_files_per_source: usize,     // Default: 100 (per subtype)
    pub max_total_bytes_per_source: u64, // Default: 100 MB (per subtype)
    pub max_age_days: u32,               // Default: 30
    pub max_file_size_bytes: u64,        // Default: 10 MB
}

impl Default for LogDiscoveryConfig {
    /// Returns the usual limits.
    fn default() -> Self {
        Self {
            max_files_per_source: 100,
            max_total_bytes_per_source: 100 * 1024 * 1024, // 100 MB
            max_age_days: 30,
            max_file_size_bytes: 10 * 1024 * 1024, // 10 MB
        }
    }
}

/// One log file that was found: where it is, its name in the index, which kind
/// it is, when it was changed and how big it is.
pub struct DiscoveredLog {
    pub abs_path: PathBuf, // Absolute path for reading
    pub rel_path: String,  // Repo-relative (".talkos/<path>"), forward slashes
    pub subtype: String,   // "runtime" or "build"
    pub mtime_ms: i64,
    pub size_bytes: u64,
}

/// Returns the runtime logs and then the build logs that are worth indexing.
///
/// Within each kind the newest comes first. A folder that does not exist is
/// skipped; one that can not be read gives an error.
pub fn discover_logs(config: &LogDiscoveryConfig) -> io::Result<Vec<DiscoveredLog>> {
    let mut discovered = Vec::new();

    // Discover runtime logs (separate budget)
    let runtime_root = stores::at("logs").join("runtime");
    if runtime_root.exists() {
        discovered.extend(discover_subtype(&runtime_root, "runtime", config)?);
    }

    // Discover build logs (separate budget)
    let build_root = stores::at("logs").join("build");
    if build_root.exists() {
        discovered.extend(discover_subtype(&build_root, "build", config)?);
    }

    Ok(discovered)
}

/// Finds the logs in one folder, newest first, within the limits of `config`.
///
/// `subtype` ("runtime" or "build") is only noted with each file. Folders
/// inside `root` are not searched.
fn discover_subtype(
    root: &Path,
    subtype: &str,
    config: &LogDiscoveryConfig,
) -> io::Result<Vec<DiscoveredLog>> {
    let mut candidates = Vec::new();
    // Paths are shown relative to the folder that holds the logs.
    let logs = stores::at("logs");
    let state_root = logs.parent().unwrap_or(&logs).to_path_buf();

    // Shallow scan (one level, non-recursive)
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path(); // absolute

        // Skip directories
        if path.is_dir() {
            continue;
        }

        // Accept if:
        // - Extension is log or txt, OR
        // - Filename matches rotation pattern *.log.<digits>, OR
        // - No extension
        let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let ext_ok = path
            .extension()
            .map(|e| e == "log" || e == "txt")
            .unwrap_or(false);
        let rotation_ok = file_name
            .rsplit_once('.')
            .and_then(|(base, suf)| suf.parse::<u64>().ok().map(|_| base))
            .map(|base| base.ends_with(".log"))
            .unwrap_or(false);
        let no_ext = path.extension().is_none();
        if !(ext_ok || rotation_ok || no_ext) {
            continue;
        }

        // Get metadata
        let metadata = fs::metadata(&path)?;
        let size = metadata.len();
        let mtime = metadata
            .modified()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .duration_since(UNIX_EPOCH)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .as_millis() as i64;

        candidates.push((path, mtime, size));
    }

    // Sort by mtime DESC, then path ASC (deterministic ordering)
    candidates.sort_by(|a, b| {
        b.1.cmp(&a.1) // mtime DESC
            .then_with(|| a.0.cmp(&b.0)) // path ASC
    });

    // Apply per-subtype scan limits
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as i64;
    let max_age_ms = (config.max_age_days as i64) * 24 * 60 * 60 * 1000;

    let mut discovered = Vec::new();
    let mut total_bytes = 0u64;

    for (path, mtime, size) in candidates {
        // Skip files older than max_age_days
        if now_ms.saturating_sub(mtime) > max_age_ms {
            continue;
        }

        // Skip files larger than max_file_size_bytes
        if size > config.max_file_size_bytes {
            continue;
        }

        // Check per-subtype limits
        if discovered.len() >= config.max_files_per_source {
            break;
        }
        if total_bytes + size > config.max_total_bytes_per_source {
            break;
        }

        // The name in the index begins with ".talkos/" wherever the data folder is.
        // A file outside of that folder has no such name and is skipped.
        let rel_path: String = match path.strip_prefix(&state_root) {
            Ok(rel) => format!(".talkos/{}", rel.to_string_lossy().replace('\\', "/")),
            Err(_) => {
                continue;
            }
        };

        discovered.push(DiscoveredLog {
            abs_path: path,
            rel_path,
            subtype: subtype.to_string(),
            mtime_ms: mtime,
            size_bytes: size,
        });

        total_bytes += size;
    }

    Ok(discovered)
}

// END OF FILE
