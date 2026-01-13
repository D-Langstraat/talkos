# ST-0703 Implementation Plan: Reindex Rust Code with AST Chunker

**Status**: ✅ COMPLETE (Order 1 + Order 2)
**Milestone**: M4 - Rust AST Chunking
**Size**: M
**Dependencies**: ✅ ST-0701/ST-0702 (complete), ST-0207

**Note**: Prereqs are DONE: schema v3 with symbol columns, `CHUNKER_VERSION_LINE/AST`, Tree-sitter AST chunker, symbol metadata flowing through `Chunk`/`insert_chunk`.

---

## 🔧 Execution Guide (for AI IDE assistant)
- Schema is already v3 with symbol columns; use `open_database()` and existing chunker/version constants.
- Reuse chunking/vectorization from ST-0701: AST chunks carry metadata/AST version; line chunks stay on LINE version for fallbacks.
- When deleting, `path LIKE '%.rs'` is correct; also clear matching `.rs` rows from `files` to force fresh mtime/size tracking before re-upserting.
- Derive module paths by stripping workspace prefix and leading `src/`; keep existing helper logic.
- Use the pinned fixture for acceptance symbols (no runtime `rg`).
- Run determinism checks: reindex twice and compare chunk fingerprints; expect low fallback rate with Tree-sitter.

---

## ⚠️ Tree-sitter Advantage for Reindexing

**Error Tolerance**: Tree-sitter's error-tolerant parsing means reindexing is **more robust** than with `syn`:
- Files with syntax errors still produce AST chunks (partial AST)
- Fallback to line chunker happens **very rarely** (only when NO items found)
- Higher success rate → more chunks with symbol metadata

**Result**: Expect **95%+** of `.rs` files to successfully use AST chunker (vs. potentially 70-80% with `syn`).

---

## Overview

**Goal**: Add a targeted "reindex Rust" path that wipes and rebuilds only the Code `.rs` portion of the semantic index so every Rust chunk is regenerated using the AST chunker and carries symbol metadata (kind/name/module_path) where available.

**Problem**: Incremental (mtime-based) indexing produces "mixed-era" indexes, where unchanged Rust files keep legacy line-slice chunks while newer files get AST chunks.

**Solution**: Force-refresh **only** `.rs` code chunks, leaving `.md` docs indexing completely unchanged.

**DoD**: After running the reindex mode, **all `.rs` chunks** are regenerated using AST-first policy (with symbol metadata populated when available); fallback to line chunker only when needed. `.md` chunks remain produced by the existing doc chunker.

**Quick Test**: Use pinned fixture `tests/fixtures/st_0703_symbols.json` (no runtime `rg`). Compare before/after: verify top-3 includes expected paths and ≥90% of Rust chunks have symbol metadata in the database.

---

## Current State Analysis

### ✅ Infrastructure from Previous Stages

1. **AST Chunker with Symbol Metadata** (ST-0701 - merged with ST-0702)
   - Uses **Tree-sitter** to parse `.rs` files (error-tolerant!)
   - Extracts top-level items via **root-anchored** Tree-sitter queries
   - Populates symbol metadata (kind, name, module_path) immediately
   - Falls back to line chunker only when NO items found (very rare with Tree-sitter)
   - Uses chunker version `"mvp_ast_v1"` (constant in `database.rs`)
   - `chunks` table has `symbol_kind`, `symbol_name`, `module_path` columns
   - Line chunks have `NULL` metadata (backward compatible)

3. **Incremental Reindex** (ST-0207)
   - `files` table tracks `mtime_ns` and `size_bytes`
   - Only reindexes changed files
   - **Problem**: Unchanged files retain old chunker version

4. **File Discovery** (ST-0202)
   - `walk_index_roots()` returns `Vec<FileToIndex>`
   - Can filter by extension (`.rs`, `.md`)

---

## The "Mixed-Era Index" Problem

### Scenario
1. **Initial index** (before ST-0701): All `.rs` files chunked with line chunker
   - Chunks have no symbol metadata
   - Chunker version: `"mvp_line_v1"`

