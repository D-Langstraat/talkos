# ST-0703 Order 2: Determinism & Acceptance Tests

**Status**: Ready to Implement
**Goal**: Add determinism verification and edge case testing
**Deliverable**: Production-ready reindex with comprehensive testing
**Size**: XS (2-3 hours)
**Prerequisites**: ✅ Order 1 complete (core reindex working, acceptance tests already passing)

---

## Overview

Order 1 delivered working `--reindex-code` with acceptance tests (✅ 10/10 path hits, 97% metadata coverage).

Order 2 adds:
- Determinism verification (same input → same output)
- Edge case testing (empty DB, idempotent reindex, .md preservation)

**Note**: Acceptance test suite was already implemented in Order 1 and is passing.

---

## Phase 4: Determinism Checks

### Goal
Ensure reindex produces identical results when run multiple times.

### Tasks:
- [ ] Implement `verify_deterministic_reindex()` function in `reindex.rs`
- [ ] Implement `fetch_chunk_fingerprint()` helper
- [ ] Create ignored test that calls `verify_deterministic_reindex()`
- [ ] Test: run reindex twice, compare fingerprints

### Implementation:

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (add)

**Note**: Place these helpers in `reindex.rs` next to `reindex_rust_code()` and reuse the existing `database` import from Order 1.

```rust
/// Verify deterministic reindex (for testing)
pub fn verify_deterministic_reindex() -> Result<(), String> {
    // Run reindex twice
    let stats1 = reindex_rust_code()?;
    let ids1 = fetch_chunk_fingerprint()?;

    let stats2 = reindex_rust_code()?;
    let ids2 = fetch_chunk_fingerprint()?;

    // Compare stats
    if stats1.chunks_created != stats2.chunks_created {
        return Err(format!(
            "Non-deterministic: first run created {} chunks, second run created {}",
            stats1.chunks_created, stats2.chunks_created
        ));
    }

    // Compare fingerprints (id already includes chunker_version via hash)
    if ids1 != ids2 {
        return Err("Non-deterministic: chunk fingerprints differ between runs".to_string());
    }

    println!("✅ Determinism check passed: {} chunks", ids1.len());
    Ok(())
}

/// Fetch chunk fingerprint for determinism checks
/// Returns: Vec<(id, path, start_line, end_line, symbol_kind, symbol_name, module_path)>
fn fetch_chunk_fingerprint() -> Result<Vec<(String, String, u32, u32, Option<String>, Option<String>, Option<String>)>, String> {
    let conn = database::open_database()
        .map_err(|e| format!("Failed to open database: {}", e))?;

    let mut stmt = conn
        .prepare(
            r#"
            SELECT id, path, start_line, end_line, symbol_kind, symbol_name, module_path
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
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? as u32,
                row.get::<_, i64>(3)? as u32,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
            ))
        })
        .map_err(|e| format!("Failed to query chunks: {}", e))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("Failed to collect chunk fingerprints: {}", e))?;

    Ok(rows)
}
```

### Test:

**File**: `talkos-core/tests/st_0703_determinism.rs` (create new test file)

```rust
//! ST-0703 determinism test (ignored by default).
//! Verifies that reindex produces identical results when run twice.
//!
//! How to run:
//!   cargo test -p talkos-core st_0703_determinism -- --ignored --nocapture

use talkos_core::core::semantic_search::reindex::verify_deterministic_reindex;

#[test]
#[ignore]
fn st_0703_verify_determinism() {
    match verify_deterministic_reindex() {
        Ok(_) => {
            println!("✅ Determinism check passed");
        }
        Err(e) => {
            panic!("❌ Determinism check failed: {}", e);
        }
    }
}
```

**Run test**:
```bash
cargo test -p talkos-core st_0703_determinism -- --ignored --nocapture
```

**Note**: No CLI flag needed - this is dev-only verification, so keep it test-only.

---

## Phase 5: Acceptance Tests ✅ COMPLETE (from Order 1)

**Status**: ✅ Already implemented and passing in Order 1

The acceptance test suite was implemented in Order 1 and is already passing with 10/10 path hits and 97% metadata coverage.

### Existing Files (Order 1):

**File**: `talkos-core/tests/fixtures/st_0703_symbols.json` ✅ EXISTS

