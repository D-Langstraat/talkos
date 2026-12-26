// ============================================================================
// File: talkos-core/src/core/semantic_search/log_discovery.rs
// Module: Log Discovery
// ----------------------------------------------------------------------------
// PURPOSE (ST-0802)
// --------
// Discovers log files from .talkos/logs/runtime/ and .talkos/logs/build/
// with deterministic ordering and per-subtype scan limits.
//
// Features:
//   - Per-subtype scan limits (100 files, 100 MB each)
//   - Deterministic ordering (mtime DESC, path ASC)
//   - Age and size filtering
//   - UTF-8 validation (handled at ingestion level)
// ============================================================================

use crate::core::stores;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Configuration for log discovery
pub struct LogDiscoveryConfig {
    pub max_files_per_source: usize,     // Default: 100 (per subtype)
    pub max_total_bytes_per_source: u64, // Default: 100 MB (per subtype)
    pub max_age_days: u32,               // Default: 30
    pub max_file_size_bytes: u64,        // Default: 10 MB
}

impl Default for LogDiscoveryConfig {
    fn default() -> Self {
        Self {
            max_files_per_source: 100,
            max_total_bytes_per_source: 100 * 1024 * 1024, // 100 MB
            max_age_days: 30,
            max_file_size_bytes: 10 * 1024 * 1024, // 10 MB
        }
    }
}

/// Discovered log file metadata
pub struct DiscoveredLog {
    pub abs_path: PathBuf, // Absolute path for reading
    pub rel_path: String,  // Repo-relative (".talkos/<path>"), forward slashes
    pub subtype: String,   // "runtime" or "build"
    pub mtime_ms: i64,
    pub size_bytes: u64,
}

/// Discover all log files from runtime and build directories.
///
/// Returns discovered logs sorted by mtime DESC, path ASC (deterministic).
/// Each subtype (runtime/build) gets its own scan budget (100 files, 100 MB).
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

/// Discover log files for a specific subtype (runtime or build).
///
/// Applies per-subtype scan limits and deterministic ordering.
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

        // Compute repo-relative path (LOCKED: skip deterministically if outside repo)
        let rel_path: String = match path.strip_prefix(&state_root) {
            Ok(rel) => format!(".talkos/{}", rel.to_string_lossy().replace('\\', "/")),
            Err(_) => {
                // Skip files outside repo root (increment counter deterministically)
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