2. **ST-0701 deployed**: New/changed `.rs` files use AST chunker
   - New chunks have symbol metadata
   - Chunker version: `"mvp_ast_v1"`

3. **Unchanged `.rs` files**: Still have line chunks (ST-0207 skips them)
   - No symbol metadata
   - Chunker version: `"mvp_line_v1"`

### Result
- **Mixed-era index**: Some `.rs` files have AST chunks, others have line chunks
- **Unpredictable results**: Symbol queries may miss exact items in unchanged files
- **No migration path**: User can't force a full refresh

---

## What We Need to Build

### 1. Reindex Mode Flag (NEW)

**Goal**: Add a CLI flag to trigger Rust code reindex.

**Proposed Syntax**:
```bash
$ ./talkos-shell --reindex-code
```

**Alternative Names** (for discussion):
- `--force-reindex-rust`
- `--refresh-code-index`
- `--rebuild-ast-chunks`

**Implementation** (in `main.rs`):
```rust
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "talkos-shell")]
#[command(about = "Talkos Smart Terminal")]
struct Cli {
    /// Reindex all Rust code using AST chunker (ST-0703)
    #[arg(long)]
    reindex_code: bool,

    // ... other flags ...
}

fn main() {
    let cli = Cli::parse();

    if cli.reindex_code {
        println!("Reindexing Rust code with AST chunker...");
        if let Err(e) = reindex_rust_code() {
            eprintln!("Reindex failed: {}", e);
            std::process::exit(1);
        }
        println!("Reindex complete!");
        std::process::exit(0);
    }

    // ... normal shell startup ...
}
```

---

### 2. Reindex Rust Code Function (NEW)

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (new module)

**Function Signature**:
```rust
/// Reindex all Rust code files using AST chunker (ST-0703)
///
/// This function:
/// 1. Identifies all `.rs` chunks in the database (source=Code, path LIKE '%.rs')
/// 2. Deletes those chunks (vectors cascade via FK with PRAGMA foreign_keys=ON; verify FK enabled or delete vectors explicitly)
/// 3. Deletes file metadata to force fresh mtime tracking
/// 4. Rediscovers all `.rs` files via walk_index_roots()
/// 5. Chunks each `.rs` file using AST chunker (with fallback to line chunker)
/// 6. Vectorizes and upserts chunks back into database
/// 7. Updates file metadata (mtime_ns, size_bytes)
///
/// Note: Relies on FK cascade delete (PRAGMA foreign_keys=ON is set in open_database()).
/// .md docs are completely untouched by this operation.
///
/// # Returns
/// - Ok(ReindexStats) on success
/// - Err(String) on failure
pub fn reindex_rust_code() -> Result<ReindexStats, String>;

#[derive(Debug)]
pub struct ReindexStats {
    /// Number of .rs chunks deleted
    pub chunks_deleted: usize,
    /// Number of .rs files discovered
    pub files_discovered: usize,
    /// Number of .rs files successfully chunked
    pub files_chunked: usize,
    /// Number of .rs files that fell back to line chunker
    pub files_fallback: usize,
    /// Number of .rs files that failed to chunk (errors)
    pub files_failed: usize,
    /// Number of new chunks created
    pub chunks_created: usize,
    /// Number of chunks with symbol metadata
    pub chunks_with_metadata: usize,
}
```

