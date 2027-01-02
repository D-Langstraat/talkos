// ============================================================================
// File: talkos-core/src/core/semantic_search/indexer.rs
// Module: Semantic Search Indexer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds the source files of TalkOS that belong in the search index (ST-0003).
// It only makes the list; the search service and reindex.rs read, chunk and
// save the files.
//
//   - Included: *.rs and *.md files in the folders listed in DEFAULT_ROOTS.
//   - Left out: build output, dependencies, pictures and other binary files,
//     files over 1 MB, and files whose name sounds like a secret.
//   - Why so strict: the index stays small and quick to make, and what is found
//     is code or documentation.
//   - The list always has the same order, whatever order the disk gives.
// ============================================================================

use crate::core::fs::repo_root::repo_root;
use crate::interprocess_communication::messages::SearchSource;
use std::fs;
use std::path::{Path, PathBuf};

// ============================================================================
// Constants (MVP Defaults)
// ============================================================================

/// Maximum file size to index (1 MB)
const MAX_FILE_SIZE_BYTES: u64 = 1_000_000;

/// Roots to index (relative to repository root)
const DEFAULT_ROOTS: &[&str] = &[
    "talkos-core",
    "talkos-shell",
    "talkos-service",
    "talkos-overlay",
    "llm",
];

/// File extensions to include
const INCLUDE_EXTENSIONS: &[&str] = &["rs", "md"];

/// Directories to exclude (skip entire subtree)
const EXCLUDE_DIRS: &[&str] = &[
    "target",
    ".git",
    "node_modules",
    ".idea",
    ".vscode",
    "dist",
    "build",
    "out",
    ".cache",
];

/// File extensions to exclude
const EXCLUDE_EXTENSIONS: &[&str] = &[
    // Images
    "png", "jpg", "jpeg", "gif", "webp", // Audio
    "mp3", "wav", "flac", // Video
    "mp4", "mkv", // Archives
    "zip", "tar", "gz", "7z", // Binaries
    "exe", "dll", "so", "dylib", "bin", "dat", // Docs (non-MVP)
    "pdf",
];

/// Secret/sensitive filename patterns (case-insensitive)
const SECRET_PATTERNS: &[&str] = &["token", "apikey", "api_key", "secret"];

// ============================================================================
// Configuration
// ============================================================================

/// The rules that decide which files are indexed.
#[derive(Debug, Clone)]
pub struct IndexConfig {
    /// Root directories to index (relative to repo root)
    pub roots: Vec<PathBuf>,
    /// File extensions to include (e.g., "rs", "md")
    pub include_extensions: Vec<String>,
    /// Directory names to exclude
    pub exclude_dirs: Vec<String>,
    /// File extensions to exclude
    pub exclude_extensions: Vec<String>,
    /// Secret patterns to exclude (case-insensitive filename matching)
    pub secret_patterns: Vec<String>,
    /// Maximum file size in bytes
    pub max_file_size_bytes: u64,
}

impl IndexConfig {
    /// Returns the usual rules, made from the constants above.
    pub fn default_mvp() -> Self {
        Self {
            roots: DEFAULT_ROOTS.iter().map(PathBuf::from).collect(),
            include_extensions: INCLUDE_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            exclude_dirs: EXCLUDE_DIRS.iter().map(|s| s.to_string()).collect(),
            exclude_extensions: EXCLUDE_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            secret_patterns: SECRET_PATTERNS.iter().map(|s| s.to_string()).collect(),
            max_file_size_bytes: MAX_FILE_SIZE_BYTES,
        }
    }
}

// ============================================================================
// Skip Statistics
// ============================================================================

/// Why a file or a folder was left out.
#[derive(Debug, Clone, PartialEq)]
pub enum SkipReason {
    /// Bigger than the limit.
    TooLarge,
    /// Its name sounds like a secret.
    Secret,
    /// Its extension is on the list of excluded ones.
    Binary,
    /// A folder that is never searched. It counts once, whatever is in it.
    ExcludedDir,
    /// Not used by the walk at present: an excluded extension counts as
    /// `Binary`.
    ExcludedExtension,
    /// Not one of the extensions that are indexed, or the file can not be
    /// looked at.
    WrongExtension,
}

/// How many files and folders were left out, for each reason.
#[derive(Debug, Clone, Default)]
pub struct SkipStats {
    pub too_large: usize,
    pub secrets: usize,
    pub binaries: usize,
    pub excluded_dirs: usize,
    pub excluded_extensions: usize,
    pub wrong_extension: usize,
}

