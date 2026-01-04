# Repository Root Resolution in TalkOS

**Status**: Implemented (ST-0595, ST-0595B)
**Version**: 1.0
**Last Updated**: 2026-01-04

---

## Overview

TalkOS implements a centralized repository root discovery and path resolution system that eliminates current working directory (CWD) dependencies. This design ensures the shell, indexer, and all TalkOS components work reliably regardless of where they're launched from.

**Key Benefits**:
- Shell runs from repo root, subdirectories, or arbitrary locations (via env var)
- TTS/STT models load correctly from any launch context
- Search actions (`show`, `open`, `explain`) resolve files deterministically
- Security boundary prevents path traversal exploits
- Test isolation via `TALKOS_REPO_ROOT` override
- Future-proof API for OS evolution (repo root → knowledge root)

---

## Architecture

### Module Location
```
talkos-core/src/core/fs/repo_root.rs
```

### Public API
```rust
// Get cached repository root (call from anywhere)
pub fn repo_root() -> PathBuf

// Resolve a search result path to absolute PathBuf (with security validation)
pub fn resolve_repo_path(workspace: Option<&str>, rel_path: &str)
    -> Result<PathBuf, RepoPathError>

// Error type for path validation failures
pub enum RepoPathError {
    AbsolutePath,       // rel_path was absolute
    ParentTraversal,    // rel_path contained ..
    InvalidWorkspace,   // workspace contained / or \ or ..
}

// Test-only: reset cache between tests
#[cfg(test)]
pub fn reset_repo_root_cache()
```

---

## How It Works

### 1. Repository Root Discovery

**Three-Tier Precedence** (evaluated once per process, cached):

```
1. Environment Variable Override (validated)
   ↓
2. Filesystem Walk-Up Discovery
   ↓
3. Fallback to Current Directory
```

#### Tier 1: Environment Variable Override

```rust
if let Ok(root) = std::env::var("TALKOS_REPO_ROOT") {
    if root.is_dir() && root.exists() {
        return root;  // ✅ Use override
    } else {
        eprintln!("Warning: TALKOS_REPO_ROOT is invalid, using walk-up");
        // Fall through to Tier 2
    }
}
```

**Use case**: Testing, CI/CD, running from outside repo

**Example**:
```bash
cd /tmp
TALKOS_REPO_ROOT=/home/user/dev/talkos ./talkos-shell
# Shell finds models at /home/user/dev/talkos/models/*
```

#### Tier 2: Filesystem Walk-Up Discovery

**Strategy**: Walk from `current_dir()` to filesystem root, looking for:
1. `.git/` directory (preferred)
2. Any `Cargo.toml` file (fallback)

**Key insight**: In workspace repos (like TalkOS), multiple `Cargo.toml` files exist:
- `/home/user/dev/talkos/Cargo.toml` (workspace root) ✅
- `/home/user/dev/talkos/talkos-core/Cargo.toml` (member) ❌
- `/home/user/dev/talkos/talkos-shell/Cargo.toml` (member) ❌

**Solution**: Prioritize `.git/` to avoid stopping at workspace members.

```rust
fn find_repo_root(start: &Path) -> PathBuf {
    let mut current = start;
    let mut fallback_cargo_toml = None;

    loop {
        // .git always wins
        if current.join(".git").is_dir() {
            return current.to_path_buf();
        }

        // Remember first Cargo.toml as fallback
        if fallback_cargo_toml.is_none() && current.join("Cargo.toml").is_file() {
            fallback_cargo_toml = Some(current.to_path_buf());
        }

        // Move to parent or return fallback/start
        match current.parent() {
            Some(parent) => current = parent,
            None => return fallback_cargo_toml.unwrap_or_else(|| start.to_path_buf()),
        }
    }
}
```

