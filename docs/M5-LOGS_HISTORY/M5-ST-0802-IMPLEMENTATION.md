# ST-0802 — Index TalkOS Logs into Semantic Search Store
**M5 implementation order (LOCKED):** ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890


**Status**: Ready for Implementation
**Size**: M
**Dependencies**: ST-0801, ST-0801.1, ST-0801.5, ST-0804 (SearchScope time fields), ST-0206, ST-0301, ST-0601

**IMPORTANT**: ST-0804 runs before ST-0802 in the locked order and adds `min_time_utc_ms` + `max_time_utc_ms` fields to `SearchScope`. All ST-0802 code must compile against the extended struct (fields unused in ST-0802 logic, but must be present for forward compatibility).

---


## 📋 Execution Summary

Make logs searchable as a first-class source (`SearchSource::Logs`) so TalkOS can retrieve "what happened?" evidence without mixing logs into code/docs results when scoped.

ST-0802 wires log support end-to-end (SearchSource::Logs) across shell parsing → IPC → core candidate filtering, discovers log files using the ST-0801 standardized roots + rotation rules, then chunks logs into self-contained troubleshooting blocks using ST-0801 chunking rules (error-block boundaries, live-log 'don't index partial tail' safety, strict caps). Each log chunk is stored with timestamp metadata (and subtype) so retrieval can later be time-scoped and used as 'evidence.' Result: `logs:"panic"` returns only log chunks when scoped, code/docs behavior stays unchanged, and TalkOS can answer 'what happened?' using grounded log text instead of vague recall.

---

## 🎯 Definition of Done

**This story is complete when:**

1. ✅ **Logs are discovered, chunked, vectorized, and stored** in the existing semantic index store
2. ✅ **`logs:"panic"` scope returns ONLY log chunks** (via `SearchSource::Logs` end-to-end wiring)
3. ✅ **Log chunks include required schema v4 evidence metadata**:
   - `time_start_utc_ms` / `time_end_utc_ms` (event time, not index time)
   - `source_subtype` (`runtime|build`)
   - `byte_start` / `byte_end` (precise evidence + stable identity)
   - `workspace = "global"` (always, for all logs)
   - `start_line / end_line = 0 / 0` (byte offsets are source of truth)
4. ✅ **Live-log safety is enforced** (conditional tail guard when recently modified + safe-end at last newline)
5. ✅ **Discovery is deterministic** (mtime desc, path asc) and uses **per-subtype** scan caps/skip rules within the scan horizon
6. ✅ **No regressions to code/docs indexing behavior**

---

## 🔗 Dependencies

### **Completed Before ST-0802:**
- **ST-0801**: Core specification for log/history indexing (discovery, chunking, metadata)
- **ST-0801.1**: Schema migration to v4 (adds `time_start_utc_ms`, `time_end_utc_ms`, `source_subtype`, `byte_start`, `byte_end`)
- **Repo truth (LOCKED)**: Schema is v3 today; v4 evidence columns do not exist until ST-0801.1 is implemented. If the schema migration is not landed, ST-0802 is blocked.
- **ST-0801.5**: Log capture infrastructure (creates `.talkos/logs/runtime/` and `.talkos/logs/build/` files)
- **ST-0206**: Existing source filtering infrastructure (SearchSource enum, scope parsing)
- **ST-0301**: Semantic index store (chunks table, vectors table)
- **ST-0601**: Scoped search implementation (source filtering in core)

### **What ST-0802 Adds:**
- Reuse existing `SearchSource::Logs` from `talkos-core/src/interprocess_communication/messages.rs` (already present and canonical). Do not add or modify enum variants in ST-0802. All code must import `SearchSource` from that module (or its crate re-export).
- Shell scope parsing for `logs:"panic"`
- IPC field for log scope filter
- Core candidate filtering restricted to logs when scoped
- Log file discovery logic (runtime + build subtypes)
- Log chunking logic (error blocks, session blocks)
- Log ingestion with safe-read (tail guard, safe-end)
- Metadata population for log chunks (timestamps, byte offsets, subtype, workspace)

## 🔒 IPC Contract: Targeted Indexing (`/index logs`) (LOCKED)

Repo truth today: `SemanticIndexRequest` has no target/scope/sources and core indexes **everything** (calls `build_index(&repo_root)`).

ST-0802 introduces a staged, backward-compatible contract change:
- Add `target: Option<String>` to `SemanticIndexRequest`
- Semantics (LOCKED):
  - `target = None` → index all (current behavior)
  - `target = Some("logs")` → index logs only
- Shell (LOCKED):
  - Add `/index logs` command that sends `SemanticIndexRequest { target: Some("logs"), .. }`
- Core (LOCKED):
  - Dispatch on `target` and run a logs-only index pipeline when `Some("logs")`
- ST-0803 extends the same contract to `target = Some("history")` and `/index history`

---

## 🔑 Refinement Log

**Changes from initial spec:**

1. **CRITICAL FIX**: Corrected scope architecture to use existing `SearchScope` struct (ST-0601)
   - Original plan incorrectly proposed `scope: Option<SearchSource>` in SearchRequest
   - Reality: `SearchScope` already exists with `sources: Option<Vec<SearchSource>>`
   - Fix: Use `scope.sources = Some(vec![SearchSource::Logs])` for log filtering
   - Impact: Most wiring already exists, only need shell parsing for `logs:` prefix
2. **CRITICAL FIX**: Corrected chunk identity to use deterministic hash-based IDs (ST-0801)
   - Original plan incorrectly showed `id: 0 // Will be assigned by DB`
   - Reality: `chunk_id` is primary identity (blake3 hash of source|subtype|path|bytes|version)
   - Fix: Generate `chunk_id` deterministically, DB row IDs are incidental
   - Impact: Same byte range → same ID (stable across re-indexing, enables deduplication)
3. **Locked decision**: `workspace = "global"` for all logs (not per-crate)
4. **Locked decision**: `start_line / end_line = 0 / 0` for logs (byte offsets are source of truth)
5. **Clarified**: Per-subtype scan limits (runtime and build discovered separately)
6. **Clarified**: Deterministic ordering (mtime DESC, path ASC - no alternatives)
7. **Clarified**: Conditional tail guard (only when mtime <= threshold)
8. **Clarified**: Safe-end = last newline in safe region (never partial trailing writes)
9. **Clarified**: Error block chunking for build logs (deterministic fallback + strict caps)
10. **Clarified**: Session/error block chunking for runtime logs (deterministic fallback + strict caps)
11. **CRITICAL FIX**: Locked byte offset calculation approach (build line offset table from byte buffer)
12. **LOCKED**: Runtime error block definition includes continuation lines
    - Original rule only grouped consecutive lines containing [ERROR], missing stack/backtrace lines
    - Fix: Start at [ERROR]/[PANIC], include ALL subsequent non-timestamped lines until next timestamped line, blank line, next error marker, or EOF. Caps are enforced after boundary detection via deterministic truncation.
    - Continuation lines identified by absence of timestamp prefix (not by containing [ERROR])
13. **LOCKED**: Canonical chunker version string consistency
    - Use `CHUNKER_VERSION_LOG = "logs_v1"` consistently in deterministic chunk ID generation
    - Do **not** store `chunker_version` per chunk in the DB schema (no `chunker_version` column in v3/v4)
    - Any chunking heuristic change MUST bump `CHUNKER_VERSION_LOG` (forces re-indexing via new chunk IDs)
14. **SIMPLIFIED**: Removed "already indexed" skip rule from discovery
    - Original plan: Skip files if byte_start/byte_end match existing chunks in DB
    - Fix: Rely on deterministic chunk IDs + DB upsert (INSERT OR REPLACE / ON CONFLICT UPDATE)
    - Simpler and less bug-prone: DB handles deduplication automatically based on chunk_id (primary key)
    - No need to manually check byte ranges - same byte range → same chunk_id → automatic deduplication
15. **LOCKED**: Never drop oversize error blocks - truncate deterministically (byte cap, newline-safe). Do not split.
    - Original plan: Return None if chunk exceeds MAX_CHUNK_BYTES or MAX_CHUNK_LINES (drops chunk entirely)
    - Problem: Loses critical evidence (big rustc errors, full stack traces, backtraces)
    - Fix: Always truncate deterministically (prefer byte cap, newline-safe end). Do not split in M5.
    - Ensures error blocks are never lost, even if oversized
    - Deterministic truncation ensures stable chunk IDs across re-indexing
16. **LOCKED**: UTF-8 validation and binary file handling (Option A)
    - Original inconsistency: Discovery said "skip binary/non-UTF-8" but code used `from_utf8_lossy` (silently corrupts binary data)
    - Fix: Validate UTF-8 using `std::str::from_utf8(&buffer)` after safe-read, skip file if invalid
    - Skip with deterministic counter increment + debug log message
    - Never use `from_utf8_lossy` - would silently replace invalid sequences with replacement characters
    - All chunking functions use `from_utf8().expect()` since UTF-8 is validated at pipeline level
17. **LOCKED**: Source string must match DB convention
    - Original plan: Hardcoded "Logs" string in chunk metadata
    - Problem: If DB stores lowercase ("logs") but code uses "Logs", scope filtering will fail
    - Fix: Add a canonical mapping helper (`SearchSource::db_str()` + `SearchSource::from_db_str()`) and use it everywhere
    - Ensures DB `chunks.source` strings exactly match what source filtering uses
    - Repo truth today: there is no `as_str()`/`db_str()` helper yet and there are ad-hoc match blocks; ST-0802 must unify them

---

## 🚨 Critical Design Decisions (Locked)

### **SearchSource::Logs Wiring**

**LOCKED**: Use existing `SearchScope` structure with `SearchSource::Logs` variant.

**Current architecture (ST-0601):**
```rust
// In talkos-core/src/interprocess_communication/messages.rs (ALREADY EXISTS)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SearchSource {
    Code,
    Docs,
    Logs,      // ALREADY EXISTS (added in ST-0601)
    History,   // ALREADY EXISTS
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchScope {
    pub sources: Option<Vec<SearchSource>>,  // Filter by source types
    pub workspace: Option<String>,            // Filter by workspace
    pub path_prefix: Option<String>,          // Filter by path prefix
    pub min_time_utc_ms: Option<i64>,         // Added by ST-0804 (not used in ST-0802)
    pub max_time_utc_ms: Option<i64>,         // Added by ST-0804 (not used in ST-0802)
}
```

**Shell parsing (talkos-shell):**
```rust
// Parse "logs:" prefix in search query
// Example: /search logs:"panic in vectorizer"
//   → scope.sources = Some(vec![SearchSource::Logs])
//   → query = "panic in vectorizer"

// Example: /search code:"fn main"
//   → scope.sources = Some(vec![SearchSource::Code])
//   → query = "fn main"

// Example: /search "panic"
//   → default sources = [Code, Docs] (existing behavior; logs/history are opt-in via prefixes)
//   → query = "panic"
```

**IPC (talkos-ipc):**
```rust
// SearchRequest already has scope field (ST-0601)
pub struct SearchRequest {
    pub query: String,
    pub scope: SearchScope,  // ALREADY EXISTS
    pub options: SearchOptions,
    // other fields
}
```

**Core filtering (talkos-core):**
```rust
// In candidate selection, filter by sources when set
if let Some(sources) = &request.scope.sources {
    // Filter to only chunks matching the requested sources
    let source_names: Vec<String> = sources.iter()
        .map(|s| s.db_str().to_string())
        .collect();
    query = query.filter(chunks::source.eq_any(source_names));
}
```

**CRITICAL**: When `scope.sources = Some(vec![SearchSource::Logs])`, ONLY log chunks are returned. Code/docs chunks are excluded. When the user provides no explicit scope prefixes, the shell defaults to Code+Docs (existing behavior); logs/history remain opt-in.

**LOCKED: SearchSource ↔ DB `chunks.source` Mapping**

**CRITICAL**: The string stored in DB `chunks.source` MUST be one of: `code`, `docs`, `logs`, `history` (lowercase).

**Why this matters:**
- Core filtering filters by DB `chunks.source` string values
- If different parts of the code use different mappings (e.g., "Logs" vs "logs"), scope filtering will silently fail

**Rule (LOCKED):**
- Add a canonical helper on `SearchSource` (e.g., `db_str()` + `from_db_str()`) and use it everywhere (no hardcoded `"logs"`/`"history"` match blocks scattered across files).
- Refactor existing ad-hoc mappings in `talkos-core/src/core/semantic_search/database.rs` and `talkos-core/src/core/semantic_search/service.rs` to use the helper.

---

### **Deterministic Chunk Identity**

**LOCKED**: Use blake3 hash-based chunk IDs as primary identity (per ST-0801).

**LOCKED: Canonical Chunker Version String**

The chunker version string `"logs_v1"` is the **canonical version identifier** used in deterministic chunk ID generation (it is part of the blake3 hash input).

**LOCKED**: Do **not** store `chunker_version` per chunk in the DB schema (no `chunker_version` column in v3/v4).

```rust
// Canonical chunker version constant (use everywhere)
const CHUNKER_VERSION_LOG: &str = "logs_v1";

/// Generate deterministic chunk ID for log chunks
/// Format: blake3(source|subtype|path|byte_start|byte_end|CHUNKER_VERSION_LOG)
/// path = repo-relative (e.g., ".talkos/logs/build/build_2026-01-06_14-00.log")
pub fn generate_log_chunk_id(
    source: &SearchSource,  // Use source.db_str() for DB convention
    source_subtype: &str,   // "runtime" or "build"
    path: &str,             // Repo-relative path
    byte_start: u64,        // Start byte offset in file
    byte_end: u64,          // End byte offset in file
) -> String {
    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source.db_str(),
        source_subtype,
        path,
        byte_start,
        byte_end,
        CHUNKER_VERSION_LOG
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())  // Returns 64-character hex string
}
```

**Why byte offsets (not line numbers):**
- Stable across re-chunking (same bytes → same ID)
- Independent of line number changes
- Robust to different chunking heuristics

**Append-only assumption:**
- Log files are typically **append-only** (new content added at end)
- Rotation patterns prevent in-place overwrites (`.log.1` suffixes, timestamped names)
- If a log file is overwritten in-place (rare), old chunks become stale (acceptable)

**Chunker version bump rule:**
- ANY change to chunking heuristics MUST bump `CHUNKER_VERSION_LOG`
- Examples: changing error block detection, changing context line count, changing time window size
- Version bump invalidates old chunk IDs (forces re-indexing)
- **CRITICAL**: When bumping version, update the constant used in chunk ID generation (`CHUNKER_VERSION_LOG`)

**DB row IDs (if any) are incidental:**
- The `chunk_id` string is the **primary identity** for chunks
- DB numeric row IDs (auto-increment) are for internal DB use only
- Deduplication, updates, and evidence lookups use `chunk_id` (not row IDs)

---

### **Byte Offset Calculation (LOCKED)**

**CRITICAL**: Byte offsets MUST be computed from the original byte buffer, not from `lines()` iteration.

```rust
/// Build line start offset table from byte buffer
/// Returns: Vec where index = line number, value = byte offset of line start
fn build_line_offset_table(content: &[u8]) -> Vec<usize> {
    let mut offsets = vec![0];  // Line 0 starts at byte 0

    for (i, &byte) in content.iter().enumerate() {
        if byte == b'\n' {
            offsets.push(i + 1);  // Next line starts after newline
        }
    }

    offsets
}

/// Convert line range to byte range using offset table
fn line_range_to_byte_range(
    line_start: usize,
    line_end: usize,  // Exclusive
    line_offsets: &[usize],
    content_len: usize,
) -> (u64, u64) {
    let byte_start = line_offsets[line_start];
    let byte_end = if line_end < line_offsets.len() {
        line_offsets[line_end]
    } else {
        content_len  // Last line extends to EOF
    };

    (byte_start as u64, byte_end as u64)
}
```

**Why this approach:**
- **Deterministic**: Same bytes → same offsets (no string encoding issues)
- **Accurate**: Byte positions match file exactly (safe-read output)
- **Stable**: Chunk IDs remain consistent across re-indexing

**WRONG APPROACH (DO NOT USE):**
```rust
// ❌ WRONG: Cannot recover byte offsets from Vec<&str>
let lines: Vec<&str> = content.lines().collect();
let chunk_text = lines[start..end].join("\n");
// byte_start = ??? (LOST - cannot compute reliably)
```

**Chunking workflow (LOCKED):**
1. Safe-read file → byte buffer
2. Build line offset table from byte buffer
3. Convert byte buffer to string for text processing
4. Chunk using `lines()` to get line indices
5. Convert line ranges to byte ranges using offset table
6. Extract chunk text from byte buffer using byte ranges

---

### **Log Discovery Rules**

**LOCKED**: Discover runtime and build logs separately, with per-subtype scan limits.

```rust
pub struct LogDiscoveryConfig {
    pub max_files_per_source: usize,    // Default: 100 (per subtype)
    pub max_total_bytes_per_source: u64, // Default: 100 MB (per subtype)
    pub max_age_days: u32,               // Default: 30
    pub max_file_size_bytes: u64,        // Default: 10 MB
}
```

**Discovery algorithm (per subtype):**

1. **Roots**:
   - Runtime: `repo_root().join(".talkos/logs/runtime/")`
   - Build: `repo_root().join(".talkos/logs/build/")`

2. **Walk strategy (MVP)**: Shallow scan (one level, non-recursive)

3. **File acceptance (LOCKED)**: Accept `.log`, `.txt`, `*.log.<digits>` (rotation), or no extension. Reject everything else.

4. **Rotation detection**: Numeric suffixes supported
   - Example: `build.log.1`, `build.log.2` (oldest has highest number)

5. **Ordering (LOCKED - deterministic)**: Always sort by `mtime_ns DESC`, then `path ASC`
   - No mixed rules: consistent ordering across all filesystems
   - Filename patterns are irrelevant to ordering (mtime is authoritative)

6. **Per-subtype scan limits**:
   - Runtime logs: Apply `max_files_per_source` and `max_total_bytes_per_source` to runtime files only
   - Build logs: Apply same limits to build files only
   - **NO starvation**: Each subtype gets its own budget (100 files, 100 MB)

7. **Skip rules** (within scan horizon):
   - Skip files larger than `max_file_size_bytes` (default 10 MB)
   - Skip files older than `max_age_days` (default 30)
   - **Skip binary/non-UTF-8 files** (LOCKED: validate UTF-8 after safe-read, skip if invalid)
   - Skip any file whose `abs_path` cannot be stripped to repo-relative (`strip_prefix(repo_root())`); increment `skipped_outside_repo_root` deterministically
     - Validate using `std::str::from_utf8(&buffer)` after safe-read
     - If invalid UTF-8: skip file, increment deterministic counter, log debug message
     - Never use `from_utf8_lossy` (would silently corrupt binary data with replacement characters)
   - **No "already indexed" skip rule**: Rely on deterministic chunk IDs + DB upsert for deduplication
     - Chunk IDs are deterministic (same byte range → same ID)
     - DB upsert logic (INSERT OR REPLACE / ON CONFLICT UPDATE) handles deduplication automatically
     - Simpler and less bug-prone than manually checking byte_start/byte_end matches

**Example discovery output:**
```rust
vec![
    // Runtime logs (newest first)
    DiscoveredLog { path: "session_2026-01-06_14-30-45_12345.log", subtype: "runtime", mtime: 1736173845, size: 5120 },
    DiscoveredLog { path: "session_2026-01-06_12-15-30_12340.log", subtype: "runtime", mtime: 1736165730, size: 8192 },

    // Build logs (newest first)
    DiscoveredLog { path: "build_2026-01-06_14-00-00_12343.log", subtype: "build", mtime: 1736172000, size: 15360 },
    DiscoveredLog { path: "build_2026-01-06_13-45-00_12342.log", subtype: "build", mtime: 1736171100, size: 12288 },
]
```

---

### **Live-Log Safe Read**

**LOCKED**: Conditional tail guard prevents indexing partial trailing writes.

```rust
const TAIL_GUARD_SIZE: u64 = 1024;  // bytes
const RECENTLY_MODIFIED_THRESHOLD: u64 = 2_000;  // 2 seconds in milliseconds

fn safe_read_log(path: &Path) -> io::Result<(Vec<u8>, u64)> {
    let metadata = fs::metadata(path)?;
    let file_size = metadata.len();
    let mtime_ms = metadata.modified()?.duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;

    let is_recent = now_ms.saturating_sub(mtime_ms) <= RECENTLY_MODIFIED_THRESHOLD;

    // Read full file (size already bounded by discovery)
    let mut file = File::open(path)?;
    let mut buffer = Vec::with_capacity(file_size as usize);
    file.read_to_end(&mut buffer)?;

    // Safe-end selection (LOCKED, newline-based, deterministic):
    let safe_end = if is_recent {
        let safe_region_end = buffer.len().saturating_sub(TAIL_GUARD_SIZE as usize);
        match buffer[..safe_region_end].iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => 0,  // No newline in guarded region → index nothing this pass
        }
    } else {
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => buffer.len(),  // No newline at all → index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok((buffer, safe_end as u64))
}
```

**CRITICAL**:
- Only apply tail guard if file was modified within last 2 seconds
- Always truncate to last complete line (safe-end = last newline position)
- Never index partial trailing writes (may be incomplete)

---

### **Log Chunking Rules**

**LOCKED**: Use error-block chunking for build logs, session/error-block chunking for runtime logs.

**LOCKED: Never Drop Oversize Error Blocks**

**CRITICAL**: Error blocks (detected `[ERROR]`, `[PANIC]`, or `error:` patterns) contain the most important troubleshooting evidence. Large rustc errors, stack traces, and backtraces are often oversized but must be preserved.

**Rule (LOCKED):**
- **Never drop a detected error block** just because it exceeds `MAX_CHUNK_BYTES` or `MAX_CHUNK_LINES`
- **Always truncate deterministically (byte cap, newline-safe). Do not split.**:
  1. **Prefer truncation**: Truncate to `MAX_CHUNK_BYTES` (prefer byte cap over line cap for consistency)
  2. **Ensure newline-safe end**: Truncate at the last complete line before the byte cap
  3. **Deterministic**: Same oversized error block → same truncation result (for stable chunk IDs)

**Why this matters:**
- Dropping oversize chunks causes loss of critical evidence (big rustc errors, full stack traces)
- Truncation preserves the most important part (beginning of error) while staying within caps
- Deterministic behavior ensures stable chunk IDs across re-indexing

#### **Build Log Chunking**

**Strategy**: Error-block boundaries with deterministic fallback.

```rust
// Build log structure (per ST-0801.5):
// Header (3 lines):
//   Build started: [YYYY-MM-DD HH:MM:SS] UTC
//   Command: cargo <args>
//   Working directory: <cwd>
//   (blank line)
// Body: Raw cargo/rustc output

// Chunking logic (LOCKED):
// 1. Build line offset table from byte buffer
// 2. Parse header with tolerant key-prefix scan (timestamp, command, cwd; order not assumed)
// 3. Scan body for error blocks using line indices
// 4. Convert line ranges to byte ranges using offset table
// 5. Extract chunk text from byte buffer using byte ranges
// 6. Deterministic fallback: Fixed blocks (200 lines) if no errors

const MAX_CHUNK_BYTES: usize = 10_000;  // 10 KB
const MAX_CHUNK_LINES: usize = 500;
const ERROR_CONTEXT_LINES: usize = 5;  // Trailing lines after blank line
const FIXED_BLOCK_LINES: usize = 200;

fn chunk_build_log(content_bytes: &[u8], header_timestamp: i64) -> Vec<LogChunk> {
    // Step 1: Build line offset table (LOCKED - must be first)
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // LOCKED: UTF-8 is validated at pipeline level, safe to unwrap here
    let content_str = std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // LOCKED: Never drop oversize error blocks - truncate deterministically (byte cap, newline-safe). Do not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) = line_range_to_byte_range(
                start,
                end,
                &line_offsets,
                content_bytes.len(),
            );

            // Extract text from byte range (preserves exact bytes)
            // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // LOCKED: Truncate if oversize, never drop
            if chunk_text.len() <= MAX_CHUNK_BYTES && (end - start) <= MAX_CHUNK_LINES {
                // Within caps - use as-is
                chunks.push(LogChunk {
                    text: chunk_text,
                    time_start: header_timestamp,
                    time_end: header_timestamp,
                    byte_start,
                    byte_end,
                });
            } else {
                // Oversize - truncate deterministically (prefer byte cap, newline-safe)
                let (truncated_text, truncated_byte_end) = truncate_chunk_deterministically(
                    chunk_bytes,
                    byte_start,
                    MAX_CHUNK_BYTES,
                );

                chunks.push(LogChunk {
                    text: truncated_text,
                    time_start: header_timestamp,
                    time_end: header_timestamp,
                    byte_start,
                    byte_end: truncated_byte_end,
                });
            }
        }

        return chunks;
    }

    // Fallback: Fixed-block chunking (200 lines)
    chunk_by_fixed_blocks_with_offsets(&lines, &line_offsets, content_bytes, FIXED_BLOCK_LINES, header_timestamp)
}

/// Truncate chunk deterministically to fit within byte cap (newline-safe, UTF-8 safe)
/// Returns: (truncated_text, truncated_byte_end)
/// LOCKED: Always truncate at last complete line before byte cap
/// LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8 (walk back to UTF-8 boundary if needed)
fn truncate_chunk_deterministically(
    chunk_bytes: &[u8],
    byte_start: u64,
    max_bytes: usize,
) -> (String, u64) {
    // Truncate to max_bytes (prefer byte cap)
    let truncate_at = chunk_bytes.len().min(max_bytes);

    // Find last newline before truncate point (newline-safe end)
    let safe_truncate = match chunk_bytes[..truncate_at]
        .iter()
        .rposition(|&b| b == b'\n')
    {
        Some(pos) => pos + 1,  // Include the newline
        None => {
            // No newline found: walk backward to last valid UTF-8 boundary
            let mut candidate = truncate_at;
            while candidate > 0 {
                if std::str::from_utf8(&chunk_bytes[..candidate]).is_ok() {
                    break;
                }
                candidate -= 1;
            }
            candidate
        }
    };

    let truncated_bytes = &chunk_bytes[..safe_truncate];
    // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8 (boundary-checked above)
    let truncated_text = std::str::from_utf8(truncated_bytes)
        .expect("UTF-8 validated at pipeline level")
        .to_string();
    let truncated_byte_end = byte_start + safe_truncate as u64;

    (truncated_text, truncated_byte_end)
}

/// LOCKED: Parse last timestamp in text (runtime format, LOCAL time)
/// Returns UTC epoch ms if found, else None.
fn parse_last_timestamp(text: &str) -> Option<i64> {
    for line in text.lines().rev() {
        if let Some(ts_str) = line.strip_prefix('[').and_then(|s| s.split(']').next()) {
            // LOCKED: Interpret as LOCAL time (no timezone marker), then convert to UTC epoch ms.
            // If ambiguous (DST), choose earliest valid instant deterministically.
            use chrono::TimeZone;

            let naive = chrono::NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%d %H:%M:%S").ok()?;
            let local_dt = chrono::Local.from_local_datetime(&naive).earliest()?;
            return Some(local_dt.with_timezone(&chrono::Utc).timestamp_millis());
        }
    }
    None
}

// Helper contracts (LOCKED):
// parse_build_header(content: &str) -> Option<i64>
//   - Tolerant scan: inspect the first N lines (e.g., 20) and find a line that starts with
//     "Build started:" (key-prefix scan; order does not matter).
//   - Parse "Build started: [YYYY-MM-DD HH:MM:SS] UTC" → timestamp_utc_ms if possible.
//   - Return timestamp_utc_ms if parsed, else None. Reuse existing helper if already present.
//
// chunk_by_fixed_blocks_with_offsets(
//     lines: &[&str],
//     line_offsets: &[u64],
//     content_bytes: &[u8],
//     block_lines: usize,
//     timestamp_ms: i64,
// ) -> Vec<LogChunk>
//   - Deterministic, non-overlapping fixed blocks of `block_lines` (200) lines
//   - Byte offsets from `line_offsets`, text slices from `content_bytes`
//   - time_start/time_end = timestamp_ms for all blocks
//
// chunk_by_time_windows_with_offsets(
//     lines: &[&str],
//     line_offsets: &[u64],
//     content_bytes: &[u8],
//     window_secs: u64,
// ) -> Vec<LogChunk>
//   - Deterministic, non-overlapping 30s windows based on parsed timestamps
//   - If no timestamps, fallback to deterministic 200-line fixed blocks
//   - Byte offsets from `line_offsets`, text slices from `content_bytes`

fn find_error_block_line_ranges(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Find next error line
        if lines[i].to_lowercase().contains("error:") || lines[i].to_lowercase().contains("error[e") {
            let start = i;
            let mut end = i;

            // Find blank line (or EOF)
            while end < lines.len() && !lines[end].trim().is_empty() {
                end += 1;
            }

            // Include up to 5 trailing lines after blank line
            let context_end = (end + 1 + ERROR_CONTEXT_LINES).min(lines.len());

            blocks.push((start, context_end));
            i = context_end;
        } else {
            i += 1;
        }
    }

    blocks
}
```

#### **Runtime Log Chunking**

**Strategy**: Error/session-block boundaries with deterministic fallback.

**LOCKED: Runtime Error Block Definition**

Runtime logs often have:
- A timestamped line with `[ERROR]` (or `[PANIC]`)
- Followed by non-timestamped continuation lines (stack traces, backtraces, panic info, etc.)

**Error block boundaries (LOCKED):**
1. **Start**: First line containing `[ERROR]` or `[PANIC]` (timestamped)
2. **Include**: ALL subsequent continuation lines (non-timestamped) until:
   - Next timestamped line of ANY level (`[DEBUG]`, `[INFO]`, `[ERROR]`, `[PANIC]`), OR
   - Blank line, OR
   - End of file
3. **Stop**: Do NOT include the next timestamped line (it starts a new block)
4. **Truncate if oversize**: If the error block exceeds `MAX_CHUNK_BYTES` or `MAX_CHUNK_LINES`, truncate deterministically (never drop)

**CRITICAL**: Continuation lines are identified by the **absence** of a timestamp prefix, NOT by containing `[ERROR]`. The current rule only groups consecutive lines containing `[ERROR]`, which will miss continuation lines.

```rust
// Runtime log structure (per ST-0801.5):
// Format: [YYYY-MM-DD HH:MM:SS][LEVEL] message
//
// Example error block:
//   [2026-01-06 14:30:45][ERROR] Failed to connect to database
//   Connection refused (os error 111)
//   Stack trace:
//      0: std::net::TcpStream::connect
//      1: database::connect
//      2: main
//   [2026-01-06 14:30:46][INFO] Retrying connection
//
// Error block includes lines 1-6 (stops before the [INFO] line)

// Chunking logic (LOCKED):
// 1. Build line offset table from byte buffer
// 2. Parse timestamps from lines
// 3. Scan for error blocks using line indices (LOCKED: includes continuation lines)
// 4. Convert line ranges to byte ranges using offset table
// 5. Extract chunk text from byte buffer using byte ranges
// 6. Deterministic fallback: Time windows only (30s)

const TIME_WINDOW_SECS: u64 = 30;

fn chunk_runtime_log(content_bytes: &[u8]) -> Vec<LogChunk> {
    // Step 1: Build line offset table (LOCKED - must be first)
    let line_offsets = build_line_offset_table(content_bytes);

    // Step 2: Convert to string for text processing
    // LOCKED: UTF-8 is validated at pipeline level, safe to unwrap here
    let content_str = std::str::from_utf8(content_bytes).expect("UTF-8 validated at pipeline level");
    let lines: Vec<&str> = content_str.lines().collect();

    // Step 3: Find error blocks (line indices only)
    let error_blocks = find_runtime_error_block_line_ranges(&lines);

    if !error_blocks.is_empty() {
        // Step 4: Convert line ranges to chunks with byte offsets
        // LOCKED: Never drop oversize error blocks - truncate deterministically (byte cap, newline-safe). Do not split.
        let mut chunks = Vec::new();

        for &(start, end) in error_blocks.iter() {
            // Convert line range to byte range
            let (byte_start, byte_end) = line_range_to_byte_range(
                start,
                end,
                &line_offsets,
                content_bytes.len(),
            );

            // Extract text from byte range (preserves exact bytes)
            // LOCKED: UTF-8 validated at pipeline level, slice is also valid UTF-8
            let chunk_bytes = &content_bytes[byte_start as usize..byte_end as usize];
            let chunk_text = std::str::from_utf8(chunk_bytes)
                .expect("UTF-8 validated at pipeline level")
                .to_string();

            // Parse timestamps from first and last line
            let time_start = parse_runtime_timestamp(lines[start]).unwrap_or(0);
            let time_end = parse_runtime_timestamp(lines[end - 1]).unwrap_or(time_start);

            // LOCKED: Truncate if oversize, never drop
            if chunk_text.len() <= MAX_CHUNK_BYTES && (end - start) <= MAX_CHUNK_LINES {
                // Within caps - use as-is
                chunks.push(LogChunk {
                    text: chunk_text,
                    time_start,
                    time_end,
                    byte_start,
                    byte_end,
                });
            } else {
                // Oversize - truncate deterministically (prefer byte cap, newline-safe)
                let (truncated_text, truncated_byte_end) = truncate_chunk_deterministically(
                    chunk_bytes,
                    byte_start,
                    MAX_CHUNK_BYTES,
                );

                // LOCKED: After truncation, recompute time_end from the truncated text
                // Use last timestamp present in truncated_text; if none, fall back to time_start
                let truncated_time_end = parse_last_timestamp(&truncated_text).unwrap_or(time_start);

                chunks.push(LogChunk {
                    text: truncated_text,
                    time_start,
                    time_end: truncated_time_end,
                    byte_start,
                    byte_end: truncated_byte_end,
                });
            }
        }

        return chunks;
    }

    // Fallback: Time windows only (30s)
    chunk_by_time_windows_with_offsets(&lines, &line_offsets, content_bytes, TIME_WINDOW_SECS)
}

fn find_runtime_error_block_line_ranges(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        // Find next [ERROR] or [PANIC] line (LOCKED: these trigger error blocks)
        if lines[i].contains("[ERROR]") || lines[i].contains("[PANIC]") {
            let start = i;
            let mut end = i + 1;

            // LOCKED RULE: Runtime error block definition
            // Runtime logs often have:
            //   - timestamped [ERROR] <message> (or [PANIC] <message>)
            //   - followed by non-timestamped stack/backtrace lines
            //
            // Error block boundaries:
            // 1. Start at [ERROR] or [PANIC] line (timestamped)
            // 2. Include ALL subsequent continuation lines (non-timestamped stack traces, backtraces, etc.)
            // 3. Stop when encountering:
            //    - Next timestamped line of ANY level ([DEBUG], [INFO], [ERROR], [PANIC])
            //    - Blank line
            //    - End of file
            //
            // Caps are enforced after boundary detection via deterministic truncation.
            // CRITICAL: Do NOT require [ERROR] in continuation lines. Continuation lines are
            // identified by the absence of a timestamp prefix, not by containing [ERROR].
            while end < lines.len() && !lines[end].trim().is_empty() {
                // Check if this line is timestamped (starts with [YYYY-MM-DD and contains level marker)
                if lines[end].trim_start().starts_with('[') &&
                   lines[end].contains(']') &&
                   (lines[end].contains("[DEBUG]") ||
                    lines[end].contains("[INFO]") ||
                    lines[end].contains("[ERROR]") ||
                    lines[end].contains("[PANIC]")) {
                    // Next timestamped line found - stop here (do not include this line)
                    break;
                }
                // Continuation line (non-timestamped: stack trace, panic info, backtrace, etc.)
                // Include this line in the error block
                end += 1;
            }

            blocks.push((start, end));
            i = end;
        } else {
            i += 1;
        }
    }

    blocks
}

fn parse_runtime_timestamp(line: &str) -> Option<i64> {
    // Parse [YYYY-MM-DD HH:MM:SS] format
    // Example: [2026-01-06 14:30:45][ERROR] message
    let start = line.find('[')?;
    let end = line.find(']')?;
    let timestamp_str = &line[start + 1..end];

    // LOCKED: Interpret as LOCAL time (no timezone marker), then convert to UTC epoch ms.
    // If ambiguous (DST), choose earliest valid instant deterministically.
    use chrono::TimeZone;

    let naive = chrono::NaiveDateTime::parse_from_str(timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = chrono::Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&chrono::Utc).timestamp_millis())
}
```

---

### **Chunk Metadata Population**

**LOCKED**: All log chunks MUST include required schema v4 metadata.

```rust
// MANDATORY FIELDS FOR ALL LOG CHUNKS (repo-relative paths only):

// LOCKED: Path MUST be repo-relative (starts with ".talkos/<path>")
// LOCKED: DB uses `SearchSource::db_str()` mapping for `chunks.source` (no hardcoded strings)
// CRITICAL: chunk.source is the ENUM (SearchSource::Logs), DB write layer calls source.db_str()
// NEVER write "logs" or "Logs" directly to DB - ST-0804 time filtering depends on exact "logs" string
chunk.source = SearchSource::Logs;
chunk.source_subtype = Some("runtime".to_string());  // or "build"
chunk.path = log_file_rel.to_string();  // repo-relative, never absolute
chunk.workspace = "global".to_string();  // ALWAYS "global" for logs

// Timestamps (event time, not index time):
chunk.time_start_utc_ms = Some(parsed_event_start);  // From log content
chunk.time_end_utc_ms = Some(parsed_event_end);      // From log content

// Byte offsets (precise evidence + stable identity):
chunk.byte_start = Some(byte_offset_start);  // Start of chunk in file
chunk.byte_end = Some(byte_offset_end);      // End of chunk in file

// Line numbers (ALWAYS 0/0 for logs):
chunk.start_line = 0;  // LOCKED: Byte offsets are source of truth
chunk.end_line = 0;    // LOCKED: No computation needed

// Text content:
chunk.text = chunk_text;  // Extracted log block
```

**CRITICAL**:
- `workspace = "global"` for ALL logs (never per-crate)
- `start_line / end_line = 0 / 0` for ALL logs (byte offsets are authoritative)
- Timestamps MUST be event time (parsed from log content), not index time
- Byte offsets MUST be calculated from file position (for evidence display)
- Paths in chunk IDs/DB MUST be repo-relative (`.talkos/<path>`), never absolute (hash/store rel_path only)
- `path` MUST be repo-relative (starts with `.talkos/<path>`); never store or hash absolute paths

---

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

Example implementation sketch:

```rust
fn extract_timestamps(
    source_subtype: &str,        // "runtime" or "build"
    chunk_text: &str,
    filename: &str,
    mtime: i64,
    build_header_ts: Option<i64>, // build-only; parsed from "Build started: [..] UTC"
) -> (i64, i64) {
    // LOCKED canonical priority:
    // runtime: line -> filename -> mtime
    // build: header -> filename -> mtime

    if source_subtype == "build" {
        // Priority 1 (build): Parse from build header (explicit UTC).
        if let Some(ts) = build_header_ts {
            return (ts, ts);
        }
    } else {
        // Priority 1 (runtime): Parse from log content (per-line timestamps; LOCAL -> UTC ms).
        if let Some((start, end)) = parse_timestamps_from_content(chunk_text) {
            return (start, end);
        }
    }

    // Priority 2 (runtime/build): Parse from filename (LOCAL -> UTC ms).
    // Example: session_2026-01-06_14-30-45_12345.log
    if let Some(ts) = parse_timestamp_from_filename(filename) {
        return (ts, ts); // Use same timestamp for start/end
    }

    // Priority 3 (runtime/build ingest fallback): Use file mtime (UTC epoch ms).
    (mtime, mtime)
}

fn parse_timestamp_from_filename(filename: &str) -> Option<i64> {
    // Extract "YYYY-MM-DD_HH-MM-SS" from filename
    // Pattern: session_<YYYY-MM-DD_HH-MM-SS>_<pid>.log or build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log
    let parts: Vec<&str> = filename.split('_').collect();
    if parts.len() < 4 {
        return None;
    }

    // Reconstruct timestamp string
    let timestamp_str = format!("{} {}", parts[1], parts[2].replace('-', ":"));

    // LOCKED: Filename timestamps are LOCAL time (no timezone marker), then convert to UTC epoch ms.
    use chrono::TimeZone;

    let naive = chrono::NaiveDateTime::parse_from_str(&timestamp_str, "%Y-%m-%d %H:%M:%S").ok()?;
    let local_dt = chrono::Local.from_local_datetime(&naive).earliest()?;
    Some(local_dt.with_timezone(&chrono::Utc).timestamp_millis())
}
```

**CRITICAL**:
- Line timestamps (if present) are authoritative for runtime logs
- Build header timestamps (if present) are authoritative for build logs (explicit UTC)
- Filename timestamps are second priority for runtime/build (ST-0801.5 format; LOCAL -> UTC ms)
- File mtime is final ingest fallback for runtime/build (populates stored time_* when content/filename are missing); no query-time fallback

**LOCKED helper (used by both runtime + build when constructing final Chunk timestamps):**
```rust
/// Resolve log chunk event time with locked priority.
/// Returns (time_start_utc_ms, time_end_utc_ms), both non-NULL.
fn resolve_log_chunk_times(
    subtype: &str,              // "runtime" | "build"
    chunk_text: &str,
    rel_path_filename: &str,    // file name only, not full path
    file_mtime_ms: i64,
    build_header_ts_opt: Option<i64>,
) -> (i64, i64) {
    match subtype {
        "runtime" => {
            // Priority 1: parse first+last per-line timestamps from chunk text (LOCAL -> UTC)
            if let Some((start, end)) = parse_timestamps_from_content(chunk_text) {
                return (start, end);
            }
            // Priority 2: parse timestamp from filename (LOCAL -> UTC)
            if let Some(ts) = parse_timestamp_from_filename(rel_path_filename) {
                return (ts, ts);
            }
            // Priority 3: file mtime (UTC ms)
            (file_mtime_ms, file_mtime_ms)
        }
        "build" => {
            // Priority 1: header timestamp (explicit UTC)
            if let Some(ts) = build_header_ts_opt {
                return (ts, ts);
            }
            // Priority 2: filename timestamp (LOCAL -> UTC)
            if let Some(ts) = parse_timestamp_from_filename(rel_path_filename) {
                return (ts, ts);
            }
            // Priority 3: file mtime (UTC ms)
            (file_mtime_ms, file_mtime_ms)
        }
        _ => (file_mtime_ms, file_mtime_ms),
    }
}
```

**Why this helper exists:**
- Enforces locked priority at ingest time (line/header -> filename -> mtime)
- Guarantees non-NULL time fields so `since:` filtering works (NULLs are excluded)

---

## 🔧 Implementation Phases

### **Phase 0: SearchSource::Logs Wiring**

**Goal**: Enable `logs:"panic"` scope parsing and filtering end-to-end.

**STATUS**: Most infrastructure already exists (ST-0601). Only need shell parsing + verification.

**What Already Exists (ST-0601):**
- ✅ `SearchSource::Logs` enum variant (in `messages.rs`)
- ✅ `SearchScope` struct with `sources: Option<Vec<SearchSource>>` field
- ✅ `SearchRequest` with `scope: SearchScope` field (IPC)
- ✅ Core filtering by source (likely already implemented for Code/Docs)

**Tasks:**

1. **Verify `SearchSource::Logs` exists and unify DB string mapping**:
   - Location: `talkos-core/src/interprocess_communication/messages.rs`
   - Confirm `Logs` variant present in `SearchSource` enum
   - **CRITICAL (LOCKED)**: DB `chunks.source` strings are lowercase: `code|docs|logs|history`
   - Add canonical helpers on `SearchSource` (e.g., `db_str()` + `from_db_str()`) and refactor existing ad-hoc mappings to use them

2. **Add shell scope parsing for `logs:` prefix**:
   - Location: `talkos-shell/src/main.rs` (`parse_search_command`, `parse_scope_prefix`)
   - Today, `logs:`/`history:` are hard-rejected with “coming in M5”; ST-0802 must enable `logs:` while preserving `history:` as unsupported until ST-0803
   - Parse `logs:"panic"` prefix in search query and set `scope.sources = Some(vec![SearchSource::Logs])`
   - Preserve default behavior: if the user provides no scope prefix, the shell defaults to Code+Docs (logs are opt-in)
   - Example: `/search logs:"panic"` → sources=[Logs], query="panic"

3. **Verify core filtering supports source lists**:
   - Location: `talkos-core/src/core/semantic_search/service.rs` (or database.rs)
   - Confirm filtering by `scope.sources` works for multiple sources
   - Ensure `chunks::source` column filter is applied when `sources` is Some(<sources>)
   - Example SQL: `WHERE source IN ('logs')` when sources=[Logs]

**Verification:**
- Unit test: Parse `logs:"panic"` → scope.sources = Some([Logs]), query = "panic"
- Unit test: Parse `code:"panic"` → scope.sources = Some([Code]), query = "panic"
- Unit test: Parse `"panic"` → no explicit sources (defaults to Code+Docs in `/search` handler), query = "panic"
- Integration test: Search with sources=[Logs] → only log chunks returned
- Integration test: Search with sources=[Code,Docs] → only code/docs chunks returned
- Integration test: Search with no scope prefix → Code+Docs only (default behavior)

---

### **Phase 1: Log Discovery**

**Goal**: Implement deterministic log file discovery with per-subtype scan limits.

Repo truth (LOCKED today): until ST-0801.5 capture is implemented, `.talkos/logs/runtime/` and `.talkos/logs/build/` may not exist and discovery should return **zero** logs. This is expected (not an error).

**Implementation:**

```rust
// Location: talkos-core/src/core/semantic_search/log_discovery.rs (new file)

use crate::core::fs::repo_root::repo_root;
use std::path::{Path, PathBuf};
use std::fs;
use std::io;

pub struct LogDiscoveryConfig {
    pub max_files_per_source: usize,    // Default: 100
    pub max_total_bytes_per_source: u64, // Default: 100 MB
    pub max_age_days: u32,               // Default: 30
    pub max_file_size_bytes: u64,        // Default: 10 MB
}

impl Default for LogDiscoveryConfig {
    fn default() -> Self {
        Self {
            max_files_per_source: 100,
            max_total_bytes_per_source: 100 * 1024 * 1024,  // 100 MB
            max_age_days: 30,
            max_file_size_bytes: 10 * 1024 * 1024,  // 10 MB
        }
    }
}

pub struct DiscoveredLog {
    pub abs_path: PathBuf,   // Absolute path for reading
    pub rel_path: String,    // Repo-relative (".talkos/<path>"), forward slashes
    pub subtype: String,     // "runtime" or "build"
    pub mtime_ms: i64,
    pub size_bytes: u64,
}

pub fn discover_logs(config: &LogDiscoveryConfig) -> io::Result<Vec<DiscoveredLog>> {
    let mut discovered = Vec::new();

    // Discover runtime logs (separate budget)
    let runtime_root = repo_root().join(".talkos/logs/runtime");
    if runtime_root.exists() {
        discovered.extend(discover_subtype(&runtime_root, "runtime", config)?);
    }

    // Discover build logs (separate budget)
    let build_root = repo_root().join(".talkos/logs/build");
    if build_root.exists() {
        discovered.extend(discover_subtype(&build_root, "build", config)?);
    }

    Ok(discovered)
}

fn discover_subtype(root: &Path, subtype: &str, config: &LogDiscoveryConfig) -> io::Result<Vec<DiscoveredLog>> {
    let mut candidates = Vec::new();
    let repo_root_path = repo_root();
    let mut skipped_outside_repo_root = 0usize;

    // Shallow scan (one level, non-recursive)
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();  // absolute

        // Skip directories
        if path.is_dir() {
            continue;
        }

        // Accept if:
        // - Extension is log or txt, OR
        // - Filename matches rotation pattern *.log.<digits>, OR
        // - No extension
        let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let ext_ok = path.extension().map(|e| e == "log" || e == "txt").unwrap_or(false);
        let rotation_ok = file_name.rsplit_once('.')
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
            .and_then(|t| t.duration_since(UNIX_EPOCH))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
            .as_millis() as i64;

        candidates.push((path, mtime, size));
    }

    // Sort by mtime DESC, then path ASC (deterministic ordering)
    candidates.sort_by(|a, b| {
        b.1.cmp(&a.1)  // mtime DESC
            .then_with(|| a.0.cmp(&b.0))  // path ASC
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
        let rel_path = match path.strip_prefix(&repo_root_path) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"), // normalize to forward slashes
            Err(_) => {
                skipped_outside_repo_root += 1;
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
```

**Tasks:**
- [ ] Create `log_discovery.rs` module
- [ ] Implement `LogDiscoveryConfig` struct with defaults
- [ ] Implement `DiscoveredLog` struct
- [ ] Implement `discover_logs()` function
- [ ] Implement `discover_subtype()` helper
- [ ] Use `repo_root()` for path resolution
- [ ] Compute repo-relative `rel_path` via `abs_path.strip_prefix(repo_root())`, skip deterministically if it fails (increment `skipped_outside_repo_root`)
- [ ] Sort by mtime DESC, path ASC (deterministic)
- [ ] Apply per-subtype scan limits (no starvation)
- [ ] Skip files outside scan horizon (age, size)
- [ ] Map SystemTime errors to io::Error (no unwrap/panic in discovery)

**Verification:**
- Unit test: Discover logs from mock directory (verify ordering)
- Unit test: Verify per-subtype limits (100 files, 100 MB each)
- Unit test: Verify age filtering (skip files older than 30 days)
- Unit test: Verify size filtering (skip files larger than 10 MB)
- Manual test: Create 200 runtime logs, verify only 100 indexed
- Manual test: Create 200 build logs, verify only 100 indexed (no starvation)

---

### **Phase 2: Live-Log Safe Read**

**Goal**: Implement conditional tail guard to prevent indexing partial trailing writes.

**Implementation:**

// LOCKED: Convert any SystemTimeError to io::ErrorKind::InvalidData (or Other) deterministically; do not change the function return type.
```rust
// Location: talkos-core/src/core/semantic_search/log_ingestion.rs (new file)

const TAIL_GUARD_SIZE: u64 = 1024;  // bytes
const RECENTLY_MODIFIED_THRESHOLD: u64 = 2_000;  // 2 seconds in milliseconds

pub fn safe_read_log(path: &Path) -> io::Result<(Vec<u8>, u64)> {
    let metadata = fs::metadata(path)?;
    let file_size = metadata.len();
    let mtime_ms = metadata
        .modified()
        .and_then(|t| t.duration_since(UNIX_EPOCH))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as u64;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        .as_millis() as u64;

    let is_recent = now_ms.saturating_sub(mtime_ms) <= RECENTLY_MODIFIED_THRESHOLD;

    // Read full file (size bounded by discovery)
    let mut file = File::open(path)?;
    let mut buffer = Vec::with_capacity(file_size as usize);
    file.read_to_end(&mut buffer)?;

    // Safe-end selection (LOCKED, newline-based, deterministic):
    let safe_end = if is_recent {
        let safe_region_end = buffer.len().saturating_sub(TAIL_GUARD_SIZE as usize);
        match buffer[..safe_region_end].iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => 0,  // No newline in guarded region → index nothing this pass
        }
    } else {
        match buffer.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => buffer.len(),  // No newline at all → index entire buffer
        }
    };

    buffer.truncate(safe_end);

    Ok((buffer, safe_end as u64))
}
```

**Tasks:**
- [ ] Create `log_ingestion.rs` module
- [ ] Implement `safe_read_log()` function
- [ ] Use `TAIL_GUARD_SIZE = 1024` constant
- [ ] Use `RECENTLY_MODIFIED_THRESHOLD = 2000` ms constant
- [ ] Conditional tail guard (only if mtime <= threshold)
- [ ] Truncate to last newline (safe-end)
- [ ] Return buffer + byte count
- [ ] Map SystemTime errors to io::Error (no unwrap/panic in safe_read_log)

**Verification:**
- Unit test: Read stable file (mtime > 2s) → full content
- Unit test: Read recent file (mtime <= 2s) → content minus tail guard
- Unit test: Verify safe-end = last newline position
- Unit test: File with no newlines and recent mtime → return empty buffer (safety first)
- Unit test: Stable file with no newlines → return full buffer

---

### **Phase 3: Log Chunking**

**Goal**: Implement error-block chunking with deterministic fallback.

**Implementation:** (See "Log Chunking Rules" section above for full code)

**Tasks:**

1. **Build log chunking**:
   - [ ] Parse build header with tolerant key-prefix scan (timestamp, command, cwd; order not assumed)
   - [ ] Extract error blocks (error: or error[E patterns)
   - [ ] Include up to 5 trailing lines after blank line
   - [ ] Deterministic fallback: Fixed blocks (200 lines)
   - [ ] **LOCKED**: Truncate oversize error blocks deterministically (never drop) - prefer byte cap, newline-safe end
   - [ ] Implement `truncate_chunk_deterministically()` helper function
   - [ ] Calculate byte offsets for each chunk

2. **Runtime log chunking**:
   - [ ] Parse timestamps from each line
   - [ ] Extract error blocks ([ERROR] or [PANIC] prefix)
   - [ ] **LOCKED**: Include ALL continuation lines (non-timestamped stack/backtrace) until next timestamped line or blank line
   - [ ] Fallback: Time windows only (30s)
   - [ ] **LOCKED**: Truncate oversize error blocks deterministically (never drop) - prefer byte cap, newline-safe end
   - [ ] Reuse `truncate_chunk_deterministically()` helper function
   - [ ] Calculate byte offsets for each chunk

3. **Timestamp extraction**:
   - [ ] Runtime: line -> filename -> mtime
   - [ ] Build: header -> filename -> mtime

**Verification:**
- Unit test: Chunk build log with 3 errors → 3 chunks
- Unit test: Chunk build log with no errors → fixed-block chunks
- Unit test: Verify error context (5 trailing lines after blank)
- Unit test: Chunk runtime log with 2 errors → 2 chunks
- Unit test: Chunk runtime log with no errors → time-window chunks
- **CRITICAL TEST**: Chunk oversize error block → verify truncation (not dropped) - max 10 KB, newline-safe end
- **CRITICAL TEST**: Verify truncation is deterministic (same oversize block → same truncated result)
- Unit test: Verify byte offsets match file positions

---

### **Phase 4: Chunk Metadata Population**

**Goal**: Populate required schema v4 metadata for all log chunks.

**Implementation:**

```rust
// Location: talkos-core/src/core/semantic_search/log_indexer.rs (new file)

use std::path::Path;

use crate::core::semantic_search::chunker::Chunk;
use crate::interprocess_communication::messages::SearchSource;

pub const CHUNKER_VERSION_LOG: &str = "logs_v1";

/// Deterministic chunk ID for log chunks (per ST-0801)
/// Format: blake3(source|subtype|path|byte_start|byte_end|CHUNKER_VERSION_LOG)
pub fn generate_log_chunk_id(
    source: &SearchSource,
    source_subtype: &str,
    path: &str,
    byte_start: u64,
    byte_end: u64,
) -> String {
    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source.db_str(),
        source_subtype,
        path,
        byte_start,
        byte_end,
        CHUNKER_VERSION_LOG
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())
}

pub fn build_log_chunk(
    chunk_text: &str,
    path_rel: &Path,  // MUST be repo-relative (".talkos/<path>")
    subtype: &str,    // "runtime" | "build"
    byte_start: u64,
    byte_end: u64,
    time_start_utc_ms: i64,
    time_end_utc_ms: i64,
    now_utc_ms: u64,  // index-time (not event-time)
) -> Result<Chunk, IndexError> {
    let source = SearchSource::Logs;
    let path = path_rel.to_string_lossy().to_string();

    let id = generate_log_chunk_id(&source, subtype, &path, byte_start, byte_end);

    let byte_start_i64: i64 = byte_start
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;
    let byte_end_i64: i64 = byte_end
        .try_into()
        .map_err(|_| IndexError::InvalidByteOffset)?;

    Ok(Chunk {
        id,
        source,
        workspace: "global".to_string(),
        path,
        start_line: 0,
        end_line: 0,
        text: chunk_text.to_string(),
        updated_at_ms: now_utc_ms,
        symbol_kind: None,
        symbol_name: None,
        module_path: None,
        time_start_utc_ms: Some(time_start_utc_ms),
        time_end_utc_ms: Some(time_end_utc_ms),
        source_subtype: Some(subtype.to_string()),
        byte_start: Some(byte_start_i64),
        byte_end: Some(byte_end_i64),
    })
}
```

**CRITICAL**: The `id` field is the **primary identity** for chunks. It is deterministic (same byte range → same ID) and stable across re-indexing. Any DB numeric row IDs are incidental and not used for identity.

**Tasks:**
- [ ] Create `log_indexer.rs` module
- [ ] Define `CHUNKER_VERSION_LOG = "logs_v1"` constant (canonical version string)
- [ ] Implement `generate_log_chunk_id()` function (blake3 hash, uses CHUNKER_VERSION_LOG)
- [ ] Implement `build_log_chunk()` helper (builds `Chunk` with required evidence fields)
- [ ] Generate deterministic `id` (blake3 of source|subtype|path|byte_start|byte_end|version)
- [ ] **LOCKED**: Set `source = SearchSource::Logs` and use `SearchSource::db_str()` mapping for DB `chunks.source`
- [ ] Set `source_subtype = "runtime"` or `"build"`
- [ ] Set `workspace = "global"` (ALWAYS for logs)
- [ ] Set `time_start_utc_ms` / `time_end_utc_ms` (event time)
- [ ] Set `byte_start` / `byte_end` (file positions)
- [ ] Set `start_line = 0` / `end_line = 0` (ALWAYS for logs)
- [ ] Ensure `CHUNKER_VERSION_LOG` participates in chunk ID generation (version bump forces reindex via new IDs)

**Verification:**
- Unit test: Verify deterministic chunk ID generation (same inputs → same ID)
- Unit test: Verify chunk ID format (64-character blake3 hex string)
- Unit test: Verify chunk ID includes all required components (source|subtype|path|byte_start|byte_end|version)
- Unit test: Verify all required fields populated
- **CRITICAL TEST**: Verify DB stores `chunks.source = "logs"` (lowercase) for log chunks
- Unit test: Verify workspace = "global" for all logs
- Unit test: Verify line numbers = 0/0 for all logs
- Unit test: Verify timestamps are event time (not index time)
- Unit test: Verify same byte range → same chunk ID (deterministic)
- Unit test: Verify different byte range → different chunk ID

---

### **Phase 5: Index Pipeline Integration**

**Goal**: Wire log discovery → safe read → chunking → vectorization → storage.

**Implementation:**

```rust
// Location: talkos-core/src/core/semantic_search/mod.rs

pub async fn index_logs() -> Result<usize, IndexError> {
    let config = LogDiscoveryConfig::default();
    let discovered = discover_logs(&config)?;

    let mut indexed_count = 0;

    let mut skipped_non_utf8 = 0u64;
    let now_utc_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| IndexError::TimeError)?  // deterministic mapping
        .as_millis() as u64;

    for log in discovered {
        // LOCKED: Use absolute path for I/O, repo-relative path for IDs/metadata
        let abs_path = &log.abs_path;
        let rel_path = &log.rel_path;

        // Safe read (conditional tail guard)
        let (content, _byte_count) = safe_read_log(abs_path)?;

        // LOCKED: Validate UTF-8, skip if invalid (never use from_utf8_lossy)
        match std::str::from_utf8(&content) {
            Ok(_) => {
                // Valid UTF-8 - proceed with chunking
            }
            Err(_) => {
                skipped_non_utf8 += 1;
                debug!("Skipping non-UTF-8 log file: {:?}", abs_path);
                continue;  // Skip this file
            }
        }

        // Chunk based on subtype (pass byte buffer - UTF-8 already validated)
        let (chunks, build_header_ts_opt) = match log.subtype.as_str() {
            "runtime" => (chunk_runtime_log(&content), None),
            "build" => {
                // Parse header for timestamp (UTF-8 already validated)
                let content_str = std::str::from_utf8(&content).unwrap();
                let header_timestamp = parse_build_header(content_str);
                (
                    chunk_build_log(&content, header_timestamp.unwrap_or(log.mtime_ms)),
                    header_timestamp,
                )
            },
            _ => continue,  // Unknown subtype
        };

        // Populate metadata and store
        let filename = Path::new(rel_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(rel_path);

        for chunk in chunks {
            let (time_start, time_end) = resolve_log_chunk_times(
                &log.subtype,
                &chunk.text,
                filename,
                log.mtime_ms,
                build_header_ts_opt,
            );

            let chunk_metadata = build_log_chunk(
                &chunk.text,
                Path::new(rel_path),
                &log.subtype,
                chunk.byte_start,
                chunk.byte_end,
                time_start,
                time_end,
                now_utc_ms,
            )?;

            // Vectorize
            let embedding = vectorize_text(&chunk.text).await?;

            // Store chunk + vector (uses DB upsert - deduplication handled by deterministic chunk_id)
            // INSERT OR REPLACE / ON CONFLICT UPDATE based on chunk_id (primary key)
            store_chunk_with_vector(&chunk_metadata, &embedding)?;

            indexed_count += 1;
        }
    }

    Ok(indexed_count)
}
```

**Tasks:**
- [ ] Implement `index_logs()` function
- [ ] Wire discovery → safe read → chunking → vectorization → storage
- [ ] **LOCKED**: Validate UTF-8 after safe-read using `std::str::from_utf8(&buffer)`, skip file if invalid
- [ ] Skip non-UTF-8 files with deterministic counter increment + debug log message
- [ ] Handle runtime and build subtypes separately
- [ ] Use `resolve_log_chunk_times()` to enforce line/header -> filename -> mtime priority
- [ ] Call vectorizer for each chunk
- [ ] Store chunk + vector in database (use DB upsert - INSERT OR REPLACE / ON CONFLICT UPDATE based on chunk_id)
- [ ] **No "already indexed" skip rule**: Rely on deterministic chunk IDs + DB upsert for deduplication
- [ ] Skip chunks deterministically on byte offset overflow (from `build_log_chunk()` conversion)
- [ ] Return count of indexed chunks

**Verification:**
- Integration test: Index mock logs → verify chunks stored correctly
- Integration test: Verify metadata fields (source, subtype, workspace, timestamps, byte offsets)
- Integration test: Verify vectors stored and linked to chunks
- **CRITICAL TEST**: Index log file with invalid UTF-8 → verify file is skipped (not indexed)
- **CRITICAL TEST**: Verify non-UTF-8 skip counter increments deterministically
- Integration test: Re-index same logs → verify deduplication works (same chunk_id → upsert, not duplicate rows)
- Manual test: Run `index_logs()` on real logs → verify search works

---

### **Phase 6: End-to-End Verification**

**Goal**: Verify `logs:"panic"` scope returns only log chunks with correct metadata.

**Tests:**

1. **Scope filtering**:
   - Create 3 code chunks, 3 doc chunks, 3 log chunks
   - Search `logs:"panic"` → only log chunks returned
   - Search `code:"panic"` → only code chunks returned
   - Search `"panic"` → only code+docs chunks returned (default behavior; logs are opt-in via `logs:`)

2. **Metadata verification**:
   - Index log with error
   - Retrieve chunk
   - Verify DB stores `chunks.source = "logs"` (lowercase) for log chunks (via `SearchSource::db_str()` mapping)
   - Verify `source_subtype = "runtime"` or `"build"`
   - Verify `workspace = "global"`
   - Verify `time_start_utc_ms` and `time_end_utc_ms` are set
   - Verify `byte_start` and `byte_end` are set
   - Verify `start_line = 0` and `end_line = 0`

3. **Live-log safety**:
   - Create log file with partial trailing write
   - Index immediately (mtime <= 2s)
   - Verify partial trailing write NOT indexed (tail guard applied)
   - Wait 3 seconds, re-index
   - Verify full content indexed (tail guard NOT applied)

4. **Error handling**:
   - Index runtime log with no errors → verify time-window chunks created (30s windows)
   - Index empty log → verify no chunks created
   - Index corrupted log → verify graceful skip (no crash)

5. **Re-indexing and deduplication**:
   - Index a log file → note chunk IDs
   - Re-index the same log file → verify same chunk IDs generated
   - Verify DB upsert works (no duplicate rows, existing chunks updated)
   - Verify deterministic chunk IDs enable automatic deduplication

**Verification:**
- Integration test: All scope filtering tests pass
- Integration test: All metadata verification tests pass
- Integration test: Live-log safety test passes
- Integration test: Error handling tests pass
- Integration test: Re-indexing and deduplication test passes (same chunk_id → upsert, no duplicates)
- Manual test: `/search logs:"panic"` returns relevant error blocks
- Manual test: `/search logs:"build failed"` returns build error chunks

---

## ✅ Acceptance Criteria (ST-0802)

**This implementation is complete when:**

1. ✅ **Logs are discovered, chunked, vectorized, and stored** in the existing semantic index store
2. ✅ **`logs:"panic"` scope returns ONLY log chunks** (code/docs excluded when scoped)
3. ✅ **Log chunks include required schema v4 metadata**:
   - `time_start_utc_ms` / `time_end_utc_ms` (event time, not index time)
   - `source_subtype` (`runtime|build`)
   - `byte_start` / `byte_end` (precise evidence + stable identity)
   - `workspace = "global"` (always, for all logs)
   - `start_line / end_line = 0 / 0` (byte offsets are source of truth)
4. ✅ **Live-log safety is enforced** (conditional tail guard when mtime <= 2s, safe-end at last newline)
5. ✅ **Discovery is deterministic** (mtime DESC, path ASC) with per-subtype scan limits
6. ✅ **No regressions to code/docs indexing behavior**

**Quick Test (End-to-End):**
1. Start TalkOS shell (creates runtime logs per ST-0801.5)
2. Trigger an error (e.g., invalid command)
3. Exit shell
4. Run indexer: `index_logs()`
5. Search: `/search logs:"error"`
6. Verify:
   - Result includes error message from runtime log
   - Chunk has DB `source = "logs"` (via `SearchSource::db_str()` mapping)
   - Chunk has `source_subtype = "runtime"`
   - Chunk has `workspace = "global"`
   - Chunk has non-zero `time_start_utc_ms`, `time_end_utc_ms`
   - Chunk has non-zero `byte_start`, `byte_end`
   - Chunk has `start_line = 0`, `end_line = 0`

---

## 🚀 Next Steps

After ST-0802 completion:

1. **ST-0803** — Implement history JSONL indexing (similar pipeline for shell history)
2. **ST-0804** — Add time-range filtering (extend SearchScope, update SQL)
3. **ST-0890** — End-to-end acceptance: "why did the build fail earlier?" works

---

## 📋 Implementation Checklist

### **SearchSource::Logs Wiring**
- [ ] Verify `SearchSource::Logs` enum variant exists (ST-0601)
- [ ] Verify `SearchScope` struct exists with `sources` field (ST-0601)
- [ ] Verify `SearchRequest` has `scope: SearchScope` field (ST-0601)
- [ ] Implement shell scope parsing for `logs:"panic"` prefix
- [ ] Set `scope.sources = Some(vec![SearchSource::Logs])` when parsing `logs:`
- [ ] Verify core filtering by `scope.sources` works (test with Logs variant)
- [ ] **ASCII-ONLY**: All error messages use ASCII (no Unicode/emoji)

### **Log Discovery**
- [ ] Create `LogDiscoveryConfig` struct with defaults
- [ ] Implement `discover_logs()` function
- [ ] Discover runtime logs separately (`.talkos/logs/runtime/`)
- [ ] Discover build logs separately (`.talkos/logs/build/`)
- [ ] Use `repo_root()` for path resolution (CWD-independent)
- [ ] Sort by mtime DESC, path ASC (deterministic ordering)
- [ ] Apply per-subtype scan limits (100 files, 100 MB each)
- [ ] Skip files outside scan horizon (age > 30 days, size > 10 MB)
- [ ] Map SystemTime errors to io::Error (no unwrap/panic in discovery)

### **Live-Log Safe Read**
- [ ] Implement `safe_read_log()` function
- [ ] Conditional tail guard (only if mtime <= 2s)
- [ ] Use `TAIL_GUARD_SIZE = 1024` constant
- [ ] Use `RECENTLY_MODIFIED_THRESHOLD = 2000` ms constant
- [ ] Truncate to last newline (safe-end)
- [ ] Return buffer + byte count
- [ ] Map SystemTime errors to io::Error (no unwrap/panic in safe_read_log)

### **Log Chunking**
- [ ] **CRITICAL**: Implement `build_line_offset_table()` function (byte buffer → line start offsets)
- [ ] **CRITICAL**: Implement `line_range_to_byte_range()` conversion function
- [ ] Implement build log chunking (error blocks + fixed-block fallback)
- [ ] Parse build header with tolerant key-prefix scan (timestamp, command, cwd; order not assumed)
- [ ] Find error blocks using line indices (NOT byte offsets yet)
- [ ] Include up to 5 trailing lines after blank line
- [ ] Implement runtime log chunking (error blocks + time-window fallback)
- [ ] Parse timestamps from runtime log lines
- [ ] Find error blocks using line indices ([ERROR] or [PANIC] prefix)
- [ ] **LOCKED**: Include ALL continuation lines (non-timestamped) until next timestamped line or blank line
   - [ ] Deterministic fallback: Time windows only (30s)
- [ ] **LOCKED**: Implement `truncate_chunk_deterministically()` helper function (prefer byte cap, newline-safe end)
- [ ] **LOCKED**: Truncate oversize error blocks deterministically (never drop) - apply to both build and runtime chunking
- [ ] **LOCKED WORKFLOW**: Build offset table → find line ranges → convert to byte ranges → extract text
- [ ] **VERIFY**: All byte offsets computed from offset table (NOT from string operations)

### **Timestamp Extraction**
- [ ] Runtime: line -> filename -> mtime
- [ ] Build: header -> filename -> mtime
- [ ] **LOCKED**: Runtime line timestamps are LOCAL -> UTC ms; filename timestamps are LOCAL -> UTC ms; build header timestamps are explicit UTC; mtime is ingest fallback (runtime/build only)

### **Chunk Metadata Population**
- [ ] Implement `generate_log_chunk_id()` function (blake3 hash)
- [ ] Implement `build_log_chunk()` helper (builds `Chunk` with required evidence fields)
- [ ] Generate deterministic `id` (blake3 of source|subtype|path|byte_start|byte_end|version)
- [ ] **CRITICAL**: `id` is PRIMARY IDENTITY (not DB row ID)
- [ ] **LOCKED**: Set `source = SearchSource::Logs` and DB `chunks.source` uses `SearchSource::db_str()` mapping
- [ ] Set `source_subtype = "runtime"` or `"build"`
- [ ] Set `workspace = "global"` (ALWAYS for logs)
- [ ] Set `time_start_utc_ms` / `time_end_utc_ms` (event time, not index time)
- [ ] Set `byte_start` / `byte_end` (file positions)
- [ ] Convert byte offsets to i64 with checked conversion; on overflow, skip chunk deterministically
- [ ] Set `start_line = 0` / `end_line = 0` (ALWAYS for logs)
- [ ] Ensure `CHUNKER_VERSION_LOG` participates in chunk ID generation (version bump forces reindex via new IDs)

### **Index Pipeline**
- [ ] Implement `index_logs()` function
- [ ] Wire discovery → safe read → chunking → vectorization → storage
- [ ] **LOCKED**: Validate UTF-8 after safe-read using `std::str::from_utf8(&buffer)`, skip file if invalid
- [ ] Skip non-UTF-8 files with deterministic counter increment + debug log message
- [ ] Never use `from_utf8_lossy` (would silently corrupt binary data)
- [ ] Handle runtime and build subtypes separately
- [ ] Use `resolve_log_chunk_times()` to enforce line/header -> filename -> mtime priority
- [ ] Call vectorizer for each chunk
- [ ] Store chunk + vector in database (use DB upsert - INSERT OR REPLACE / ON CONFLICT UPDATE based on chunk `id`)
- [ ] **No "already indexed" skip rule**: Rely on deterministic chunk IDs + DB upsert for deduplication
- [ ] Skip chunks deterministically on byte offset overflow (from `build_log_chunk()` conversion)
- [ ] Return count of indexed chunks

### **Testing**
- [ ] Unit test: Shell scope parsing (`logs:"panic"` → scope = Logs)
- [ ] Unit test: Core filtering (scope = Logs → only log chunks)
- [ ] Unit test: Log discovery (mtime DESC, path ASC ordering)
- [ ] Unit test: Per-subtype scan limits (no starvation)
- [ ] Unit test: Safe read with tail guard (mtime <= 2s)
- [ ] Unit test: Safe read without tail guard (mtime > 2s)
- [ ] Unit test: `build_line_offset_table()` correctness (various newline patterns)
- [ ] Unit test: `line_range_to_byte_range()` correctness (edge cases: first/last line, EOF)
- [ ] Unit test: Byte offset determinism (same content → same offsets)
- [ ] Unit test: Build log chunking (error blocks + fallback)
- [ ] Unit test: Runtime log chunking (error blocks + time windows)
- [ ] **CRITICAL TEST**: Oversize error block truncation (build logs) - verify truncation, not drop
- [ ] **CRITICAL TEST**: Oversize error block truncation (runtime logs) - verify truncation, not drop
- [ ] **CRITICAL TEST**: Truncation determinism (same oversize block → same truncated result)
- [ ] **CRITICAL TEST**: Truncation newline-safe (ends at complete line, not mid-line)
- [ ] **CRITICAL TEST**: Verify byte offsets match actual file positions (extract and compare)
- [ ] Unit test: Timestamp extraction priority (runtime: line → filename → mtime; build: header → filename → mtime)
- [ ] Unit test: Chunk metadata population (all required fields)
- [ ] **CRITICAL TEST**: Chunk ID determinism (same byte range → same ID)
- [ ] **CRITICAL TEST**: Chunk ID format (64-char blake3 hex string)
- [ ] **CRITICAL TEST**: Chunk ID includes all components (source|subtype|path|bytes|version)
- [ ] Integration test: End-to-end indexing (logs → chunks → vectors → search)
- [ ] Integration test: Scope filtering (`logs:"panic"` returns only logs)
- [ ] Integration test: Live-log safety (tail guard prevents partial writes)
- [ ] Integration test: Re-indexing same log → same chunk IDs (idempotent) → DB upsert handles deduplication
- [ ] **CRITICAL TEST**: Index log file with invalid UTF-8 → verify file is skipped (not indexed)
- [ ] **CRITICAL TEST**: Verify non-UTF-8 skip counter increments deterministically
- [ ] Manual test: `/search logs:"panic"` returns relevant error blocks
- [ ] **CRITICAL TEST**: Verify `workspace = "global"` for all log chunks
- [ ] **CRITICAL TEST**: Verify `start_line = 0` and `end_line = 0` for all log chunks
- [ ] **CRITICAL TEST**: Verify `chunk_id` is used for deduplication (not DB row ID)
- [ ] **CRITICAL TEST**: UTF-8 boundary handling - truncate at multi-byte char boundary without corruption
- [ ] **CRITICAL TEST**: DST edge cases - spring forward (gap) and fall back (ambiguous) timestamp conversion
- [ ] **CRITICAL TEST**: Workspace enforcement - DB query: `SELECT COUNT(*) FROM chunks WHERE source='logs' AND workspace != 'global'` returns 0

---

## 🎯 Success Metrics

- **Scoping works correctly**: `logs:"panic"` returns only log chunks (code/docs excluded)
- **Required metadata present**: All log chunks have timestamps, byte offsets, subtype, workspace
- **Workspace always global**: `workspace = "global"` for 100% of log chunks
- **Line numbers always zero**: `start_line = 0` and `end_line = 0` for 100% of log chunks
- **Live-log safety**: Tail guard prevents indexing partial trailing writes
- **Deterministic discovery**: Same logs, same order (mtime DESC, path ASC)
- **No starvation**: Runtime and build logs each get 100 files, 100 MB budget
- **Error chunking works**: Error blocks extracted correctly (with context)
- **Fallback works**: Time windows only (30s) when no errors
- **No regressions**: Code/docs indexing behavior unchanged
- **Search quality**: `logs:"panic"` returns relevant error blocks near top
- **Ready for ST-0803**: Pipeline proven, can be reused for history JSONL

---

**This plan is the authoritative guide for implementing log indexing in M5.**
