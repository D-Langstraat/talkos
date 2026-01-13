# ST-0801 Implementation Plan: Log Sources + Ingest Format
**M5 implementation order (LOCKED):** ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890

**Status**: Planning
**Milestone**: M5 - Expand Sources: Logs + History
**Size**: M
**Dependencies**: ST-0102, ST-0601

---

## 🎯 Overview

**Goal**: Lock the contract for treating logs + history as first-class "documents" in TalkOS: what gets ingested first, where it lives, how it's discovered/rotated, how it's chunked into evidence-grade units, and which metadata is required (especially timestamps) so later time scoping is deterministic.

**DoD**: A written spec exists (this document) that defines:
- Initial sources (runtime logs, build logs, history)
- On-disk locations + discovery rules + rotation rules + scan limits
- Chunk boundaries that produce self-contained troubleshooting units
- Live-log safety rules (never index partial trailing writes)
- Required metadata for each chunk (including `time_start_utc_ms`/`time_end_utc_ms`)
- Deterministic identity (how log/history chunks get stable IDs)

**Quick Test**: Take 1 real log file (runtime or build), manually mark chunk boundaries, and confirm each chunk reads as a standalone "here's what happened" unit.

---

## 🎨 Spec Refinements (Applied)

This spec incorporates critical design improvements for determinism and robustness:

1. **Conditional tail guard**: Apply 1 KB guard only if `mtime <= 2s` (prevents permanent tail loss)
2. **Deterministic file ordering**: Always sort by `mtime_ns DESC`, then `path ASC` (no mixed rules)
3. **Per-subtype discovery limits**: Runtime and build get separate 100-file / 100-MB caps (no starvation)
4. **Build log chunk trailing lines**: Include up to 5 lines after blank line (captures "For more information about this error, try `rustc --explain E0425`.")
5. **Timestamp alignment**: Runtime line/filename timestamps are LOCAL time; build header timestamps are explicit UTC; history timestamps are epoch UTC ms; all stored evidence times are UTC epoch ms in time_start_utc_ms/time_end_utc_ms.
6. **Shallow walk (MVP)**: One-level scan, not recursive (matches implementation)
7. **Standardized history field**: Use `timestamp_utc_ms` (not `timestamp_ms`) in JSONL
8. **Timestamp extraction priority**: Runtime: line -> filename -> mtime; Build: header -> filename -> mtime; History: timestamp_utc_ms only (skip missing).
9. **Chunker version bump rule**: Any heuristic change MUST bump version
10. **Line numbers for logs**: Set to `0/0` (byte offsets are source of truth)
11. **No lock checks**: Rely on conditional tail guard instead of advisory locks
12. **No sliding windows**: Use time-window chunks (30s) or fixed blocks (200 lines)
13. **Byte offsets stored**: Added `byte_start`/`byte_end` columns for evidence display
14. **Context limits**: Max 10 KB or 500 lines per chunk, adjacent errors kept separate
15. **Workspace locked**: `workspace = "global"` for all logs/history (global evidence, not per-crate)

---

## 🚨 Critical Design Decisions (Locked)

### **Path Resolution Pattern**
```rust
// ✅ CORRECT: Use repo_root() for CWD-independent path resolution
let runtime_logs = repo_root().join(".talkos/logs/runtime");
let build_logs = repo_root().join(".talkos/logs/build");
let history_file = repo_root().join(".talkos/history/shell.jsonl");

// ❌ WRONG: CWD-dependent (breaks from subdirectories)
let log_dir = PathBuf::from(".talkos/logs");
```