**Implementation**:
```rust
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::{walk_index_roots, IndexConfig};
use crate::core::semantic_search::chunker::chunk_file;
use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::SearchSource;

pub fn reindex_rust_code() -> Result<ReindexStats, String> {
    let mut stats = ReindexStats {
        chunks_deleted: 0,
        files_discovered: 0,
        files_chunked: 0,
        files_fallback: 0,
        files_failed: 0,
        chunks_created: 0,
        chunks_with_metadata: 0,
    };

    // Step 1: Open database
    let mut conn = database::open_database()
        .map_err(|e| format!("Failed to open database: {}", e))?;

    // Step 2: Delete all .rs chunks (source='code' AND path LIKE '%.rs')
    println!("Deleting existing Rust chunks...");
    stats.chunks_deleted = delete_rust_chunks(&conn)?;
    println!("Deleted {} Rust chunks", stats.chunks_deleted);

    // Step 2b: Delete .rs file metadata to force fresh mtimes/sizes on reindex
    conn.execute(
        "DELETE FROM files WHERE source = 'code' AND path LIKE '%.rs'",
        [],
    )
    .map_err(|e| format!("Failed to delete Rust file metadata: {}", e))?;

    // Step 3: Discover all .rs files
    println!("Discovering Rust files...");
    let config = IndexConfig::default_mvp();
    let walk_result = walk_index_roots(&config)
        .map_err(|e| format!("Failed to walk index roots: {}", e))?;

    let rs_files: Vec<_> = walk_result
        .files_to_index
        .into_iter()
        .filter(|f| f.source == SearchSource::Code && f.path_rel.ends_with(".rs"))
        .collect();

    stats.files_discovered = rs_files.len();
    println!("Discovered {} Rust files", stats.files_discovered);

    // Step 4: Chunk, vectorize, and upsert each .rs file
    println!("Reindexing Rust files...");
    for (i, file) in rs_files.iter().enumerate() {
        if i % 10 == 0 {
            println!("  Progress: {}/{}", i, stats.files_discovered);
        }

        // Chunk file (AST with fallback to line chunker); skip on error instead of aborting whole run
        let chunks = match chunk_file(file) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[ERROR] Failed to chunk {}: {}", file.path_rel, e);
                stats.files_failed += 1;
                continue;
            }
        };

        if chunks.is_empty() {
            eprintln!("[WARN] No chunks for {}", file.path_rel);
            continue;
        }

        // Check if any chunks lack symbol metadata (indicating fallback)
        let has_metadata = chunks
            .iter()
            .any(|c| c.symbol_kind.is_some() || c.symbol_name.is_some() || c.module_path.is_some());
        if !has_metadata {
            stats.files_fallback += 1;
        }

        stats.files_chunked += 1;

        // Vectorize and insert chunks
        let mut chunk_ids = Vec::new();
        for chunk in &chunks {
            // Vectorize
            let vector = vectorize_text(&chunk.text);

            // Insert chunk (ST-0701: accepts pre-computed chunk ID)
            let chunk_id = database::insert_chunk(
                &conn,
                &chunk.id,  // ← Pre-computed by AST chunker (ST-0701)
                &chunk.source,
                &chunk.workspace,
                &chunk.path,
                chunk.start_line,
                chunk.end_line,
                &chunk.text,
                chunk.symbol_kind.as_deref(),
                chunk.symbol_name.as_deref(),
                chunk.module_path.as_deref(),
            )
            .map_err(|e| format!("Failed to insert chunk: {}", e))?;

            // Insert vector
            database::insert_vector(&conn, &chunk_id, VECTOR_DIMS, &vector, VECTOR_VERSION)
                .map_err(|e| format!("Failed to insert vector: {}", e))?;

            chunk_ids.push(chunk_id);
            stats.chunks_created += 1;

            if chunk.symbol_kind.is_some() {
                stats.chunks_with_metadata += 1;
            }
        }

        // Update file metadata (mtime, size)
        database::upsert_file_metadata(
            &conn,
            &file.source,
            &file.workspace,
            &file.path_rel,
            file.mtime_ns,
            file.size_bytes,
        )
        .map_err(|e| format!("Failed to update file metadata: {}", e))?;
    }

    println!("Reindex complete!");
    println!("  Chunks deleted: {}", stats.chunks_deleted);
    println!("  Files discovered: {}", stats.files_discovered);
    println!("  Files chunked: {}", stats.files_chunked);
    println!("  Files fell back to line chunker: {}", stats.files_fallback);
    println!("  Files failed to chunk: {}", stats.files_failed);
    println!("  Chunks created: {}", stats.chunks_created);
    println!("  Chunks with symbol metadata: {}", stats.chunks_with_metadata);

    Ok(stats)
}

/// Delete all Rust chunks (source='code' AND path LIKE '%.rs')
fn delete_rust_chunks(conn: &Connection) -> Result<usize, String> {
    let deleted = conn
        .execute(
            r#"
            DELETE FROM chunks
            WHERE source = 'code' AND path LIKE '%.rs'
            "#,
            [],
        )
        .map_err(|e| format!("Failed to delete Rust chunks: {}", e))?;

    Ok(deleted)
}
```