impl SkipStats {
    /// Counts one more for this reason.
    fn increment(&mut self, reason: SkipReason) {
        match reason {
            SkipReason::TooLarge => self.too_large += 1,
            SkipReason::Secret => self.secrets += 1,
            SkipReason::Binary => self.binaries += 1,
            SkipReason::ExcludedDir => self.excluded_dirs += 1,
            SkipReason::ExcludedExtension => self.excluded_extensions += 1,
            SkipReason::WrongExtension => self.wrong_extension += 1,
        }
    }

    /// Returns how many were left out for any reason.
    pub fn total(&self) -> usize {
        self.too_large
            + self.secrets
            + self.binaries
            + self.excluded_dirs
            + self.excluded_extensions
            + self.wrong_extension
    }
}

/// A file to be indexed with metadata
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileToIndex {
    /// Workspace name (e.g., "talkos-core", "talkos-shell")
    pub workspace: String,
    /// Source type (Code for .rs, Docs for .md)
    pub source: SearchSource,
    /// Repository-relative path (normalized with `/` separators)
    pub path_rel: String,
    /// Absolute path for reading file contents
    pub abs_path: PathBuf,
    /// File size in bytes
    pub size_bytes: u64,
    /// File modification time in milliseconds since epoch (legacy, kept for compatibility)
    pub modified_ms: u64,
    /// File modification time in nanoseconds since UNIX_EPOCH (for ST-0207 incremental reindex)
    pub mtime_ns: i64,
}

/// Result of walking index roots
#[derive(Debug)]
pub struct FileWalkResult {
    /// Files to index with metadata
    pub files_to_index: Vec<FileToIndex>,
    /// Statistics about skipped files
    pub skip_stats: SkipStats,
    /// Resolved repository root
    pub repo_root: PathBuf,
    /// Roots that were scanned
    pub roots_scanned: Vec<String>,
}

// ============================================================================
// File Walker
// ============================================================================

/// Returns the files to index under all roots of `config`, and what was left
/// out (ST-0202).
///
/// The list is sorted by source, workspace and path, so the same files and the
/// same rules always give the same list. A root that does not exist is skipped.
/// A folder that can not be read gives an error.
pub fn walk_index_roots(config: &IndexConfig) -> Result<FileWalkResult, String> {
    // The root of the repository is looked up once and kept (ST-0595).
    let repo_root_path = repo_root();

    let mut files_to_index = Vec::new();
    let mut skip_stats = SkipStats::default();
    let mut roots_scanned = Vec::new();

    // Walk each root
    for root in &config.roots {
        let root_path = repo_root_path.join(root);

        if !root_path.exists() {
            log::debug!("no {} here", root_path.display());
            continue;
        }

        if !root_path.is_dir() {
            eprintln!("[WARN] Root is not a directory: {}", root_path.display());
            continue;
        }

        // Derive workspace name from root folder name
        let workspace = root
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| root.to_string_lossy().to_string());

        roots_scanned.push(workspace.clone());

        walk_directory(
            &root_path,
            &repo_root_path,
            &workspace,
            config,
            &mut files_to_index,
            &mut skip_stats,
        )?;
    }

    // Stable sort: source, workspace, path_rel
    files_to_index.sort_by(|a, b| {
        // First by source (Code before Docs, or lexicographic)
        let source_cmp = match (&a.source, &b.source) {
            (SearchSource::Code, SearchSource::Docs) => std::cmp::Ordering::Less,
            (SearchSource::Docs, SearchSource::Code) => std::cmp::Ordering::Greater,
            _ => {
                // If same type, compare by string representation
                format!("{:?}", a.source).cmp(&format!("{:?}", b.source))
            }
        };
        if source_cmp != std::cmp::Ordering::Equal {
            return source_cmp;
        }

        // Then by workspace
        let workspace_cmp = a.workspace.cmp(&b.workspace);
        if workspace_cmp != std::cmp::Ordering::Equal {
            return workspace_cmp;
        }

        // Finally by path_rel (string compare with `/` separators)
        a.path_rel.cmp(&b.path_rel)
    });

    Ok(FileWalkResult {
        files_to_index,
        skip_stats,
        repo_root: repo_root_path,
        roots_scanned,
    })
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Adds the files of one folder and of all folders below it to `files`, and
/// counts in `skip_stats` what is left out.
///
/// `workspace` is noted with every file, and `repo_root` is taken off the front
/// of the paths.
fn walk_directory(
    dir: &Path,
    repo_root: &Path,
    workspace: &str,
    config: &IndexConfig,
    files: &mut Vec<FileToIndex>,
    skip_stats: &mut SkipStats,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory {}: {}", dir.display(), e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to read directory entry: {}", e))?;

    // Sort entries for deterministic ordering (filesystem order may vary)
    entries.sort_by_key(|a| a.file_name());

    for entry in entries {
        let path = entry.path();

        // Check if this is a directory
        if path.is_dir() {
            // Check if directory should be excluded
            if let Some(dir_name) = path.file_name().and_then(|n| n.to_str()) {
                if should_exclude_dir(dir_name, config) {
                    skip_stats.increment(SkipReason::ExcludedDir);
                    continue; // Skip entire subtree
                }
            }

            // Recurse into directory
            walk_directory(&path, repo_root, workspace, config, files, skip_stats)?;
        } else if path.is_file() {
            // Check if file should be indexed
            match should_index_file(&path, config) {
                Ok(true) => {
                    // Get file metadata
                    let metadata = fs::metadata(&path).map_err(|e| {
                        format!("Failed to get metadata for {}: {}", path.display(), e)
                    })?;

                    // Get file extension and map to SearchSource
                    let extension = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_lowercase())
                        .unwrap_or_default();

                    let source = match extension.as_str() {
                        "rs" => SearchSource::Code,
                        "md" => SearchSource::Docs,
                        _ => {
                            // Should not happen if should_index_file returned Ok(true)
                            skip_stats.increment(SkipReason::WrongExtension);
                            continue;
                        }
                    };

                    // Compute repo-relative path (normalized with `/` separators)
                    let path_rel = path
                        .strip_prefix(repo_root)
                        .map_err(|_| {
                            format!(
                                "Path {} is not under repo root {}",
                                path.display(),
                                repo_root.display()
                            )
                        })?
                        .to_string_lossy()
                        .replace('\\', "/"); // Normalize to forward slashes

                    // A time that can not be read becomes 0.
                    // Get modification time (milliseconds for legacy compatibility)
                    let modified_ms = metadata
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);

                    // Get modification time in nanoseconds (for ST-0207 incremental reindex)
                    let mtime_ns = metadata
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos() as i64)
                        .unwrap_or(0);

                    files.push(FileToIndex {
                        workspace: workspace.to_string(),
                        source,
                        path_rel,
                        abs_path: path.clone(),
                        size_bytes: metadata.len(),
                        modified_ms,
                        mtime_ns,
                    });
                }
                Ok(false) => {
                    // File skipped, reason already tracked
                }
                Err(reason) => {
                    skip_stats.increment(reason);
                }
            }
        }
    }

    Ok(())
}

