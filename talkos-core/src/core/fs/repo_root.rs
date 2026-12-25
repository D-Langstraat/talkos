// ============================================================================
// File: talkos-core/src/core/fs/repo_root.rs
// Module: Repository Root Path Resolution
// ----------------------------------------------------------------------------
// PURPOSE v2
// --------
// Provides centralized repository root discovery and safe path resolution
// for search actions (show/open/explain) regardless of current working directory.
//
// Features:
//   - Three-tier precedence: env var (validated) → walk-up discovery → fallback
//   - Safe path joining with security checks (reject absolute paths, .. segments)
//   - Process-wide caching using Mutex
//   - Test isolation via reset function
// ============================================================================

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

// ============================================================================
// Static Cache
// ============================================================================

// Use Mutex<Option<PathBuf>> instead of OnceLock to allow safe reset in tests
static REPO_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Reset the repository root cache (test-only helper).
///
/// This allows tests to clean up env vars and reset the cache between tests
/// to prevent cross-test pollution.
#[cfg(test)]
pub fn reset_repo_root_cache() {
    let mut cache = REPO_ROOT.lock().unwrap();
    *cache = None;
}

// ============================================================================
// Repository Root Discovery
// ============================================================================

/// Walk upward from a starting path to find repository root.
///
/// Looks for:
///   - `.git/` directory (preferred), OR
///   - Any `Cargo.toml` file (fallback if no .git found)
///
/// Strategy: Walk to filesystem root looking for .git first. If no .git found,
/// use the first Cargo.toml encountered. This handles workspace repos correctly
/// (e.g., talkos-core/Cargo.toml exists but .git is at talkos/).
///
/// Returns the matched ancestor, or `start` if no match found.
///
/// # Safety
/// Handles Cargo.toml read failures gracefully (continues walk-up, doesn't fail).
fn find_repo_root(start: &Path) -> PathBuf {
    let mut current = start;
    let mut fallback_cargo_toml: Option<PathBuf> = None;

    loop {
        // Check for .git directory (always wins)
        if current.join(".git").is_dir() {
            return current.to_path_buf();
        }

        // Remember first Cargo.toml as fallback
        if fallback_cargo_toml.is_none() && current.join("Cargo.toml").is_file() {
            fallback_cargo_toml = Some(current.to_path_buf());
        }

        // Move to parent, or return fallback/start if at root
        match current.parent() {
            Some(parent) => current = parent,
            None => return fallback_cargo_toml.unwrap_or_else(|| start.to_path_buf()),
        }
    }
}

/// Get the repository root path with three-tier precedence.
///
/// 1. **Environment variable**: Check `TALKOS_REPO_ROOT`
///    - If set and points to valid directory: use it (cache and return)
///    - If invalid: log warning once, fall through to step 2 (do NOT cache)
///
/// 2. **Walk-up discovery**: Call `find_repo_root()` starting from `current_dir()`
///    - Looks for `.git/` or `Cargo.toml` walking upward
///    - Cache result and return
///
/// 3. **Fallback**: If walk-up fails, fall back to `current_dir()`
///    - Never panics, always returns a valid path
///
/// # Caching
/// Result is cached process-wide using `Mutex`. Subsequent calls return
/// the same cached value without re-walking or re-checking env vars.
///
/// # Example
/// ```text
/// let root = repo_root();
/// // Returns: /home/user/dev/talkos
/// ```
pub fn repo_root() -> PathBuf {
    // Check if already cached
    {
        let cache = REPO_ROOT.lock().unwrap();
        if let Some(ref cached) = *cache {
            return cached.clone();
        }
    }

    // Compute repo root
    let root = {
        // Tier 1: Check environment variable
        if let Ok(env_path) = std::env::var("TALKOS_REPO_ROOT") {
            if !env_path.is_empty() {
                let path = PathBuf::from(env_path);
                // Validate directory exists
                if std::fs::metadata(&path).is_ok() && path.is_dir() {
                    path
                } else {
                    eprintln!(
                        "Warning: TALKOS_REPO_ROOT={:?} is not a valid directory, using walk-up",
                        path
                    );
                    // Tier 2: Walk-up discovery
                    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                    find_repo_root(&start)
                }
            } else {
                // Tier 2: Walk-up discovery
                let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                find_repo_root(&start)
            }
        } else {
            // Tier 2: Walk-up discovery
            let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            find_repo_root(&start)
        }
    };

    // Cache and return
    let mut cache = REPO_ROOT.lock().unwrap();
    *cache = Some(root.clone());
    root
}