---

### 3. Determinism Checks (NEW)

**Goal**: Ensure reindex is deterministic (same input → same output).

**Checks**:
1. **Stable ordering**: Chunks are inserted in the same order every time
2. **No duplicates**: Each chunk ID appears exactly once
3. **Fallback safety**: Parse failures don't crash, they fall back gracefully

**Implementation**:
```rust
/// Verify deterministic reindex (for testing)
pub fn verify_deterministic_reindex() -> Result<(), String> {
    // Run reindex twice
    let stats1 = reindex_rust_code()?;
    let ids1 = fetch_chunk_fingerprint()?; // sorted Vec<(id, start, end, kind, name, module)>

    let stats2 = reindex_rust_code()?;
    let ids2 = fetch_chunk_fingerprint()?;

    // Compare stats
    if stats1.chunks_created != stats2.chunks_created {
        return Err(format!(
            "Non-deterministic: first run created {} chunks, second run created {}",
            stats1.chunks_created, stats2.chunks_created
        ));
    }

    // Compare fingerprints
    if ids1 != ids2 {
        return Err("Non-deterministic: chunk fingerprints differ between runs".to_string());
    }

    println!("Determinism check passed: {} chunks", ids1.len());
    Ok(())
}

fn fetch_chunk_fingerprint() -> Result<Vec<(String, u32, u32, Option<String>, Option<String>, Option<String>)>, String> {
    let conn = database::open_database()
        .map_err(|e| format!("Failed to open database: {}", e))?;

    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, start_line, end_line, symbol_kind, symbol_name, module_path
            FROM chunks
            WHERE source = 'code' AND path LIKE '%.rs'
            ORDER BY id
            "#,
        )
        .map_err(|e| format!("Failed to prepare query: {}", e))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)? as u32,
                row.get::<_, i64>(2)? as u32,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| format!("Failed to query chunks: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to collect chunk fingerprints: {}", e))?;

    Ok(rows)
}
```

---

### 4. Before/After Acceptance Tests (NEW)

**Goal**: Verify that symbol-seeking searches return better results after reindex.

**Test Set**: 10 real symbols from the current repo, **pinned in a fixture** (no runtime `rg`). Maintain `tests/fixtures/st_0703_symbols.json` manually when the repo changes.

**Acceptance Approach (matches `tests/st_0703_reindex_acceptance.rs`)**:
- Scope search to Code only (`SearchScope { sources: Some(vec![Code]), ..Default::default() }`).
- Compare normalized paths: expected vs top-3 results; count exact-path hits (threshold: 8/10).
- DB coverage check: query chunks table and require ≥90% of Rust chunks have symbol metadata (symbol_kind OR symbol_name OR module_path non-null).
- Ignored by default; run explicitly after `--reindex-code`.

---

### 5. User-Facing Output (NEW)

**Goal**: Provide clear feedback during reindex.

**Example Output** (with Tree-sitter):
```bash
$ ./talkos-shell --reindex-code
Reindexing Rust code with AST chunker...

Deleting existing Rust chunks...
Deleted 1247 Rust chunks

Discovering Rust files...
Discovered 142 Rust files

Reindexing Rust files...
  Progress: 0/142
  Progress: 10/142
  Progress: 20/142
  ...
  Progress: 140/142

Reindex complete!
  Chunks deleted: 1247
  Files discovered: 142
  Files chunked: 142
  Files fell back to line chunker: 2  # ← Very low with Tree-sitter!
  Chunks created: 1389
  Chunks with symbol metadata: 1367  # ← 98.4% success rate!

✅ Rust code reindexed successfully!
```