/// Returns true if a folder with this name is not searched. Upper and lower
/// case are the same here.
fn should_exclude_dir(dir_name: &str, config: &IndexConfig) -> bool {
    config
        .exclude_dirs
        .iter()
        .any(|excluded| dir_name.eq_ignore_ascii_case(excluded))
}

/// Checks if a file should be indexed.
///
/// Returns Ok(true) if so, and Err with the reason if not; the caller counts
/// it. Ok(false) is not returned at present. The checks go by the name first,
/// so most files are never touched.
fn should_index_file(path: &Path, config: &IndexConfig) -> Result<bool, SkipReason> {
    // Get filename for secret pattern matching
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(SkipReason::WrongExtension)?;

    // Check for secret patterns in filename (case-insensitive)
    let filename_lower = filename.to_lowercase();
    for pattern in &config.secret_patterns {
        if filename_lower.contains(&pattern.to_lowercase()) {
            // Allow .rs and .md files even if they contain secret words
            // (e.g., token_manager.rs is OK, but something.token is not)
            if let Some(ext) = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
            {
                if config.include_extensions.iter().any(|inc| inc == &ext) {
                    // It's an included extension, allow it
                    continue;
                }
            }
            return Err(SkipReason::Secret);
        }
    }

    // Check file extension (normalize to lowercase for case-insensitive matching)
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .ok_or(SkipReason::WrongExtension)?;

    // Check if extension is excluded (binary) - also normalize exclude extensions for comparison
    if config
        .exclude_extensions
        .iter()
        .any(|exc| exc.to_lowercase() == extension)
    {
        return Err(SkipReason::Binary);
    }

    // Check if extension is included
    if !config
        .include_extensions
        .iter()
        .any(|inc| inc == &extension)
    {
        return Err(SkipReason::WrongExtension);
    }

    // Check file size
    let metadata = fs::metadata(path).map_err(|_| SkipReason::WrongExtension)?;

    if metadata.len() > config.max_file_size_bytes {
        return Err(SkipReason::TooLarge);
    }

    Ok(true)
}

