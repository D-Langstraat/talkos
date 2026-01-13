# ST-0703 Order 1: Core Reindex Implementation

**Status**: Ready to Implement
**Goal**: Implement basic `--reindex-code` functionality
**Deliverable**: You can run `./talkos-shell --reindex-code` and it successfully reindexes Rust files
**Size**: S-M (4-6 hours)

---

## 🔧 Execution Guide

**Prerequisites (✅ COMPLETE)**:
- Schema is already v3 with symbol columns (`symbol_kind`, `symbol_name`, `module_path`)
- Chunker version constants exist: `CHUNKER_VERSION_LINE`, `CHUNKER_VERSION_AST`
- `chunk_file()` uses AST chunker for `.rs` files with fallback to line chunker
- `insert_chunk()` accepts 10 parameters including symbol metadata
- `open_database()` sets `PRAGMA foreign_keys = ON`

**Implementation Steps**:
1. Add `--reindex-code` CLI flag using `clap`
2. Create `reindex.rs` module with `reindex_rust_code()` function
3. Implement deletion: chunks, then file metadata
4. Discover `.rs` files, chunk, vectorize, insert
5. Manual smoke test

---

## Phase 1: CLI Flag & Module Setup

### Tasks:
- [ ] Add `clap` dependency to `talkos-shell/Cargo.toml` (not present yet)
- [ ] Create CLI struct with `--reindex-code` flag in `main.rs`
- [ ] Create `talkos-core/src/core/semantic_search/reindex.rs`
- [ ] Add `pub mod reindex;` to `talkos-core/src/core/semantic_search/mod.rs`

### Implementation:

**File**: `talkos-shell/Cargo.toml`
```toml
[dependencies]
# ... existing deps ...
clap = { version = "4.4", features = ["derive"] }
```

**File**: `talkos-shell/src/main.rs` (add at top)
```rust
use clap::Parser;

#[derive(Parser)]
#[command(name = "talkos-shell")]
#[command(about = "TalkOS Smart Terminal")]
struct Cli {
    /// Reindex all Rust code using AST chunker (ST-0703)
    #[arg(long)]
    reindex_code: bool,
}

fn main() {
    let cli = Cli::parse();

    if cli.reindex_code {
        println!("Reindexing Rust code with AST chunker...");

        use talkos_core::core::semantic_search::reindex::reindex_rust_code;

        match reindex_rust_code() {
            Ok(stats) => {
                println!("✅ Reindex complete!");
                println!("  Chunks deleted: {}", stats.chunks_deleted);
                println!("  Files chunked: {}", stats.files_chunked);
                println!("  Chunks created: {}", stats.chunks_created);
                println!("  Chunks with metadata: {}", stats.chunks_with_metadata);
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("❌ Reindex failed: {}", e);
                std::process::exit(1);
            }
        }
    }

    // ... normal shell startup continues ...
}
```

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (create new file)
```rust
// Module stub - will be filled in Phase 2 & 3

use crate::core::semantic_search::database;

#[derive(Debug)]
pub struct ReindexStats {
    pub chunks_deleted: usize,
    pub files_discovered: usize,
    pub files_chunked: usize,
    pub files_fallback: usize,
    pub files_failed: usize,
    pub chunks_created: usize,
    pub chunks_with_metadata: usize,
}

pub fn reindex_rust_code() -> Result<ReindexStats, String> {
    // Will implement in Phase 2 & 3
    Ok(ReindexStats {
        chunks_deleted: 0,
        files_discovered: 0,
        files_chunked: 0,
        files_fallback: 0,
        files_failed: 0,
        chunks_created: 0,
        chunks_with_metadata: 0,
    })
}
```

---

## Phase 2: Chunk Deletion

### Tasks:
- [ ] Implement `delete_rust_chunks()` helper function
- [ ] Delete chunks (vectors cascade via FK)
- [ ] Delete file metadata to force fresh mtime tracking

### Implementation:

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (add)
```rust
use rusqlite::Connection;

/// Delete all Rust chunks (source='code' AND path LIKE '%.rs')
/// Note: Vectors cascade delete via FK if PRAGMA foreign_keys=ON (set in open_database())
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

**Update `reindex_rust_code()` function**:
```rust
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
    let conn = database::open_database()
        .map_err(|e| format!("Failed to open database: {}", e))?;

    // Step 2: Delete all .rs chunks (vectors cascade via FK if foreign_keys=ON)
    // Note: open_database() sets PRAGMA foreign_keys=ON
    println!("Deleting existing Rust chunks...");
    stats.chunks_deleted = delete_rust_chunks(&conn)?;
    println!("Deleted {} Rust chunks", stats.chunks_deleted);

    // Step 2b: Delete .rs file metadata to force fresh mtimes/sizes
    conn.execute(
        "DELETE FROM files WHERE source = 'code' AND path LIKE '%.rs'",
        [],
    )
    .map_err(|e| format!("Failed to delete Rust file metadata: {}", e))?;

    // Steps 3-5 in Phase 3...

    Ok(stats)
}
```

---

## Phase 3: Reindex Logic

### Tasks:
- [ ] Discover `.rs` files via `walk_index_roots()`
- [ ] Filter for `source == Code && path.ends_with(".rs")`
- [ ] Chunk each file via `chunk_file()` (AST with fallback)
- [ ] Vectorize chunks
- [ ] Insert chunks and vectors
- [ ] Update file metadata

### Implementation:

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (complete)
```rust
use crate::core::semantic_search::database;
use crate::core::semantic_search::indexer::{walk_index_roots, IndexConfig};
use crate::core::semantic_search::chunker::chunk_file;
use crate::core::semantic_search::vectorizer::{vectorize_text, VECTOR_DIMS, VECTOR_VERSION};
use crate::interprocess_communication::messages::SearchSource;
use rusqlite::Connection;