**Note**: With Tree-sitter's error tolerance, expect <5% fallback rate (vs. potentially 20-30% with `syn`).

---

## Implementation Checklist

### Phase 1: Reindex Mode Setup
- [ ] Add `--reindex-code` flag to CLI (using `clap`)
- [ ] Create `reindex.rs` module
- [ ] Add module declaration in `lib.rs` or `mod.rs`
- [ ] Implement `reindex_rust_code()` function skeleton
- [ ] Ensure schema is at v3 (symbol columns) and chunker constants are present (from ST-0701)

### Phase 2: Chunk Deletion
- [ ] Implement `delete_rust_chunks()` function
- [ ] Test deletion on test database
- [ ] Verify vectors cascade delete with foreign_keys=ON, OR implement explicit vector delete before chunk delete

### Phase 3: Reindex Logic
- [ ] Discover `.rs` files via `walk_index_roots()`
- [ ] Filter for `source == Code && path.ends_with(".rs")`
- [ ] Chunk each file via `chunk_file()` (AST with fallback)
- [ ] Vectorize chunks
- [ ] Insert chunks and vectors
- [ ] Update file metadata

### Phase 4: Determinism Checks
- [ ] Implement `verify_deterministic_reindex()`
- [ ] Test stable ordering
- [ ] Test no duplicates
- [ ] Test parse failure fallback

### Phase 5: Acceptance Tests
- [ ] Use pinned fixture `tests/fixtures/st_0703_symbols.json` (maintain manually, no runtime `rg`)
- [ ] Implement `run_acceptance_tests()` function with DB coverage check
- [ ] Record before-reindex results (path hits + metadata coverage)
- [ ] Run reindex
- [ ] Record after-reindex results
- [ ] Verify 8/10 path hits + ≥90% DB metadata coverage

### Phase 6: User Feedback
- [ ] Add progress logging (every 10 files)
- [ ] Add stats summary at end
- [ ] Add success/failure messages

### Phase 7: Testing
- [ ] Test on empty database (no Rust chunks to delete)
- [ ] Test on mixed-era database (some line chunks, some AST chunks)
- [ ] Test on fully-AST database (idempotent reindex)
- [ ] Test determinism (run twice, compare results)
- [ ] **Test syntax error handling** (create .rs file with errors, verify AST chunks still created)
- [ ] Test that `.md` chunks are untouched

---

## Testing Strategy

### Unit Tests

```rust
#[test]
fn test_delete_rust_chunks() {
    let conn = create_test_db_with_mixed_chunks();

    // Insert some .rs and .md chunks
    insert_test_chunk(&conn, "code", "test.rs");
    insert_test_chunk(&conn, "docs", "test.md");

    // Delete Rust chunks
    let deleted = delete_rust_chunks(&conn).unwrap();
    assert_eq!(deleted, 1); // Only .rs chunk deleted

    // Verify .md chunk still exists
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM chunks WHERE source = 'docs'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_reindex_determinism() {
    // Run reindex twice
    let stats1 = reindex_rust_code().unwrap();
    let stats2 = reindex_rust_code().unwrap();

    // Same number of chunks created
    assert_eq!(stats1.chunks_created, stats2.chunks_created);
    assert_eq!(stats1.files_chunked, stats2.files_chunked);

    // Verify chunk IDs are identical
    verify_deterministic_reindex().unwrap();
}

#[test]
fn test_reindex_handles_syntax_errors() {
    // Create a .rs file with syntax errors
    let temp_file = create_file_with_content(
        "broken.rs",
        r#"
        fn valid_function() {
            println!("I'm valid");
        }

        fn broken( {
            // Missing parameter and closing paren
            println!("broken");
        }

        struct ValidStruct {
            field: i32,
        }
        "#
    );

    // Run reindex
    let stats = reindex_rust_code().unwrap();

    // Tree-sitter should still produce chunks (error-tolerant)
    // Should find at least the valid function and struct
    assert!(stats.chunks_created > 0);

    // Most chunks should have metadata (Tree-sitter handles errors)
    let metadata_percentage =
        (stats.chunks_with_metadata as f64 / stats.chunks_created as f64) * 100.0;
    assert!(metadata_percentage > 50.0,
        "Expected >50% chunks with metadata even with syntax errors, got {}%",
        metadata_percentage);
}
```