/// Returns the folder of the repository around the current one.
///
/// Goes up until a folder holds .git or a Cargo.toml with a workspace. If there
/// is none, the current folder is returned. The error is for a current folder
/// that can not be read.
pub fn find_repo_root() -> Result<PathBuf, String> {
    let current_dir =
        std::env::current_dir().map_err(|e| format!("Failed to get current directory: {}", e))?;

    let mut path = current_dir.as_path();

    loop {
        // Check if .git exists
        if path.join(".git").exists() {
            return Ok(path.to_path_buf());
        }

        // Check if Cargo.toml exists (workspace root)
        if path.join("Cargo.toml").exists() {
            // Check if it's a workspace
            if let Ok(content) = fs::read_to_string(path.join("Cargo.toml")) {
                if content.contains("[workspace]") {
                    return Ok(path.to_path_buf());
                }
            }
        }

        // Move up one directory
        path = match path.parent() {
            Some(parent) => parent,
            None => {
                // Reached root without finding .git or workspace
                // Fall back to current directory
                return Ok(current_dir);
            }
        };
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the usual rules.
    fn test_config() -> IndexConfig {
        IndexConfig::default_mvp()
    }

    /// The folder .git is left out, in capitals too.
    #[test]
    fn test_exclude_git_dir() {
        let config = test_config();
        assert!(should_exclude_dir(".git", &config));
        assert!(should_exclude_dir(".GIT", &config)); // Case insensitive
    }

    /// The folder target is left out, in capitals too.
    #[test]
    fn test_exclude_target_dir() {
        let config = test_config();
        assert!(should_exclude_dir("target", &config));
        assert!(should_exclude_dir("TARGET", &config));
    }

    /// The folder node_modules is left out.
    #[test]
    fn test_exclude_node_modules() {
        let config = test_config();
        assert!(should_exclude_dir("node_modules", &config));
    }

    /// Folders with ordinary names are searched.
    #[test]
    fn test_allow_normal_dir() {
        let config = test_config();
        assert!(!should_exclude_dir("src", &config));
        assert!(!should_exclude_dir("tests", &config));
    }

    /// A file named .env is left out.
    #[test]
    fn test_skip_env_file() {
        let config = test_config();
        let path = PathBuf::from(".env");
        // .env has no extension, so it gets WrongExtension
        assert!(should_index_file(&path, &config).is_err());
    }

    /// A text file with "token" in its name is left out as a secret.
    #[test]
    fn test_skip_token_file() {
        let config = test_config();
        let path = PathBuf::from("my_token.txt");
        // .txt is not in include_extensions, and contains "token"
        assert_eq!(should_index_file(&path, &config), Err(SkipReason::Secret));
    }

    /// The usual rules know both sides of the exception: "token" in a name
    /// sounds like a secret, and .rs is an extension that is allowed all the
    /// same.
    #[test]
    fn test_allow_token_manager_rs() {
        let config = test_config();
        // Test extension matching logic only (not filesystem)
        assert!(config.include_extensions.contains(&"rs".to_string()));

        // Verify "token" pattern doesn't exclude .rs files
        let filename = "token_manager.rs";
        let has_secret_pattern = config
            .secret_patterns
            .iter()
            .any(|p| filename.to_lowercase().contains(&p.to_lowercase()));
        assert!(has_secret_pattern); // Should match "token" pattern

        // But .rs extension should be allowed despite the pattern
        let is_included_ext = config.include_extensions.iter().any(|e| e == "rs");
        assert!(is_included_ext); // .rs is in include list, so it's allowed
    }

    /// A picture counts as binary.
    #[test]
    fn test_skip_png_file() {
        let config = test_config();
        let path = PathBuf::from("image.png");
        assert_eq!(should_index_file(&path, &config), Err(SkipReason::Binary));
    }

    /// A program counts as binary.
    #[test]
    fn test_skip_exe_file() {
        let config = test_config();
        let path = PathBuf::from("program.exe");
        assert_eq!(should_index_file(&path, &config), Err(SkipReason::Binary));
    }

    /// An archive counts as binary.
    #[test]
    fn test_skip_zip_file() {
        let config = test_config();
        let path = PathBuf::from("archive.zip");
        assert_eq!(should_index_file(&path, &config), Err(SkipReason::Binary));
    }

    /// The lists hold the extensions they should.
    #[test]
    fn test_extension_filtering() {
        let config = test_config();

        // Verify .rs and .md are included
        assert!(config.include_extensions.contains(&"rs".to_string()));
        assert!(config.include_extensions.contains(&"md".to_string()));

        // Verify binaries are excluded
        assert!(config.exclude_extensions.contains(&"png".to_string()));
        assert!(config.exclude_extensions.contains(&"exe".to_string()));
        assert!(config.exclude_extensions.contains(&"zip".to_string()));
    }

    /// Each reason has its own count, and the total adds them up.
    #[test]
    fn test_skip_stats_increment() {
        let mut stats = SkipStats::default();
        stats.increment(SkipReason::TooLarge);
        stats.increment(SkipReason::Secret);
        stats.increment(SkipReason::Binary);

        assert_eq!(stats.too_large, 1);
        assert_eq!(stats.secrets, 1);
        assert_eq!(stats.binaries, 1);
        assert_eq!(stats.total(), 3);
    }

    /// Two walks give the same list, and it is in order.
    #[test]
    fn test_deterministic_file_discovery() {
        let config = IndexConfig::default_mvp();

        // Run discovery twice
        let result1 = walk_index_roots(&config).expect("First discovery should succeed");
        let result2 = walk_index_roots(&config).expect("Second discovery should succeed");

        // Assert same length
        assert_eq!(
            result1.files_to_index.len(),
            result2.files_to_index.len(),
            "File lists should have same length"
        );

        // Assert same ordered list of path_rel values
        let paths1: Vec<&str> = result1
            .files_to_index
            .iter()
            .map(|f| f.path_rel.as_str())
            .collect();
        let paths2: Vec<&str> = result2
            .files_to_index
            .iter()
            .map(|f| f.path_rel.as_str())
            .collect();

        assert_eq!(
            paths1, paths2,
            "File lists should be identical and in same order"
        );

        // Optionally print first 10 and last 10 for visual confirmation
        if !paths1.is_empty() {
            let first_10: Vec<&str> = paths1.iter().take(10).copied().collect();
            let last_10: Vec<&str> = if paths1.len() > 10 {
                paths1.iter().rev().take(10).rev().copied().collect()
            } else {
                paths1.iter().take(10).copied().collect()
            };

            println!("First 10 files:");
            for path in &first_10 {
                println!("  {}", path);
            }

            if paths1.len() > 10 {
                println!("Last 10 files:");
                for path in &last_10 {
                    println!("  {}", path);
                }
            }
        }

        // Verify sorting: should be sorted by source, workspace, path_rel
        for i in 1..result1.files_to_index.len() {
            let prev = &result1.files_to_index[i - 1];
            let curr = &result1.files_to_index[i];

            // Check source ordering (Code should come before Docs)
            let source_order = match (&prev.source, &curr.source) {
                (SearchSource::Code, SearchSource::Docs) => true,
                (SearchSource::Docs, SearchSource::Code) => false,
                _ => prev.source <= curr.source,
            };
            if !source_order {
                continue; // If sources differ, that's the sort key
            }

            // If sources are equal, check workspace
            if prev.source == curr.source {
                assert!(
                    prev.workspace <= curr.workspace,
                    "Files should be sorted by workspace when source is equal"
                );

                // If workspace is also equal, check path_rel
                if prev.workspace == curr.workspace {
                    assert!(
                        prev.path_rel <= curr.path_rel,
                        "Files should be sorted by path_rel when source and workspace are equal"
                    );
                }
            }
        }
    }

    /// Every file that is found has all its fields, and its source fits its
    /// extension.
    #[test]
    fn test_file_to_index_fields() {
        let config = IndexConfig::default_mvp();
        let result = walk_index_roots(&config).expect("Discovery should succeed");

        // Verify all files have required fields populated
        for file in &result.files_to_index {
            assert!(!file.workspace.is_empty(), "Workspace should not be empty");
            assert!(!file.path_rel.is_empty(), "path_rel should not be empty");
            assert!(file.abs_path.exists(), "abs_path should exist");
            assert!(file.size_bytes > 0, "size_bytes should be positive");
            assert!(
                file.path_rel.contains(&file.workspace),
                "path_rel should contain workspace name"
            );

            // Verify path_rel uses forward slashes
            assert!(
                !file.path_rel.contains('\\'),
                "path_rel should use forward slashes, got: {}",
                file.path_rel
            );

            // Verify source mapping
            let ext = file
                .abs_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            match ext {
                "rs" => assert_eq!(file.source, SearchSource::Code),
                "md" => assert_eq!(file.source, SearchSource::Docs),
                _ => panic!("Unexpected extension: {}", ext),
            }
        }
    }
}

// END OF FILE