**Walk-up example** (from nested directory):
```
Start: /home/user/dev/talkos/talkos-core/src
  ↓
Check: /home/user/dev/talkos/talkos-core/src (.git? ❌, Cargo.toml? ❌)
  ↓
Check: /home/user/dev/talkos/talkos-core (.git? ❌, Cargo.toml? ✅ remember as fallback)
  ↓
Check: /home/user/dev/talkos (.git? ✅ FOUND!)
  ↓
Return: /home/user/dev/talkos
```

#### Tier 3: Fallback to Current Directory

If no `.git/` or `Cargo.toml` found all the way to filesystem root, return the starting directory.

**Use case**: Running TalkOS in a non-git directory (rare, but graceful)

---

### 2. Process-Wide Caching

```rust
use std::sync::Mutex;

static REPO_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn repo_root() -> PathBuf {
    let mut cache = REPO_ROOT.lock().unwrap();

    if let Some(root) = cache.as_ref() {
        return root.clone();  // ✅ Already computed
    }

    // Compute once
    let root = /* three-tier logic */;
    *cache = Some(root.clone());
    root
}
```

**Why caching matters**:
- `repo_root()` called frequently (model loading, file resolution, search actions)
- Filesystem walk is expensive (multiple `stat` calls)
- Cached value is immutable (repo root doesn't change during process lifetime)

**Warning logged once**: If `TALKOS_REPO_ROOT` is invalid, warning prints only on first call (before caching).

---

### 3. Safe Path Resolution

#### API Design

```rust
pub fn resolve_repo_path(
    workspace: Option<&str>,  // e.g., Some("talkos-core")
    rel_path: &str            // e.g., "src/lib.rs"
) -> Result<PathBuf, RepoPathError>
```

**Input contract** (from `SearchResult`):
- `workspace`: Optional crate/package name (no slashes, no `..`)
- `rel_path`: Repo-relative path (no leading `/`, no `..` segments)

**Output**: Absolute path like `/home/user/dev/talkos/talkos-core/src/lib.rs`

#### Security Validation

**Step 1: Reject absolute paths**
```rust
if Path::new(rel_path).is_absolute() {
    return Err(RepoPathError::AbsolutePath);
}
```

**Example**: `resolve_repo_path(None, "/etc/passwd")` → `Err(AbsolutePath)`

**Step 2: Reject `..` traversal**
```rust
for component in Path::new(rel_path).components() {
    if component == Component::ParentDir {
        return Err(RepoPathError::ParentTraversal);
    }
}
```

**Examples**:
- `resolve_repo_path(None, "../evil")` → `Err(ParentTraversal)`
- `resolve_repo_path(None, "a/../b")` → `Err(ParentTraversal)`

**Step 3: Validate workspace**
```rust
if let Some(ws) = workspace {
    if ws.contains('/') || ws.contains('\\') || ws.contains("..") {
        return Err(RepoPathError::InvalidWorkspace);
    }
}
```

**Examples**:
- `resolve_repo_path(Some("a/b"), "file.rs")` → `Err(InvalidWorkspace)`
- `resolve_repo_path(Some(".."), "file.rs")` → `Err(InvalidWorkspace)`

#### Double-Prefix Handling (Best-Effort)

**Problem**: Search results may include workspace in path:
```rust
SearchResult {
    workspace: Some("talkos-core"),
    path: "talkos-core/src/lib.rs",  // ← workspace already in path
}
```

**Without fix**:
```
repo_root().join("talkos-core").join("talkos-core/src/lib.rs")
= /home/user/dev/talkos/talkos-core/talkos-core/src/lib.rs  // ❌ Wrong
```

**With fix** (strip prefix if present):
```rust
let rel_path = if let Some(ws) = workspace {
    let prefix = format!("{}/", ws);
    if rel_path.starts_with(&prefix) {
        rel_path.strip_prefix(&prefix).unwrap()  // Strip "talkos-core/"
    } else {
        rel_path
    }
} else {
    rel_path
};
```

**Result**:
```
repo_root().join("talkos-core").join("src/lib.rs")
= /home/user/dev/talkos/talkos-core/src/lib.rs  // ✅ Correct
```

**Note**: This is best-effort. The contract is that `path` should NOT include workspace prefix, but we handle it gracefully if it does.

#### Path Joining Logic

```rust
let mut result = repo_root();  // /home/user/dev/talkos

if let Some(ws) = workspace {
    result.push(ws);  // /home/user/dev/talkos/talkos-core
}

result.push(rel_path);  // /home/user/dev/talkos/talkos-core/src/lib.rs

Ok(result)
```

---

## Usage Patterns

### Pattern 1: Model Loading (TTS/STT)

**Before ST-0595** (CWD-dependent):
```rust
let piper_exe = "models/piper/piper";  // ❌ Breaks from subdirectories
let piper_backend = PiperTtsBackend::new(piper_exe, model);
```

**After ST-0595** (CWD-independent):
```rust
let piper_exe = repo_root().join("models/piper/piper");  // ✅ Always works
let piper_backend = PiperTtsBackend::new(&piper_exe, &model);
```

**Why it works**:
- From repo root: `repo_root()` → `/home/user/dev/talkos` → `/home/user/dev/talkos/models/piper/piper`
- From subdir: `repo_root()` → `/home/user/dev/talkos` (via walk-up) → same result

### Pattern 2: Search Actions (show/open/explain)

**Before ST-0595** (inline resolution):
```rust
// In shell's open command
let abs_path = std::env::current_dir().unwrap().join(&result.path);  // ❌ CWD-dependent
println!("VS Code: code -g {}:{}", abs_path.display(), line);
```

**After ST-0595** (centralized resolution):
```rust
use talkos_core::{resolve_repo_path, RepoPathError};

let abs_path = resolve_repo_path(result.workspace.as_deref(), &result.path)
    .expect("Invalid path from search result");
println!("VS Code: code -g {}:{}", abs_path.display(), line);
```

**Output**:
```
VS Code: code -g /home/user/dev/talkos/talkos-core/src/lib.rs:42
```

### Pattern 3: Future Log/History Indexing (M5)

**Anticipated usage**:
```rust
// Discover log files
let log_dir = repo_root().join("logs");
for entry in std::fs::read_dir(log_dir)? {
    let path = entry?.path();
    index_log_file(&path)?;
}
```

**Benefit**: Works from any CWD, respects `TALKOS_REPO_ROOT` for test isolation.

---

## Testing Strategy

### Unit Tests (12 tests, all in `repo_root.rs`)

**Test isolation pattern**:
```rust
#[test]
fn test_env_override() {
    reset_repo_root_cache();  // Clear cache

    let temp_dir = create_temp_dir();
    std::env::set_var("TALKOS_REPO_ROOT", &temp_dir);

    assert_eq!(repo_root(), temp_dir);

    std::env::remove_var("TALKOS_REPO_ROOT");  // Cleanup
    reset_repo_root_cache();
}
```

**Coverage**:
1. `test_env_override` - Valid env var returns that path
2. `test_env_override_invalid` - Invalid env var falls back to walk-up
3. `test_find_git` - Walk-up finds `.git/` at ancestor
4. `test_find_cargo_toml` - Walk-up finds `Cargo.toml` as fallback
5. `test_fallback_to_start` - No markers returns start path
6. `test_reject_absolute` - `/etc/passwd` rejected
7. `test_reject_parent_dir` - `../evil` rejected
8. `test_reject_parent_middle` - `a/../b` rejected
9. `test_reject_workspace_separator` - `a/b` workspace rejected
10. `test_reject_workspace_parent` - `..` workspace rejected
11. `test_valid_with_workspace` - Correct path joining
12. `test_double_workspace_prefix` - Strips duplicate prefix

### Integration Tests (manual, documented in ST-0595 acceptance)

**Test 1: Shell from repo root**
```bash
cd /home/user/dev/talkos
./target/release/talkos-shell
# Expected: TTS/STT load, search/show/open work
```

**Test 2: Shell from subdirectory**
```bash
cd /home/user/dev/talkos/talkos-core/src
../../target/release/talkos-shell
# Expected: TTS/STT load (was panicking before ST-0595B), search/show work
```

**Test 3: Shell with env override**
```bash
cd /tmp
TALKOS_REPO_ROOT=/home/user/dev/talkos /home/user/dev/talkos/target/release/talkos-shell
# Expected: TTS/STT load, shell functional
```

---

## Design Rationale

### Why Not Just Use `std::env::current_dir()`?

**Problem**: CWD varies based on where the user launches the shell.

**Example failure** (before ST-0595):
```bash
cd /home/user/dev/talkos/talkos-core/src
../../target/release/talkos-shell

# Shell tries to load models:
# current_dir().join("models/piper/piper")
# = /home/user/dev/talkos/talkos-core/src/models/piper/piper  ❌ Doesn't exist
#
# Panic: "piper executable not found"
```

**Solution**: Walk up to find repo root, use that as base for all paths.

### Why Prefer `.git/` Over `Cargo.toml`?

**Problem**: Cargo workspaces have multiple `Cargo.toml` files.

**Example** (TalkOS repo structure):
```
/home/user/dev/talkos/
├── .git/                    ← True repo root
├── Cargo.toml               ← Workspace manifest
├── talkos-core/
│   └── Cargo.toml           ← Workspace member (not root!)
└── talkos-shell/
    └── Cargo.toml           ← Workspace member (not root!)
```

**Original logic** (stopped at first `Cargo.toml`):
```
Start: /home/user/dev/talkos/talkos-core/src
  ↓
Walk up to: /home/user/dev/talkos/talkos-core
  ↓
Find: Cargo.toml ✅ STOP HERE
  ↓
Return: /home/user/dev/talkos/talkos-core  ❌ Wrong!
```

**Fixed logic** (prefer `.git/`):
```
Start: /home/user/dev/talkos/talkos-core/src
  ↓
Walk up to: /home/user/dev/talkos/talkos-core (remember Cargo.toml as fallback)
  ↓
Walk up to: /home/user/dev/talkos (find .git/ ✅ STOP HERE)
  ↓
Return: /home/user/dev/talkos  ✅ Correct!
```

### Why Cache in `Mutex<Option<PathBuf>>` Instead of `OnceLock<PathBuf>`?

**Originally used `OnceLock`**, but switched to `Mutex<Option<PathBuf>>` for test resetability.

**Problem with `OnceLock`**:
```rust
static REPO_ROOT: OnceLock<PathBuf> = OnceLock::new();

#[cfg(test)]
pub fn reset_repo_root_cache() {
    REPO_ROOT.take();  // ✅ Works in tests
}
```

But if tests run in parallel, cache pollution can occur. `Mutex<Option<PathBuf>>` allows explicit clearing:

```rust
static REPO_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub fn reset_repo_root_cache() {
    let mut cache = REPO_ROOT.lock().unwrap();
    *cache = None;  // ✅ Thread-safe reset
}
```

**Trade-off**: Slightly more overhead (mutex lock on every call), but negligible since `repo_root()` is not called in hot loops.

---

## Future Evolution

### M3: Scope Filtering (ST-0603)

**Use case**: User specifies `path:src/core/tts` in search query.

**Current design supports**:
```rust
// Validate user-provided path prefix
let safe_prefix = resolve_repo_path(None, user_path_input)?;
// Filter search results
results.retain(|r| r.path.starts_with(&safe_prefix));
```

**Security**: `resolve_repo_path()` rejects `path:../../../etc` attempts.

### M5: Logs/History Indexing (ST-0801, ST-0802)

**Use case**: Index TalkOS runtime logs, build logs.

**Anticipated design**:
```rust
let log_sources = vec![
    repo_root().join("logs/talkos-shell.log"),
    repo_root().join("logs/build.log"),
];
for log_file in log_sources {
    if log_file.exists() {
        index_log(log_file)?;
    }
}
```

**Benefit**: `TALKOS_REPO_ROOT` enables isolated log indexing in tests.

### M7: Safe Execution (ST-1003)

**Use case**: Execute safe commands like `cargo build`, `cargo test`.

**Security boundary**:
```rust
// User requests: "open resolve_repo_path"
let search_results = semantic_search("resolve_repo_path")?;
let best_match = search_results[0];

// Safe open: path validated by resolve_repo_path
let abs_path = resolve_repo_path(best_match.workspace, &best_match.path)?;
open_in_editor(&abs_path)?;
```

**Protection**: Cannot open files outside repo (e.g., `/etc/passwd`).

### OS Evolution: Repo Root → Knowledge Root

**Long-term vision**: TalkOS becomes an OS with virtual filesystems.

**API stays stable**:
```rust
// Today: repo_root() returns /home/user/dev/talkos
// Future: knowledge_root() returns /talkos (mount point)
//         or virtual FS handle
```

**Implementation changes behind the scenes**:
- Walk-up logic replaced with mount point discovery
- `resolve_repo_path()` becomes `resolve_knowledge_path()`
- Security validation remains identical

**Callers unaffected**: `repo_root().join("models/piper/piper")` still works.

---

## Common Pitfalls

### Pitfall 1: Forgetting to Use `repo_root()` for New Paths

**Symptom**: New feature works from repo root, breaks from subdirectories.

**Bad**:
```rust
let config_file = "config/settings.toml";  // ❌ CWD-dependent
```

**Good**:
```rust
let config_file = repo_root().join("config/settings.toml");  // ✅ Always works
```

**Detection**: Integration test from subdirectory will fail.

### Pitfall 2: Mixing Relative and Absolute Paths

**Symptom**: `resolve_repo_path()` panics or returns `Err(AbsolutePath)`.

**Bad**:
```rust
// SearchResult with absolute path
let result = SearchResult {
    path: "/home/user/dev/talkos/src/lib.rs",  // ❌ Absolute
    workspace: None,
};
resolve_repo_path(result.workspace, &result.path)?;  // Err(AbsolutePath)
```

**Good**:
```rust
// SearchResult with repo-relative path
let result = SearchResult {
    path: "talkos-core/src/lib.rs",  // ✅ Relative
    workspace: Some("talkos-core"),
};
resolve_repo_path(result.workspace.as_deref(), &result.path)?;  // Ok
```

**Contract**: Search results, index entries, and IPC messages store **repo-relative** paths. Only convert to absolute at user-facing boundaries (shell output, file I/O).

### Pitfall 3: Hardcoding Platform Separators

**Symptom**: Works on Unix, breaks on Windows.

**Bad**:
```rust
let path = format!("{}/models/piper/piper", repo_root().display());  // ❌ Unix-only
```

**Good**:
```rust
let path = repo_root().join("models").join("piper").join("piper");  // ✅ Cross-platform
```

**Why**: `PathBuf::join()` uses platform-appropriate separators (`/` on Unix, `\` on Windows).

---

## References

- **ST-0595**: Add repo-root path module (M3 dependency)
- **ST-0595B**: Fix TTS/STT model path resolution
- **ST-0590**: Smart Terminal acceptance (uses `resolve_repo_path` for actions)
- **M3 ST-0603**: Path prefix scoping (future consumer of `resolve_repo_path`)
- **M7 ST-1003**: Safe execution (future consumer of path security boundary)

---

## Changelog

**Version 1.0** (2026-01-04):
- Initial documentation for ST-0595 + ST-0595B implementation
- Covers `repo_root()`, `find_repo_root()`, `resolve_repo_path()`
- Includes testing strategy, design rationale, and future evolution

---

**Questions or issues?** File a GitHub issue or check the unit tests in `talkos-core/src/core/fs/repo_root.rs` for executable examples.