#[derive(Debug)]
pub struct ReindexStats {
    pub chunks_deleted: usize,
    pub files_discovered: usize,
    pub files_chunked: usize,
    pub files_fallback: usize,
    pub files_failed: usize,
    pub chunks_created: usize,
    pub chunks_with_metadata: usize,
}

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
    let conn = database::open_database()
        .map_err(|e| format!("Failed to open database: {}", e))?;

    // Step 2: Delete all .rs chunks (vectors cascade via FK if foreign_keys=ON)
    // Note: open_database() sets PRAGMA foreign_keys=ON
    println!("Deleting existing Rust chunks...");
    stats.chunks_deleted = delete_rust_chunks(&conn)?;
    println!("Deleted {} Rust chunks", stats.chunks_deleted);

    // Step 2b: Delete .rs file metadata to force fresh mtimes/sizes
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

        // Chunk file (AST with fallback); skip on error instead of aborting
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

        // Check if any chunks have symbol metadata (kind OR name OR module_path)
        let has_metadata = chunks
            .iter()
            .any(|c| c.symbol_kind.is_some() || c.symbol_name.is_some() || c.module_path.is_some());
        if !has_metadata {
            stats.files_fallback += 1;
        }

        stats.files_chunked += 1;

        // Vectorize and insert chunks
        for chunk in &chunks {
            // Vectorize
            let vector = vectorize_text(&chunk.text);

            // Insert chunk
            let chunk_id = database::insert_chunk(
                &conn,
                &chunk.id,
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

            stats.chunks_created += 1;

            // Count metadata: kind OR name OR module_path
            if chunk.symbol_kind.is_some() || chunk.symbol_name.is_some() || chunk.module_path.is_some() {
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

## Manual Smoke Test

After completing Phase 3, test the implementation:

```bash
# Build
cargo build

# Run reindex
./target/debug/talkos-shell --reindex-code

# Expected output:
# Reindexing Rust code with AST chunker...
# Deleting existing Rust chunks...
# Deleted N Rust chunks
# Discovering Rust files...
# Discovered M Rust files
# Reindexing Rust files...
#   Progress: 0/M
#   Progress: 10/M
#   ...
# Reindex complete!
#   Chunks deleted: N
#   Files discovered: M
#   Files chunked: ~M
#   Files fell back to line chunker: <5 (should be very low with Tree-sitter)
#   Files failed to chunk: 0 (ideally)
#   Chunks created: >N (more chunks than before)
#   Chunks with symbol metadata: >90% of chunks_created
# ✅ Reindex complete!
```

### Verify in Database:

```bash
sqlite3 ~/.talkos/semantic_index/index.db

# Check metadata coverage
SELECT
  COUNT(*) as total,
  SUM(CASE WHEN (symbol_kind IS NOT NULL OR symbol_name IS NOT NULL OR module_path IS NOT NULL) THEN 1 ELSE 0 END) as with_metadata,
  (SUM(CASE WHEN (symbol_kind IS NOT NULL OR symbol_name IS NOT NULL OR module_path IS NOT NULL) THEN 1 ELSE 0 END) * 100.0 / COUNT(*)) as coverage_percent
FROM chunks
WHERE source = 'code' AND path LIKE '%.rs';

# Should show ~90%+ coverage
```

### Test Search:

```bash
# Start shell normally
./target/debug/talkos-shell

talkos> /search code:"chunk_file"
# Should return results with symbol metadata visible in chunk text
```

---

## Success Criteria (Order 1)

- ✅ `./talkos-shell --reindex-code` runs without errors
- ✅ Stats show chunks deleted and recreated
- ✅ ≥90% of Rust chunks have symbol metadata in DB
- ✅ Fallback rate <5% (Tree-sitter advantage)
- ✅ Search returns results for known symbols
- ✅ `.md` chunks are untouched (verify count unchanged)

---

## Commit Point

Once smoke test passes, commit with message:
```
ST-0703 Order 1: Implement core --reindex-code functionality

- Add CLI flag --reindex-code using clap
- Create reindex.rs module with reindex_rust_code()
- Delete chunks and file metadata before reindex
- Discover, chunk, vectorize, insert all .rs files
- Error recovery: skip failed files, continue processing
- Stats tracking: chunks deleted/created, metadata coverage

Tested: Manual smoke test shows 90%+ metadata coverage
Next: Order 2 will add determinism checks and acceptance tests
```
