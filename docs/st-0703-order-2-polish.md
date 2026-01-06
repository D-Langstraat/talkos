# ST-0703 Order 2: Determinism & Acceptance Tests

**Status**: Blocked on Order 1
**Goal**: Add determinism verification and acceptance test suite
**Deliverable**: Production-ready reindex with comprehensive testing
**Size**: S (4-6 hours)
**Prerequisites**: ✅ Order 1 complete (core reindex working)

---

## Overview

Order 1 delivered working `--reindex-code`. Now we add:
- Determinism verification (same input → same output)
- Acceptance test suite (quality metrics)
- Edge case testing

---

## Phase 4: Determinism Checks

### Goal
Ensure reindex produces identical results when run multiple times.

### Tasks:
- [ ] Implement `verify_deterministic_reindex()` function
- [ ] Implement `fetch_chunk_fingerprint()` helper
- [ ] Test: run reindex twice, compare fingerprints

### Implementation:

**File**: `talkos-core/src/core/semantic_search/reindex.rs` (add)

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
/// Returns: Vec<(id, start_line, end_line, symbol_kind, symbol_name, module_path)>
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

### Test:

```bash
# In talkos-shell/src/main.rs, add hidden flag for testing:
#[arg(long, hide = true)]
verify_determinism: bool,

if cli.verify_determinism {
    use talkos_core::core::semantic_search::reindex::verify_deterministic_reindex;
    match verify_deterministic_reindex() {
        Ok(_) => {
            println!("✅ Determinism verified");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("❌ Determinism check failed: {}", e);
            std::process::exit(1);
        }
    }
}
```

```bash
# Run test
./target/debug/talkos-shell --verify-determinism
```

---

## Phase 5: Acceptance Tests

### Goal
Verify symbol-seeking searches return better results after reindex.

### Tasks:
- [ ] Create `tests/fixtures/st_0703_symbols.json` fixture
- [ ] Implement acceptance test in `tests/st_0703_reindex_acceptance.rs`
- [ ] Test: record before/after metrics
- [ ] Verify 8/10 path hits + ≥90% DB coverage

### Fixture File:

**File**: `tests/fixtures/st_0703_symbols.json` (create)

Use repo-relative paths to match actual test implementation:

```json
[
  {"symbol": "chunk_file", "path": "talkos-core/src/core/semantic_search/chunker.rs"},
  {"symbol": "open_database", "path": "talkos-core/src/core/semantic_search/database.rs"},
  {"symbol": "SemanticSearchService", "path": "talkos-core/src/core/semantic_search/service.rs"},
  {"symbol": "vectorize_text", "path": "talkos-core/src/core/semantic_search/vectorizer.rs"},
  {"symbol": "walk_index_roots", "path": "talkos-core/src/core/semantic_search/indexer.rs"},
  {"symbol": "FileToIndex", "path": "talkos-core/src/core/semantic_search/indexer.rs"},
  {"symbol": "SearchScope", "path": "talkos-core/src/interprocess_communication/messages.rs"},
  {"symbol": "repo_root", "path": "talkos-core/src/core/fs/repo_root.rs"},
  {"symbol": "fetch_candidates", "path": "talkos-core/src/core/semantic_search/database.rs"},
  {"symbol": "Chunk", "path": "talkos-core/src/core/semantic_search/chunker.rs"}
]
```

### Test File:

**File**: `talkos-core/tests/st_0703_reindex_acceptance.rs` (create)

```rust
#[cfg(test)]
#[ignore] // Only run explicitly after --reindex-code
mod st_0703_acceptance {
    use talkos_core::core::semantic_search::service::SemanticSearchService;
    use talkos_core::core::semantic_search::database;
    use talkos_core::interprocess_communication::messages::{SearchScope, SearchOptions, SearchSource};
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct TestSymbol {
        symbol: String,
        path: String,
    }

    #[test]
    fn test_reindex_acceptance() {
        // Load fixture
        let fixture_path = "tests/fixtures/st_0703_symbols.json";
        let fixture_data = std::fs::read_to_string(fixture_path)
            .expect("Failed to read fixture");
        let test_symbols: Vec<TestSymbol> = serde_json::from_str(&fixture_data)
            .expect("Failed to parse fixture");

        let service = SemanticSearchService::new();
        let scope = SearchScope {
            sources: Some(vec![SearchSource::Code]),
            ..Default::default()
        };
        let options = SearchOptions {
            top_k: 5,
            min_score: None,
        };

        let mut path_hits = 0;

        // Test each symbol
        for test_symbol in &test_symbols {
            let results = service.query(&test_symbol.symbol, &scope, &options);

            // Check if top 3 results include expected path
            let has_path = results
                .iter()
                .take(3)
                .any(|r| r.path.contains(&test_symbol.path));

            if has_path {
                path_hits += 1;
                println!("✅ {}: found in top 3", test_symbol.symbol);
            } else {
                println!("❌ {}: NOT in top 3", test_symbol.symbol);
            }
        }

        // Check DB coverage
        let conn = database::open_database().expect("Failed to open DB");
        let total_chunks: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chunks WHERE source = 'code' AND path LIKE '%.rs'",
                [],
                |row| row.get(0)
            )
            .expect("Failed to count chunks");

        let chunks_with_metadata: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chunks WHERE source = 'code' AND path LIKE '%.rs' AND (symbol_kind IS NOT NULL OR symbol_name IS NOT NULL OR module_path IS NOT NULL)",
                [],
                |row| row.get(0)
            )
            .expect("Failed to count metadata chunks");

        let coverage_percent = (chunks_with_metadata as f64 / total_chunks as f64) * 100.0;

        println!("\n=== Acceptance Results ===");
        println!("Path hits: {}/{} ({:.1}%)", path_hits, test_symbols.len(), (path_hits as f64 / test_symbols.len() as f64) * 100.0);
        println!("DB coverage: {:.1}% ({}/{})", coverage_percent, chunks_with_metadata, total_chunks);

        // Success criteria
        assert!(path_hits >= 8, "Expected 8/10 path hits, got {}/10", path_hits);
        assert!(coverage_percent >= 90.0, "Expected ≥90% coverage, got {:.1}%", coverage_percent);

        println!("✅ Acceptance tests PASSED");
    }
}
```

### Run Test:

```bash
# First, run reindex
./target/debug/talkos-shell --reindex-code

# Then run acceptance test
cargo test --test st_0703_reindex_acceptance -- --ignored --nocapture
```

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
- ✅ Acceptance tests pass (8/10 path hits + ≥90% coverage)
- ✅ Edge cases handled gracefully
- ✅ `.md` chunks remain unchanged
- ✅ Syntax errors handled (Tree-sitter tolerance or fallback)

---

## Final Commit

Once all tests pass, commit with message:

```
ST-0703 Order 2: Add determinism checks and acceptance tests

- Implement verify_deterministic_reindex() with fingerprint comparison
- Add acceptance test suite with pinned fixture
- Test criteria: 8/10 path hits + ≥90% DB metadata coverage
- Edge case testing: empty DB, mixed-era, idempotent, .md preservation
- All tests passing

ST-0703 complete and production-ready.
```

---

## Documentation Update

Update `st-0703-implementation-plan.md` status to:
```markdown
**Status**: ✅ COMPLETE (Order 1 + Order 2)
```