### Integration Tests (Manual)

**Test 1: Reindex on fresh database**
```bash
$ rm -rf .talkos/semantic_index
$ ./talkos-shell --build
$ ./talkos-shell --reindex-code
# Should reindex all .rs files
```

**Test 2: Reindex on mixed-era database**
```bash
# Simulate mixed-era by manually inserting line chunks
$ ./talkos-shell --reindex-code
# Should replace line chunks with AST chunks
```

**Test 3: Idempotent reindex**
```bash
$ ./talkos-shell --reindex-code
$ ./talkos-shell --reindex-code
# Should produce same results (deterministic)
```

**Test 4: .md files untouched**
```bash
$ ./talkos-shell --reindex-code
$ ./talkos-shell
talkos> /search docs:"semantic search"
# Should still return .md chunks (unchanged)
```

---

## Risk Analysis

### Low Risk ✅
- **Isolation**: Only touches `.rs` chunks, `.md` completely safe
- **Error Tolerance**: Tree-sitter handles syntax errors gracefully (major advantage!)
- **Fallback**: Very rare with Tree-sitter (only when NO items found)
- **Determinism**: Tree-sitter parsing is deterministic

### Medium Risk ⚠️
- **Long reindex time**: 100+ files may take minutes
  - **Mitigation**: Progress logging, batch operations
- **Database lock**: Reindex holds write lock
  - **Mitigation**: Run as separate command, not during active searches

### Testing Focus
- Determinism (run multiple times, verify same results)
- **Syntax error handling** (Tree-sitter should still produce chunks)
- Fallback behavior (very rare with Tree-sitter, but test edge cases)
- .md preservation (verify docs chunks unchanged)

---

## Acceptance Criteria (ST-0703)

1. ✅ `--reindex-code` flag triggers Rust reindex
2. ✅ All `.rs` chunks deleted and rebuilt with AST chunker
3. ✅ `.md` chunks completely untouched
4. ✅ Deterministic: running twice produces same results
5. ✅ **Syntax errors handled**: Files with errors still produce AST chunks (Tree-sitter tolerance)
6. ✅ Fallback very rare: <5% of files (Tree-sitter handles most errors)
7. ✅ 8/10 symbol queries return exact symbol in top 3 (acceptance test)
8. ✅ Chunks with symbol metadata: 95%+ (Tree-sitter advantage!)

---

## Timeline Estimate

- **Phase 1 (Reindex Mode Setup)**: 1-2 hours
- **Phase 2 (Chunk Deletion)**: 1 hour
- **Phase 3 (Reindex Logic)**: 3-4 hours
- **Phase 4 (Determinism Checks)**: 2 hours
- **Phase 5 (Acceptance Tests)**: 2-3 hours
- **Phase 6 (User Feedback)**: 1 hour
- **Phase 7 (Testing)**: 2-3 hours

**Total**: 12-16 hours (aligns with M size)

---

## Success Metrics

- **Correctness**: 100% of `.rs` chunks regenerated under AST-first policy (fallback to line chunker only when needed)
- **Determinism**: Running reindex twice produces identical results
- **Quality**: 8/10 symbol queries return exact symbol in top 3
- **Robustness**: Files with syntax errors still produce AST chunks (Tree-sitter advantage!)
- **Coverage**: 95%+ of chunks have symbol metadata (symbol_kind OR symbol_name OR module_path)
- **Safety**: .md chunks unchanged, parse failures handled gracefully; vector cleanup verified via FK cascade (foreign_keys=ON) or explicit delete if needed