**Why this matters**: Same benefits as [repo-root-resolution.md](docs/test/repo-root-resolution.md):
- Works from any launch directory
- Deterministic paths regardless of CWD
- Test isolation via `TALKOS_REPO_ROOT` env override
- Security boundary (logs can't escape repo root)

### **Event Time vs Index Time**
```rust
// ⚠️ CRITICAL DISTINCTION:
updated_at_ms       // When we indexed the chunk (indexer metadata)
time_start_utc_ms   // When the log event actually occurred (domain metadata)
time_end_utc_ms     // When the log event/block ended (domain metadata)
```

**Why this matters**: User's `since:today` filter should mean "events from today", NOT "indexed today". Time scoping filters on event time (`time_start_utc_ms` / `time_end_utc_ms`), not index time.

### **Chunk Identity Stability**
```rust
// ✅ CORRECT: Byte offsets (stable across re-chunking)
chunk_id = blake3(source | subtype | path | byte_start | byte_end | chunker_version)

// ❌ WRONG: Line numbers (fragile if chunking logic changes)
chunk_id = blake3(source | subtype | path | line_start | line_end | chunker_version)
```

**Why byte offsets**: Re-parsing with different heuristics won't change IDs for identical byte ranges. Line numbers can shift if chunking rules change.

### **Byte Range Semantics (LOCKED)**

**Critical consistency rule**: Byte ranges use **[start, end)** convention (inclusive start, exclusive end).

```rust
// Evidence span is: file_bytes[byte_start as usize .. byte_end as usize]
// This is Rust slice notation: inclusive start, exclusive end
```

**Trailing newline handling (LOCKED)**:
- If a chunk ends exactly on a line boundary and that newline byte (`\n`) exists **in the safe region**, **include it** in the byte range
- Set `byte_end` to one past the newline byte position
- **CRITICAL**: Only include `\n` if it falls before `safe_end` (tail guard boundary); never fabricate or point past safe_end
- If safe_end cuts before a newline (tail guard trimmed), byte_end = position before the incomplete line
- This keeps evidence replay predictable and chunk IDs stable
- Applies to both logs and history (unified rule)

**Example**:
```
File bytes:  "line1\nline2\n"
              01234567891011

Chunk for "line1\n":
  byte_start = 0
  byte_end = 6 (one past the \n at position 5)
  slice: file_bytes[0..6] == "line1\n"
```

**Why this matters**: Prevents off-by-one errors in chunk ID generation and evidence display. Same byte range → same chunk ID → deterministic deduplication.

---

## 📁 Canonical Storage Layout

### **Directory Structure**

Repo truth (LOCKED today): TalkOS does **not** write `.talkos/logs/runtime/` or `.talkos/logs/build/` yet. This directory layout + file patterns are the **M5 capture contract** to be implemented in ST-0801.5 (then indexed in ST-0802).

```
repo_root()/
├── .talkos/
│   ├── logs/
│   │   ├── runtime/           # TalkOS shell/core runtime logs
│   │   │   ├── session_2026-01-06_14-30-45_12345.log
│   │   │   ├── session_2026-01-06_10-15-22_12340.log
│   │   │   └── session_2026-01-05_16-42-33_12301.log
│   │   └── build/             # Captured cargo/rustc outputs
│   │       ├── build_2026-01-06_14-30-45_12345.log
│   │       ├── build_2026-01-06_10-15-22_12340.log
│   │       └── build_2026-01-05_16-42-33_12301.log
│   └── history/
│       └── shell.jsonl        # TalkOS-managed history events (append-only)
```

### **Why `.talkos/` Prefix**
1. **Gitignore by default**: `.talkos/` in `.gitignore` keeps logs out of version control
2. **Separation of concerns**: User workspace vs. TalkOS internals
3. **Consistency**: Matches TalkOS data directory pattern
4. **Prevents pollution**: Keeps `repo_root()/logs/` available for user's own logs

### **Access Pattern**
```rust
use talkos_core::core::fs::repo_root::repo_root;

// Log discovery (ST-0802)
let log_base = repo_root().join(".talkos/logs");
let runtime_logs = log_base.join("runtime");
let build_logs = log_base.join("build");

// History loading (ST-0803)
let history_file = repo_root().join(".talkos/history/shell.jsonl");
```

---

## 📋 Initial Sources (M5 MVP)

### **1. Runtime Logs** (`SearchSource::Logs`, subtype: "runtime")
- **Location**: `.talkos/logs/runtime/`
- **Content**: TalkOS shell/core logs (sessions, errors, debug output)
- **Format (LOCKED; current emitters)**: `[YYYY-MM-DD HH:MM:SS][LEVEL] message`
  - Note: shell console logger prints two spaces after `[INFO]` and `[WARN]` today; treat whitespace as non-semantic in parsing.
- **Naming (LOCKED)**: `session_<YYYY-MM-DD_HH-MM-SS>_<pid>.log`
- **Example**:
  ```
  [2026-01-06 14:30:45][INFO]  shell_start
  [2026-01-06 14:30:50][ERROR] Failed to connect to vectorizer: Connection refused
  [2026-01-06 14:30:55][INFO]  retrying connection
  ```

### **2. Build Logs** (`SearchSource::Logs`, subtype: "build")
- **Location**: `.talkos/logs/build/`
- **Content**: Captured cargo/rustc outputs (errors, warnings, backtraces)
- **Format**: Plain text cargo output
- **Naming (LOCKED)**: `build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log`
- **Creation (LOCKED)**: Only created when TalkOS actually spawns a build/tool process (skill-level capture).
- **Example**:
  ```
  error[E0425]: cannot find value `foo` in this scope
   --> src/main.rs:42:5
    |
  42 |     foo();
    |     ^^^ not found in this scope
  ```

### **3. Shell History** (`SearchSource::History`)
- **Location**: `.talkos/history/shell.jsonl`
- **Content**: Command events (command, timestamp, optional output snippet)
- **Format**: JSONL (one JSON object per line)
- **Example**:
  ```jsonl
  {"timestamp_utc_ms": 1735826400000, "command": "cargo build", "output_snippet": "Compiling talkos-core"}
  {"timestamp_utc_ms": 1735826410000, "command": "cargo test", "output_snippet": null}
  ```
- **Field naming**: Use `timestamp_utc_ms` (milliseconds since Unix epoch, UTC)

---

## 🔍 Discovery Rules

### **Log File Discovery (ST-0802)**

**For `.talkos/logs/runtime/` and `.talkos/logs/build/`:**
1. **Walk strategy (MVP)**: Shallow scan (one level, non-recursive)
   - Later enhancement: Optional recursive scan for subdirectories
2. **File extensions**: `.log`, `.txt`, or no extension (configurable)
3. **Rotation detection**: Numeric suffixes supported
   - `build.log.1`, `build.log.2` (oldest has highest number)
4. **Ordering (LOCKED - deterministic)**: Always sort by `mtime_ns DESC`, then `path ASC`
   - No mixed rules: consistent ordering across all filesystems
   - Filename patterns are irrelevant to ordering (mtime is authoritative)

**Scan Horizon (Configurable Limits):**
```rust
pub struct LogDiscoveryConfig {
    pub max_files_per_source: usize,    // Default: 100
    pub max_total_bytes_per_source: u64, // Default: 100 MB
    pub max_age_days: u32,               // Default: 30
    pub max_file_size_bytes: u64,        // Default: 10 MB
}
```

**Skip Rules:**
- Individual file larger than 10 MB (too big to chunk efficiently)
- File older than 30 days from mtime (stale)
- Files with unreadable permissions
- Binary files (UTF-8 validation check fails)
- **Live-log safety**: Never ingest bytes after `safe_end`; `safe_end` is derived from newline completeness + tail guard (1 KB). No need for lock checks—tail guard handles active writes.

**Discovery Algorithm (LOCKED: PER-SUBTYPE LIMITS):**
```rust
pub fn discover_logs(config: &LogDiscoveryConfig) -> Result<DiscoveredLogs, DiscoveryError> {
    // CRITICAL: Discover and limit SEPARATELY for each subtype
    // This prevents "runtime starves build" under caps

    let runtime_files = discover_subtype(
        &repo_root().join(".talkos/logs/runtime"),
        "runtime",
        config
    )?;

    let build_files = discover_subtype(
        &repo_root().join(".talkos/logs/build"),
        "build",
        config
    )?;

    Ok(DiscoveredLogs {
        runtime: runtime_files,
        build: build_files,
    })
}

fn discover_subtype(
    source_dir: &Path,
    subtype: &str,
    config: &LogDiscoveryConfig
) -> Result<Vec<LogFile>, DiscoveryError> {
    if !source_dir.exists() {
        return Ok(Vec::new());  // Not an error, just no logs yet
    }

    let mut discovered = Vec::new();

    for entry in fs::read_dir(source_dir)? {
        let path = entry?.path();

        // Skip directories (shallow walk only)
        if path.is_dir() {
            continue;
        }

        // Apply skip rules
        let metadata = fs::metadata(&path)?;
        if should_skip(&path, &metadata, config) {
            continue;
        }

        // Extract or infer timestamp
        let timestamp = extract_timestamp_from_filename(&path)
            .or_else(|| extract_timestamp_from_mtime(&metadata));

        discovered.push(LogFile {
            path,
            size_bytes: metadata.len(),
            mtime_ns: /* mtime in ns */,
            estimated_timestamp: timestamp,
            subtype: subtype.to_string(),
        });
    }

    // CRITICAL: Deterministic ordering (prevents filesystem-dependent nondeterminism)
    // Sort by mtime DESC (newest first), then path ASC (lexicographic tie-breaker)
    discovered.sort_by(|a, b| {
        b.mtime_ns.cmp(&a.mtime_ns)  // Newest first
            .then_with(|| a.path.cmp(&b.path))  // Stable tie-breaker
    });

    // Apply limits PER SUBTYPE (100 files, 100 MB per subtype)
    apply_limits(discovered, config)
}

pub struct DiscoveredLogs {
    pub runtime: Vec<LogFile>,  // Up to 100 files, 100 MB
    pub build: Vec<LogFile>,    // Up to 100 files, 100 MB (separate limit)
}
```

**Why per-subtype limits:**
- Prevents one log type from starving the other under caps
- Runtime and build logs have independent 100-file / 100-MB limits
- More predictable behavior: each source gets fair share

### **History Discovery (ST-0803)**

**For `.talkos/history/shell.jsonl`:**
- Single append-only file (no rotation for MVP)
- If file doesn't exist: return empty history (not an error)
- File format validation: Each line must be valid JSON
- Ordering: Preserved from file (chronological, oldest first)
- Scan limit: Read entire file for MVP (future: tail last N MB)

---

## 🧩 Chunk Boundaries (Self-Contained Units)

### **Build Logs: Error Blocks**

**Goal**: One rustc/cargo error + context → one chunk

**Heuristic (LOCKED):**
1. **Start boundary**: Line matching `error[E####]:` or `error: ` (case-sensitive)
2. **Context inclusion**: Include up to 5 lines before error (for context)
3. **End boundary**:
   - Find first blank line after error
   - **THEN** include up to 5 trailing non-error lines (e.g., "For more information about this error, try `rustc --explain E0425`.")
   - **STOP** if next error marker appears (don't merge adjacent errors)
   - Respect max bytes/lines caps (10 KB / 500 lines)
4. **Backtrace handling**: If `stack backtrace:` appears, include until blank line

**Example chunk:**
```
   Compiling talkos-core v0.1.0 (/home/user/dev/talkos/talkos-core)
error[E0425]: cannot find value `foo` in this scope
 --> src/main.rs:42:5
  |
42 |     foo();
  |     ^^^ not found in this scope

For more information about this error, try `rustc --explain E0425`.
```

**Context line limits:**
- Never exceed max chunk size (10 KB bytes or 500 lines, whichever comes first)
- If multiple errors are adjacent (within 5 lines): Prefer one block per error marker (don't merge)
- Context lines counted towards chunk byte range (for deterministic IDs)

**Chunk metadata:**
- `time_start_utc_ms`: Prefer build header `Build started: [YYYY-MM-DD HH:MM:SS] UTC`; else filename timestamp (local → UTC ms); else file mtime
- `time_end_utc_ms`: Same as start (error is instantaneous)
- `symbol_kind`: None (not code)
- `symbol_name`: None
- `module_path`: None
- `source_subtype`: "build"

### **Runtime Logs: Error Blocks or Session Windows**

**Primary strategy (error-driven):**
1. **Start boundary**: Line matching `ERROR:`, `PANIC:`, `FATAL:`, or `thread '.*' panicked`
2. **Context inclusion**: Include up to 10 lines before error
3. **End boundary**: Next blank line OR next error line OR EOF

**Fallback strategy (time windows - DETERMINISTIC):**
- If no errors detected: Use **30-second time windows** (all lines with timestamps in `[T, T+30s)`)
- Non-overlapping: Each timestamp appears in exactly one chunk
- If no timestamps exist: Use **fixed 200-line blocks** with NO overlap (deterministic byte ranges)
- **Why no sliding windows**: Overlapping windows create ambiguous chunk IDs (same bytes in multiple chunks)

**Chunk metadata:**
- `time_start_utc_ms`: Parsed from first runtime line timestamp (local → UTC ms)
- `time_end_utc_ms`: Parsed from last runtime line timestamp (local → UTC ms; or same as start if single line)
- `source_subtype`: "runtime"

### **History Events: One Event = One Chunk**

**JSONL structure:**
```json
{
  "timestamp_utc_ms": 1735826400000,
  "command": "cargo build",
  "output_snippet": "Compiling talkos-core v0.1.0"
}
```

**Chunking:**
- One JSON object → one chunk
- No overlapping, no merging
- Malformed lines: Log warning and skip (don't break entire file)

**Chunk metadata:**
- `time_start_utc_ms`: `timestamp_utc_ms` from JSON (already epoch UTC ms; store directly)
- `time_end_utc_ms`: Same as start (command is instantaneous)
- `text` (LOCKED): Normalized, newline-safe 3-line block (do not store raw JSON):
  - `ts_utc_ms=<timestamp_utc_ms>`
  - `cmd=<command_sanitized>`
  - `out=<output_snippet_sanitized_or_empty>`
- `source_subtype`: "history"

---

## 🛡️ Live-Log Safety Rules

### **Problem**
Logs are actively written while indexing. Indexing must not capture incomplete writes.

### **Solution: Safe End Boundary**

```
Log file: session.log (actively written)
Content:
  [2026-01-06 10:00:00][INFO]  Starting shell
  [2026-01-06 10:00:05][ERROR] Failed to connect
  [2026-01-06 10:00:10][INFO]  Retrying<cursor>  ← cursor here (no newline yet)

Safe end = after "Failed to connect\n"
Unsafe = "Retrying<cursor>" (incomplete line, skip)
```

### **Safe-End Rules (LOCKED - Applies to Logs and History)**

**Critical consistency requirement**: The same safe-end logic MUST be used for both logs and history.

**Rule: is_recent == true (file modified within 2 seconds)**
- If no newline exists: `safe_end = 0` (index nothing; wait for complete line)
- If newline exists: `safe_end = last_newline_pos + 1` (exclude tail guard region)

**Rule: is_recent == false (stable file)**
- If no newline exists: `safe_end = buffer.len()` (index entire buffer; treat as complete)
- If newline exists: `safe_end = last_newline_pos + 1` (index up to last newline)

**Why this matters**:
- Stable single-line files without trailing newline (e.g., small build logs, single-command history) MUST be indexable
- Recent files without newline are incomplete writes; skip until next pass
- Prevents blocking validation on "no trailing newline" edge cases

### **Implementation (Conditional Tail Guard)**
```rust
/// Find safe end byte (last newline, with conditional tail guard)
fn find_safe_end_byte(content: &[u8], file_path: &Path) -> io::Result<usize> {
    const TAIL_GUARD_SIZE: usize = 1024;  // Last 1 KB considered unsafe for active files
    const ACTIVE_WRITE_THRESHOLD_SECS: i64 = 2;  // File modified within 2 seconds = active

    let metadata = fs::metadata(file_path)?;
    let mtime = metadata.modified()?;
    let now = SystemTime::now();
    let age_secs = now.duration_since(mtime)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(i64::MAX);  // If mtime is in future, treat as old

    let apply_tail_guard = age_secs <= ACTIVE_WRITE_THRESHOLD_SECS;

    if content.len() == 0 {
        return Ok(0);
    }

    // Find last newline position
    let last_newline_pos = content.iter().rposition(|&b| b == b'\n');

    if !apply_tail_guard {
        // File is stable (not recently modified)
        return Ok(last_newline_pos
            .map(|pos| pos + 1)         // Newline exists: include it
            .unwrap_or(content.len())); // No newline: index entire buffer (complete file)
    }

    // File is actively written (mtime within 2 seconds), apply tail guard
    if content.len() <= TAIL_GUARD_SIZE {
        // File smaller than guard size, find last newline in entire file
        return Ok(last_newline_pos
            .map(|pos| pos + 1)
            .unwrap_or(0));
    }

    // File larger than guard size, find last newline before tail guard
    let safe_region_end = content.len() - TAIL_GUARD_SIZE;
    Ok(content[..safe_region_end].iter().rposition(|&b| b == b'\n')
        .map(|pos| pos + 1)
        .unwrap_or(0))
}

/// Chunk only complete (newline-terminated) content
pub fn chunk_log_safe(file_path: &Path) -> Result<Vec<Chunk>, ChunkError> {
    let content = fs::read(file_path)?;
    let safe_end = find_safe_end_byte(&content, file_path)?;

    if safe_end == 0 {
        // No complete lines yet
        return Ok(Vec::new());
    }

    // Chunk only the safe region
    let safe_content = &content[..safe_end];
    chunk_log_content(safe_content, file_path)
}
```

**Tail guard rule (deterministic):**
- **If `now - mtime <= 2s`**: Apply tail guard (1 KB), find last newline before guard
- **Else**: No guard, find last newline in entire file (index stable tail)

**Why this works**: Active writes are caught by the 2-second window, stable files are fully indexed (no permanent tail loss).

---

## 📊 Required Metadata (Schema v4)

### **New Chunk Fields**

**Schema migration (v3 → v4):**
```sql
-- Add temporal metadata for logs/history
ALTER TABLE chunks ADD COLUMN time_start_utc_ms INTEGER NULL;
ALTER TABLE chunks ADD COLUMN time_end_utc_ms INTEGER NULL;
ALTER TABLE chunks ADD COLUMN source_subtype TEXT NULL;

-- Add byte offset storage for evidence display and reindex validation
ALTER TABLE chunks ADD COLUMN byte_start INTEGER NULL;
ALTER TABLE chunks ADD COLUMN byte_end INTEGER NULL;

-- Update version metadata
UPDATE meta SET value = '4' WHERE key = 'schema_version';
PRAGMA user_version = 4;
```

**Why store byte offsets:**
1. **Evidence display**: "Show me exactly what bytes/lines this came from"
2. **Deterministic reindex validation**: Verify same byte range → same chunk
3. **Future UX**: "Open log at position" capability
4. **Debugging**: Inspect chunk boundaries without re-parsing

### **Chunk Struct Update**
```rust
pub struct Chunk {
    // Existing fields (v3)
    pub id: String,
    pub source: SearchSource,
    pub workspace: String,
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
    pub updated_at_ms: u64,
    pub symbol_kind: Option<String>,
    pub symbol_name: Option<String>,
    pub module_path: Option<String>,

    // New fields (v4)
    pub time_start_utc_ms: Option<i64>,  // Event start time (required for logs/history)
    pub time_end_utc_ms: Option<i64>,    // Event end time (required for logs/history)
    pub source_subtype: Option<String>,  // "runtime"|"build"|"history" (optional)
    pub byte_start: Option<i64>,         // Byte offset start (i64 for SQLite INTEGER binding)
    pub byte_end: Option<i64>,           // Byte offset end (i64 for SQLite INTEGER binding)
}
```

### **Population Rules**

**For logs/history:**
```rust
chunk.time_start_utc_ms = Some(parsed_event_start);
chunk.time_end_utc_ms = Some(parsed_event_end);
chunk.source_subtype = Some("runtime");  // or "build" or "history"
chunk.byte_start = Some(byte_offset_start);
chunk.byte_end = Some(byte_offset_end);

// Workspace for logs/history (LOCKED DECISION):
// ALWAYS "global" (logs/history are global evidence, not workspace-specific)
chunk.workspace = "global".to_string();

// Line numbers for logs/history (LOCKED DECISION):
// Set to 0/0 (byte offsets are source of truth, no computation needed)
chunk.start_line = 0;  // Always 0 for logs/history
chunk.end_line = 0;    // Always 0 for logs/history
```

**For code/docs (unchanged):**
```rust
chunk.time_start_utc_ms = None;  // No temporal meaning
chunk.time_end_utc_ms = None;
chunk.source_subtype = None;
chunk.byte_start = None;  // Line-based chunks don't need byte offsets
chunk.byte_end = None;
chunk.start_line = computed_line;  // Code/docs use line numbers
chunk.end_line = computed_line;
```

**Line number handling for logs/history (LOCKED DECISION):**
- **ALWAYS** set `start_line = 0`, `end_line = 0` for all log/history chunks
- **Why**: Byte offsets (`byte_start`, `byte_end`) are the source of truth for logs
- **No computation**: Do NOT count newlines to derive line numbers
- **Benefit**: Simplifies chunking, byte offsets provide exact positioning

**Timestamp fallback (LOCKED DECISION):**
```rust
// If no parseable timestamps in a runtime/build log chunk, use file mtime:
if chunk.time_start_utc_ms.is_none() {
    let file_mtime_ms = extract_timestamp_from_mtime(&metadata).unwrap_or(0);
    chunk.time_start_utc_ms = Some(file_mtime_ms);
    chunk.time_end_utc_ms = Some(file_mtime_ms);
    // NOTE: No confidence field in MVP (all chunks have timestamps, quality varies)
}
```

**Why this matters**: Prevents NULL time surprises in ST-0804 time filtering. All stored Logs/History chunks MUST have non-NULL event times; History enforces this by skipping events missing `timestamp_utc_ms` (no mtime fallback).

### **Timestamp Semantics (LOCKED)**

### Timestamp extraction priority (LOCKED)

All stored evidence times are **UTC epoch ms** (`time_start_utc_ms`, `time_end_utc_ms`).

**Runtime logs (source_subtype=runtime)**
1. Parse per-line `[YYYY-MM-DD HH:MM:SS]` timestamps from chunk text (**LOCAL time**) -> convert to UTC ms.
   - Chunk start = first parsed timestamp in chunk; end = last parsed timestamp in chunk.
2. If none found in chunk: parse timestamp from filename (**LOCAL time**, lexicographically sortable) -> convert to UTC ms.
   - Use same value for start/end.
3. If filename parse fails: use file `mtime` (UTC ms) as final fallback.
   - Use same value for start/end.

**Build logs (source_subtype=build)**
1. Parse `Build started: [YYYY-MM-DD HH:MM:SS] UTC` header -> UTC ms.
   - Use same value for start/end unless per-line timestamps exist.
2. If header missing: parse timestamp from filename (**LOCAL time**) -> convert to UTC ms.
3. If filename parse fails: use file `mtime` (UTC ms) as final fallback.

**History (source=history)**
1. Use `timestamp_utc_ms` from each JSONL record (already UTC ms).
   - For multi-record chunks: start = first record ts; end = last record ts.
2. If a record is missing `timestamp_utc_ms`: skip that record (do not fallback to filename/mtime).

**Deterministic DST rule (LOCAL -> UTC conversion)**
- If LOCAL conversion is ambiguous (DST fall-back), choose the earliest valid instant.
- If LOCAL conversion is nonexistent (DST spring-forward gap), treat as unparseable and fall back to the next priority.

#### **Runtime line timestamp parse (local → UTC ms)**
```rust
// Example: "[2026-01-06 14:30:45][ERROR] example error message"
fn extract_timestamp_from_line(line: &str) -> Option<i64> {
    // Regex: \[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\]
    // LOCKED: Parse as LOCAL time (no timezone marker), then convert to UTC epoch ms
}
```

#### **Filename timestamp parse (local → UTC ms)**
```rust
// Example: "session_2026-01-06_14-30-45_12345.log"
fn extract_timestamp_from_filename(path: &Path) -> Option<i64> {
    // Regex: (\d{4}-\d{2}-\d{2}_\d{2}-\d{2}-\d{2})
    // LOCKED: Parse as LOCAL time (no timezone marker), then convert to UTC epoch ms
}
```

#### **Build header timestamp parse (explicit UTC)**
```rust
// Example header line (from ST-0801.5 capture):
// "Build started: [2026-01-06 14:30:45] UTC"
fn extract_timestamp_from_build_header(lines: &[&str]) -> Option<i64> {
    // Regex: ^Build started: \[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\] UTC$
    // LOCKED: Treat header timestamp as UTC, convert to UTC epoch ms
}
```

#### **File mtime (fallback, UTC ms)**
```rust
fn extract_timestamp_from_mtime(metadata: &Metadata) -> Option<i64> {
    metadata.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis() as i64
}
```

---

## 🔑 Deterministic Chunk Identity

### **Chunk ID Generation**

**Use byte offsets (NOT line numbers):**
```rust
pub fn generate_log_chunk_id(
    source: &SearchSource,
    source_subtype: &str,
    path: &str,
    byte_offset_start: u64,
    byte_offset_end: u64,
) -> String {
    let source_str = match source {
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
        _ => panic!("Invalid source for log chunk"),
    };

	    let input = format!(
	        "{}|{}|{}|{}|{}|logs_v1",
	        source_str,
	        source_subtype,
	        path,
	        byte_offset_start,
	        byte_offset_end
	    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())
}
```

**Why byte offsets:**
- Stable across re-chunking (same bytes → same ID)
- Independent of line number changes
- Robust to different chunking heuristics

**Append-only assumption:**
- Log files are typically **append-only** (new content added at end, old content unchanged)
- Rotation patterns prevent in-place overwrites (old logs get renamed/numbered)
- If a log file is overwritten in-place (rare), old evidence chunks become stale
- This is acceptable: rotation strategies (timestamp-based naming, `.log.1` suffixes) avoid this scenario

### **Chunker Version Bump Rule**

**Any change to chunk boundary heuristics, context line counts, caps, or timestamp parsing MUST bump `chunker_version`.**

Examples requiring version bump:
- Change error detection regex (e.g., add `FATAL:` pattern)
- Change context line count (e.g., 5 lines → 10 lines)
- Change time window size (e.g., 30s → 60s)
- Change max chunk size (e.g., 10 KB → 20 KB)
- Change timestamp parsing logic

**Why this matters**: Prevents "same file, different chunking, same version" confusion. Version changes force reindex of affected files.

### **Content Hash (DECISION: NOT IN MVP)**

**DO NOT implement content hash in M5.** This is deferred to M6.

```rust
// M5: NO content_hash field
// M6: May add: chunk.content_hash = Some(blake3::hash(chunk.text.as_bytes()).to_hex());
```

**Rationale**: MVP focuses on core indexing. Content hash adds complexity without blocking functionality.

### **Workspace Field (DECISION: ALWAYS "global" for logs/history)**

**DO implement workspace lock in M5.**

```rust
// M5: For logs/history chunks
chunk.workspace = "global".to_string();  // ALWAYS "global", not per-crate

// M5: For code/docs chunks (unchanged)
chunk.workspace = detect_workspace(&path);  // Crate-specific
```

**Rationale**: Logs and history are **global evidence** (runtime state, build outputs, shell commands) that don't belong to specific workspaces/crates. Always setting `workspace = "global"` eliminates ambiguity and ensures logs are searchable regardless of current workspace context.

---

## 🔧 Implementation Guide (for AI IDE assistant)

### **⚠️ CRITICAL: NO OPTIONS, NO CHOICES**

**This spec is FULLY LOCKED. All decisions are made. Implementer must:**
- ✅ Follow exact implementation choices (no "Option 1 vs Option 2")
- ✅ Use exact field names (`timestamp_utc_ms`, not `timestamp_ms`)
- ✅ Use exact constants (2s tail guard, 30s time windows, 5 trailing lines, etc.)
- ✅ Set line numbers to `0/0` for logs (no computation, no alternatives)
- ✅ Always use file mtime fallback (no NULL timestamps allowed)
- ✅ Implement conditional tail guard as specified (2-second threshold)
- ✅ Discover runtime/build separately (per-subtype limits, no starvation)
- ✅ Include trailing lines after blank line in build chunks (up to 5 lines)
- ✅ Interpret runtime timestamps as LOCAL time, then convert to UTC epoch ms for storage (do not treat "no TZ marker" as UTC)
- ✅ Set workspace to `"global"` for all logs/history (not per-crate)
- ❌ DO NOT add content hash (deferred to M6)
- ❌ DO NOT compute line numbers from byte offsets (use 0/0)
- ❌ DO NOT add confidence fields (deferred to M6)

**If spec says "LOCKED DECISION" or "ALWAYS" → it is mandatory, not optional.**

### **Mandatory Constants (Use These Exact Values)**

```rust
// Tail guard
const TAIL_GUARD_SIZE: usize = 1024;              // 1 KB
const ACTIVE_WRITE_THRESHOLD_SECS: i64 = 2;       // 2 seconds

// Chunk limits
const MAX_CHUNK_SIZE_BYTES: usize = 10_240;       // 10 KB
const MAX_CHUNK_SIZE_LINES: usize = 500;          // 500 lines

// Context lines
const BUILD_LOG_CONTEXT_LINES_BEFORE: usize = 5;  // Build errors (before)
const BUILD_LOG_TRAILING_LINES: usize = 5;        // Build errors (after blank line)
const RUNTIME_LOG_CONTEXT_LINES_BEFORE: usize = 10; // Runtime errors

// Time windows (fallback chunking)
const TIME_WINDOW_SECONDS: i64 = 30;              // 30-second windows
const FIXED_LINE_BLOCK_SIZE: usize = 200;         // 200-line blocks (no overlap)

// Discovery limits
const MAX_FILES_PER_SOURCE: usize = 100;          // 100 files
const MAX_TOTAL_BYTES_PER_SOURCE: u64 = 104_857_600; // 100 MB
const MAX_AGE_DAYS: u32 = 30;                     // 30 days
const MAX_FILE_SIZE_BYTES: u64 = 10_485_760;      // 10 MB

	// Chunker version
	const CHUNKER_VERSION_LOG: &str = "logs_v1";
	```

### **Phase Ordering**

1. **ST-0801 (This Spec)** — Define contracts (DONE via this document)
2. **ST-0801.5** — Implement log capture (shell sessions, build outputs)
3. **ST-0802** — Implement log indexing pipeline
4. **ST-0803** — Implement history indexing
5. **ST-0804** — Add time-range filtering to SearchScope
6. **ST-0890** — End-to-end acceptance test

### **Key Design Patterns**

**Always use `repo_root()` for paths:**
```rust
// ✅ CORRECT
let log_dir = repo_root().join(".talkos/logs/runtime");

// ❌ WRONG (CWD-dependent)
let log_dir = PathBuf::from(".talkos/logs/runtime");
```

**Distinguish event time from index time:**
```rust
// Event time (when it happened)
chunk.time_start_utc_ms = Some(extract_timestamp_from_line(line)); // runtime: local -> UTC ms (see locked rules)

// Index time (when we indexed it)
chunk.updated_at_ms = chrono::Utc::now().timestamp_millis() as u64;
```

**Use byte offsets for chunk identity:**
```rust
// ✅ CORRECT (stable)
let chunk_id = generate_log_chunk_id(source, subtype, path, byte_start, byte_end);

// ❌ WRONG (fragile)
let chunk_id = generate_chunk_id(source, workspace, path, line_start, line_end);
```

---

## ✅ Acceptance Criteria (ST-0801)

**This spec document satisfies the DoD when:**

1. ✅ **Initial sources defined**: runtime logs, build logs, history
2. ✅ **On-disk locations specified**: `.talkos/logs/{runtime,build}`, `.talkos/history/shell.jsonl`
3. ✅ **Discovery rules locked**: Shallow walk (MVP), file extensions, rotation patterns, scan limits
4. ✅ **Deterministic ordering**: Always sort by `mtime_ns DESC`, then `path ASC` (single consistent rule)
5. ✅ **Rotation rules documented**: Timestamp-based, numeric suffix, date-based directories
6. ✅ **Scan limits specified**: Max files (100), max bytes (100 MB), max age (30 days)
7. ✅ **Chunk boundaries defined**: Error blocks (build/runtime), time windows (fallback), JSON events (history)
8. ✅ **Deterministic fallback**: 30-second time windows OR 200-line fixed blocks (NO sliding windows)
9. ✅ **Context limits**: Max 10 KB or 500 lines per chunk, adjacent errors kept separate
10. ✅ **Live-log safety specified**: Conditional tail guard (1 KB if `mtime <= 2s`, else full file)
11. ✅ **Required metadata specified**: `time_start_utc_ms`, `time_end_utc_ms`, `source_subtype`, `byte_start`, `byte_end`
12. ✅ **Timestamp extraction priority (per subtype)**:
   - Runtime: line -> filename -> mtime
   - Build: header -> filename -> mtime
   - History: timestamp_utc_ms only (skip missing; no mtime fallback)
13. ✅ **Timestamp fallback defined**: Runtime/Build use file mtime if no parseable timestamps; History skips events missing timestamp_utc_ms (no mtime fallback)
14. ✅ **History field standardized**: Use `timestamp_utc_ms` in JSONL (not `timestamp_ms`)
15. ✅ **Line number handling**: Set to `0/0` for logs/history (byte offsets are source of truth)
16. ✅ **Chunker version bump rule**: Any heuristic change MUST bump version (prevents confusion)
17. ✅ **Deterministic identity specified**: Byte offsets + blake3 hash + `logs_v1` version
18. ✅ **Schema migration planned**: v3 → v4 with nullable time columns AND byte offset columns
19. ✅ **Append-only assumption documented**: Rotation patterns prevent in-place overwrites

**Quick Test (Manual Validation):**

Take 1 real build log with multiple errors:
1. Manually mark error block boundaries (start = error line, end = blank line)
2. Confirm each chunk is self-contained (error + context + explanation)
3. Verify timestamps are parseable via the locked rules (runtime line = local → UTC ms; build header = UTC; otherwise filename/mtime fallbacks)
4. Verify chunk IDs would be deterministic (same byte range → same ID)

---

## 📈 Success Metrics

- **Zero ambiguity**: All choices locked, no "Option A vs Option B" anywhere
- **Determinism**: Same log file → same chunks → same IDs every time
- **Completeness**: All decisions needed for ST-0802/ST-0803 are locked in this spec
- **Safety**: Live-log rules prevent incomplete writes from being indexed
- **Time accuracy**: Event timestamps accurately represent when events occurred (not when indexed)
- **Path robustness**: Uses `repo_root()` pattern from ST-0595 (CWD-independent)
- **Implementable**: AI assistant can execute without making judgment calls

---

## 🚀 Implementation Checklist (ST-0802/ST-0803)

**When implementing, verify every item:**

### **Schema (v3 → v4)**
- [ ] Added `time_start_utc_ms INTEGER NULL`
- [ ] Added `time_end_utc_ms INTEGER NULL`
- [ ] Added `source_subtype TEXT NULL`
- [ ] Added `byte_start INTEGER NULL`
- [ ] Added `byte_end INTEGER NULL`
- [ ] Updated `PRAGMA user_version = 4`
- [ ] Updated `meta.schema_version = '4'`

### **Chunk Population (Logs/History)**
- [ ] `start_line = 0` (ALWAYS, no computation)
- [ ] `end_line = 0` (ALWAYS, no computation)
- [ ] `workspace = "global"` (ALWAYS for logs/history, not per-crate)
- [ ] `byte_start = Some(byte_offset_start)` (required)
- [ ] `byte_end = Some(byte_offset_end)` (required)
- [ ] `time_start_utc_ms = Some(<utc_ms>)` (required, use mtime fallback if needed)
- [ ] `time_end_utc_ms = Some(<utc_ms>)` (required, use mtime fallback if needed)
- [ ] `source_subtype = Some("runtime"|"build"|"history")` (required)

### **Constants Used**
- [ ] `TAIL_GUARD_SIZE = 1024`
- [ ] `ACTIVE_WRITE_THRESHOLD_SECS = 2`
- [ ] `TIME_WINDOW_SECONDS = 30`
- [ ] `FIXED_LINE_BLOCK_SIZE = 200`
- [ ] `MAX_CHUNK_SIZE_BYTES = 10240`
- [ ] `CHUNKER_VERSION_LOG = "logs_v1"`

### **File Paths**
- [ ] Runtime logs: `repo_root().join(".talkos/logs/runtime")`
- [ ] Build logs: `repo_root().join(".talkos/logs/build")`
- [ ] History: `repo_root().join(".talkos/history/shell.jsonl")`

### **History JSONL**
- [ ] Field name: `timestamp_utc_ms` (NOT `timestamp_ms`)
- [ ] One JSON object per line
- [ ] Malformed lines skipped with warning (don't crash)

### **Tail Guard**
- [ ] Conditional: Apply 1KB guard only if `mtime <= 2s`
- [ ] Stable files: Index to last newline in entire file
- [ ] NO permanent tail loss

### **Discovery Per-Subtype**
- [ ] Discover runtime and build SEPARATELY (not combined)
- [ ] Apply limits PER SUBTYPE (100 files, 100 MB each)
- [ ] Return separate lists or annotated single list

### **Ordering**
- [ ] Sort by `mtime_ns DESC`, then `path ASC`
- [ ] NO mixed rules

### **Build Log Chunking**
- [ ] After blank line, include up to 5 trailing non-error lines
- [ ] Stop if next error marker appears
- [ ] Respect max chunk caps (10 KB / 500 lines)

### **Timestamp Extraction**
- [ ] Runtime: line timestamp (local → UTC ms) → filename timestamp (local → UTC ms) → file mtime
- [ ] Build: header timestamp (explicit UTC) → filename timestamp (local → UTC ms) → file mtime
- [ ] History: `timestamp_utc_ms` is already UTC ms; store `time_start_utc_ms == time_end_utc_ms == timestamp_utc_ms`
- [ ] NO NULL timestamps (fallback required)
- [ ] LOCKED: Runtime timestamps without timezone marker are LOCAL time (not UTC)

### **What NOT to Implement**
- [ ] NO content hash field (deferred to M6)
- [ ] NO confidence field (deferred to M6)
- [ ] NO line number computation from byte offsets (use 0/0)
- [ ] NO sliding windows (use time windows or fixed blocks)

---

## Next Steps

We implement in this order ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890

NOTE: ST-0804 can be smoke-tested immediately, but full end-to-end validation of `since:` requires timestamped chunks produced by ST-0802/0803.

1. **Hand this spec to AI assistant** — All decisions locked, zero judgment calls needed
2. **Implement ST-0801.1** — Add schema v4 evidence fields + migrations (time_*_utc_ms, source_subtype, byte_*)
3. **Implement ST-0801.5** — Add runtime session log capture (session_*.log) + deterministic filenames
4. **Implement ST-0804** — Add `since:` time scoping (shell parse + IPC + core filtering / SQL)
5. **Implement ST-0802** — Index logs (runtime + build): discovery + chunking + evidence timestamps
6. **Implement ST-0803** — Index history JSONL: chunking + evidence timestamps
7. **Run ST-0890** — End-to-end acceptance: "why did the build fail earlier?" works


**This spec is the authoritative, zero-ambiguity contract for M5 log/history indexing! 🎯**