```json
[
  { "symbol": "chunk_file", "expected_path": "talkos-core/src/core/semantic_search/chunker.rs" },
  { "symbol": "open_database", "expected_path": "talkos-core/src/core/semantic_search/database.rs" },
  { "symbol": "SemanticSearchService", "expected_path": "talkos-core/src/core/semantic_search/service.rs" },
  { "symbol": "insert_chunk", "expected_path": "talkos-core/src/core/semantic_search/database.rs" },
  { "symbol": "generate_chunk_id_with_version", "expected_path": "talkos-core/src/core/semantic_search/database.rs" },
  { "symbol": "walk_index_roots", "expected_path": "talkos-core/src/core/semantic_search/indexer.rs" },
  { "symbol": "vectorize_text", "expected_path": "talkos-core/src/core/semantic_search/vectorizer.rs" },
  { "symbol": "SearchSource", "expected_path": "talkos-core/src/interprocess_communication/messages.rs" },
  { "symbol": "chunk_rust_ast", "expected_path": "talkos-core/src/core/semantic_search/ast_chunker.rs" },
  { "symbol": "ensure_schema", "expected_path": "talkos-core/src/core/semantic_search/database.rs" }
]
```

**File**: `talkos-core/tests/st_0703_reindex_acceptance.rs` ✅ EXISTS

Key features of actual implementation:
- Function name: `st_0703_acceptance_top3_exact_path()` (not `test_reindex_acceptance`)
- Struct name: `SymbolCase` with fields `symbol` and `expected_path` (not `TestSymbol` with `path`)
- Uses `normalize_path()` for exact path matching (not `.contains()`)
- Verifies ≥90% metadata coverage: `(symbol_kind IS NOT NULL OR symbol_name IS NOT NULL OR module_path IS NOT NULL)`
- Threshold: 8/10 path hits minimum

### Run Test:

```bash
# First, run reindex
./target/debug/talkos-shell --reindex-code

# Then run acceptance test
cargo test -p talkos-core st_0703 -- --ignored --nocapture
```

**Order 1 Results**: ✅ 10/10 path hits, 97% metadata coverage (457/471 chunks)

---

## Phase 6: Edge Case Testing

### Tasks:
- [ ] Test on empty database (no chunks to delete)
- [ ] Test on mixed-era database (some line chunks, some AST chunks)
- [ ] Test on fully-AST database (idempotent reindex)
- [ ] Test that `.md` chunks are untouched

### Test Cases:

**Test 1: Empty database**
```bash
rm -rf ~/.talkos/semantic_index
./target/debug/talkos-shell --reindex-code
# Should work, discover files, create chunks
```

**Test 2: Mixed-era database**
```bash
# Already tested if you had old index before Order 1
# Verify old line chunks are replaced with AST chunks
```

**Test 3: Idempotent reindex**
```bash
./target/debug/talkos-shell --reindex-code
./target/debug/talkos-shell --reindex-code
# Second run should produce identical results (determinism check)
```

**Test 4: .md chunks untouched**
```bash
# Count .md chunks before
sqlite3 ~/.talkos/semantic_index/index.db \
  "SELECT COUNT(*) FROM chunks WHERE source = 'docs' AND path LIKE '%.md';"

# Run reindex
./target/debug/talkos-shell --reindex-code

# Count .md chunks after (should be same)
sqlite3 ~/.talkos/semantic_index/index.db \
  "SELECT COUNT(*) FROM chunks WHERE source = 'docs' AND path LIKE '%.md';"
```

**Test 5: Syntax error handling** (optional)
```bash
# Create a .rs file with syntax errors in /tmp
echo 'fn broken( { println!("test"); }' > /tmp/test_broken.rs

# Copy to repo temporarily
cp /tmp/test_broken.rs talkos-core/src/

# Run reindex
./target/debug/talkos-shell --reindex-code
# Should show: "Files failed to chunk: 1" OR fallback to line chunker

# Clean up
rm talkos-core/src/test_broken.rs
```

---

## Success Criteria (Order 2)

- ✅ Determinism check passes (run twice, identical results)
- ✅ Acceptance tests pass (already ✅ from Order 1: 10/10 path hits + 97% coverage)
- ✅ Edge cases handled gracefully
- ✅ `.md` chunks remain unchanged
- ✅ Syntax errors handled (Tree-sitter tolerance or fallback)

---

## Final Commit

Once all tests pass, commit with message:

```
ST-0703 Order 2: Add determinism checks and edge case testing

- Implement verify_deterministic_reindex() with fingerprint comparison
- Add ignored determinism test (dev-only, no CLI flag needed)
- Edge case testing: empty DB, mixed-era, idempotent, .md preservation
- All determinism and edge case tests passing
- Acceptance tests already passing from Order 1 (10/10 hits, 97% coverage)

ST-0703 complete and production-ready.
```

---

## Documentation Update

Update `st-0703-implementation-plan.md` status to:
```markdown
**Status**: ✅ COMPLETE (Order 1 + Order 2)
```
