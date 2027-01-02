// ============================================================================
// File: talkos-core/src/core/fs/repo_root.rs
// Module: Repository Root Path Resolution
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds the folder of the repository, and turns the relative paths of search
// results into full ones. So show, open and explain work from any folder.
//
//   - Where the root comes from, in this order: the variable
//     TALKOS_REPO_ROOT if it names a folder, then a walk upward from the
//     current folder, and if that finds nothing the current folder itself.
//   - Safety: absolute paths and paths with ".." are refused.
//   - The root is looked up once and then kept for the whole program.
//   - Paths that start with ".talkos/" are logs and history. They lead to the
//     data folder of the user and not into the repository.
// ============================================================================

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

// ============================================================================
// Static Cache
// ============================================================================

// A Mutex and not a OnceLock, because a OnceLock can not be emptied again, and
// the tests need that.
static REPO_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Empties the kept root, so that each test starts fresh. Only tests have this
/// function.
#[cfg(test)]
pub fn reset_repo_root_cache() {
    let mut cache = REPO_ROOT.lock().unwrap();
    *cache = None;
}

// ============================================================================
// Repository Root Discovery
// ============================================================================

/// Walks upward from `start` and returns the root of the repository.
///
/// The first folder with a `.git` folder in it wins. If there is none up to
/// the top, the nearest folder with a `Cargo.toml` is taken, and without that
/// `start` itself.
///
/// `.git` goes first because each crate of the workspace has a `Cargo.toml` of
/// its own: talkos-core/Cargo.toml exists, but the root is one folder up.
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

/// Returns the root of the repository.
///
/// - First the variable `TALKOS_REPO_ROOT`, if it names a folder that exists.
///   If it does not, a warning is printed and the walk is used.
/// - Then the walk upward from the current folder (see `find_repo_root`). If
///   it finds nothing, the result is the current folder.
///
/// The result is kept for the whole program. Later calls return the same path,
/// even if the variable or the current folder has changed since.
pub fn repo_root() -> PathBuf {
    // The inner braces end the lock at once. It must not be held any more when
    // the lock is taken again at the end.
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
    /// Writes the error as a short English sentence.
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

/// Turns the path of a search result into a full path.
///
/// `workspace` is the crate that the file belongs to, if it is known, and
/// `rel_path` is the path inside it. The file does not have to exist.
///
/// - An absolute `rel_path`, or one with ".." in it, gives an error.
/// - A `workspace` with a slash, a backslash or ".." gives an error.
/// - If `rel_path` already starts with the workspace, that is not added twice.
/// - A path below ".talkos/" leads to the user's logs and history. If it names
///   none of the known stores, it gives `ParentTraversal`.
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
// Testing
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

    /// The folder in the variable is used as the root.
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

    /// A variable that names no folder is ignored.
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

    /// The walk finds the folder that has `.git` in it.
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

    /// Without `.git`, the walk finds the folder with a `Cargo.toml`.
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

    /// With neither of them, the start folder comes back.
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

    /// An absolute path is refused.
    #[test]
    fn test_reject_absolute() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "/etc/passwd");
        assert_eq!(result, Err(RepoPathError::AbsolutePath));

        reset_repo_root_cache();
    }

    /// A path that starts with ".." is refused.
    #[test]
    fn test_reject_parent_dir() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "../evil");
        assert_eq!(result, Err(RepoPathError::ParentTraversal));

        reset_repo_root_cache();
    }

    /// A path with ".." in the middle is refused too.
    #[test]
    fn test_reject_parent_middle() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(None, "a/../b");
        assert_eq!(result, Err(RepoPathError::ParentTraversal));

        reset_repo_root_cache();
    }

    /// A workspace name with a slash in it is refused.
    #[test]
    fn test_reject_workspace_separator() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(Some("a/b"), "file.rs");
        assert_eq!(result, Err(RepoPathError::InvalidWorkspace));

        reset_repo_root_cache();
    }

    /// ".." is refused as a workspace name.
    #[test]
    fn test_reject_workspace_parent() {
        let _alone = alone();
        reset_repo_root_cache();

        let result = resolve_repo_path(Some(".."), "file.rs");
        assert_eq!(result, Err(RepoPathError::InvalidWorkspace));

        reset_repo_root_cache();
    }

    /// Workspace and path are joined below the root.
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

    /// A path that already has the workspace in front does not get it twice.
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

// END OF FILE