// ============================================================================
// Safe Path Resolution
// ============================================================================

/// Error type for repository path resolution failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoPathError {
    /// Path must be relative (absolute paths are rejected).
    AbsolutePath,
    /// Path contains parent directory (..) traversal.
    ParentTraversal,
    /// Workspace name contains invalid characters (path separators or ..).
    InvalidWorkspace,
}

impl std::fmt::Display for RepoPathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RepoPathError::AbsolutePath => write!(f, "Path must be relative"),
            RepoPathError::ParentTraversal => {
                write!(f, "Path contains parent directory (..) traversal")
            }
            RepoPathError::InvalidWorkspace => {
                write!(f, "Workspace name contains invalid characters")
            }
        }
    }
}

impl std::error::Error for RepoPathError {}

/// Resolves a SearchResult path (workspace + rel_path) to an absolute PathBuf.
///
/// # Safety
/// - Rejects absolute paths in `rel_path`
/// - Rejects `..` segments in `rel_path` or `workspace`
/// - Rejects path separators in `workspace`
///
/// # Assumptions
/// This function assumes `rel_path` is repo-relative (for Code/Docs sources).
/// Future sources (Logs/History in M5) may provide absolute or synthetic paths;
/// callers should catch `RepoPathError::AbsolutePath` and handle separately.
///
/// # Double-prefix handling
/// If `rel_path` starts with `{workspace}/`, the workspace prefix is stripped
/// to avoid double-prepending. This is best-effort; it's not a required contract.
///
/// # Example
/// ```text
/// let path = resolve_repo_path(Some("talkos-core"), "src/lib.rs")?;
/// // Returns: /home/user/dev/talkos/talkos-core/src/lib.rs
/// ```
pub fn resolve_repo_path(
    workspace: Option<&str>,
    rel_path: &str,
) -> Result<PathBuf, RepoPathError> {
    // 1. Validate rel_path is not absolute
    if Path::new(rel_path).is_absolute() {
        return Err(RepoPathError::AbsolutePath);
    }

    // 2. Validate rel_path contains no .. segments
    for component in Path::new(rel_path).components() {
        if component == Component::ParentDir {
            return Err(RepoPathError::ParentTraversal);
        }
    }

    // Logs and history belong to the user, not to the repository.
    if let Some(rest) = rel_path.strip_prefix(".talkos/") {
        return crate::core::stores::inside(rest).ok_or(RepoPathError::ParentTraversal);
    }

    // 3. Validate workspace (if provided)
    if let Some(ws) = workspace {
        if ws.contains('/') || ws.contains('\\') || ws.contains("..") {
            return Err(RepoPathError::InvalidWorkspace);
        }
    }

    // 4. Handle double-workspace-prefix (best-effort)
    let rel_path = if let Some(ws) = workspace {
        let prefix = format!("{}/", ws);
        if rel_path.starts_with(&prefix) {
            rel_path.strip_prefix(&prefix).unwrap()
        } else {
            rel_path
        }
    } else {
        rel_path
    };

    // 5. Join paths
    let mut result = repo_root();
    if let Some(ws) = workspace {
        result.push(ws);
    }
    result.push(rel_path);

    Ok(result)
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::sync::{Mutex, MutexGuard};

    /// The place is one for the whole program, so these take turns.
    fn alone() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn test_env_override() {
        let _alone = alone();
        reset_repo_root_cache();

        // Create temp directory
        let temp_dir = tempfile::tempdir().unwrap();
        let temp_path = temp_dir.path().to_path_buf();

        // Set env var
        env::set_var("TALKOS_REPO_ROOT", temp_path.to_str().unwrap());

        // Test repo_root() returns env var value
        let root = repo_root();
        assert_eq!(root, temp_path);

        // Cleanup
        env::remove_var("TALKOS_REPO_ROOT");
        reset_repo_root_cache();
    }

    #[test]
    fn test_env_override_invalid() {
        let _alone = alone();
        reset_repo_root_cache();

        // Set invalid env var
        env::set_var("TALKOS_REPO_ROOT", "/nonexistent");

        // Test repo_root() falls back to walk-up (should find actual repo root)
        let root = repo_root();
        // Should not be /nonexistent, should be actual repo root
        assert_ne!(root, PathBuf::from("/nonexistent"));
        assert!(root.exists());

        // Cleanup
        env::remove_var("TALKOS_REPO_ROOT");
        reset_repo_root_cache();
    }

    #[test]
    fn test_find_git() {
        let _alone = alone();
        reset_repo_root_cache();

        // Create temp directory structure
        let temp_dir = tempfile::tempdir().unwrap();
        let repo_root = temp_dir.path();
        let nested_dir = repo_root.join("a").join("b").join("c");

        // Create .git directory at repo root
        fs::create_dir_all(repo_root.join(".git")).unwrap();
        fs::create_dir_all(&nested_dir).unwrap();

        // Test find_repo_root from nested directory
        let found = find_repo_root(&nested_dir);
        assert_eq!(found, repo_root);

        reset_repo_root_cache();
    }

    #[test]
    fn test_find_cargo_toml() {
        let _alone = alone();
        reset_repo_root_cache();

        // Create temp directory structure
        let temp_dir = tempfile::tempdir().unwrap();
        let repo_root = temp_dir.path();
        let nested_dir = repo_root.join("a").join("b").join("c");

        // Create Cargo.toml at repo root
        fs::write(repo_root.join("Cargo.toml"), "[package]").unwrap();
        fs::create_dir_all(&nested_dir).unwrap();

        // Test find_repo_root from nested directory
        let found = find_repo_root(&nested_dir);
        assert_eq!(found, repo_root);

        reset_repo_root_cache();
    }

    #[test]
    fn test_fallback_to_start() {
        let _alone = alone();
        reset_repo_root_cache();

        // Create temp directory with NO .git or Cargo.toml
        let temp_dir = tempfile::tempdir().unwrap();
        let temp_path = temp_dir.path();

        // Test find_repo_root returns start path when no markers found
        let found = find_repo_root(temp_path);
        assert_eq!(found, temp_path);

        reset_repo_root_cache();
    }

    #[test]
    fn test_reject_absolute() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "/etc/passwd");
        assert_eq!(result, Err(RepoPathError::AbsolutePath));

        reset_repo_root_cache();
    }

    #[test]
    fn test_reject_parent_dir() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "../evil");
        assert_eq!(result, Err(RepoPathError::ParentTraversal));

        reset_repo_root_cache();
    }

    #[test]
    fn test_reject_parent_middle() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "a/../b");
        assert_eq!(result, Err(RepoPathError::ParentTraversal));

        reset_repo_root_cache();
    }

    #[test]
    fn test_reject_workspace_separator() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(Some("a/b"), "file.rs");
        assert_eq!(result, Err(RepoPathError::InvalidWorkspace));

        reset_repo_root_cache();
    }

    #[test]
    fn test_reject_workspace_parent() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(Some(".."), "file.rs");
        assert_eq!(result, Err(RepoPathError::InvalidWorkspace));

        reset_repo_root_cache();
    }

    #[test]
    fn test_valid_with_workspace() {
        let _alone = alone();
        reset_repo_root_cache();

        // Use actual repo root for this test
        let root = repo_root();
        let expected = root.join("talkos-core").join("src").join("lib.rs");

        let result = resolve_repo_path(Some("talkos-core"), "src/lib.rs").unwrap();
        assert_eq!(result, expected);

        reset_repo_root_cache();
    }

    #[test]
    fn test_double_workspace_prefix() {
        let _alone = alone();
        reset_repo_root_cache();

        // Use actual repo root for this test
        let root = repo_root();
        let expected = root.join("talkos-core").join("src").join("lib.rs");

        // Path already has workspace prefix, should be stripped
        let result = resolve_repo_path(Some("talkos-core"), "talkos-core/src/lib.rs").unwrap();
        assert_eq!(result, expected);

        reset_repo_root_cache();
    }
}
