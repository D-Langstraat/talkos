# M4 Implementation Summary: Rust AST Chunking with Symbol Metadata

**Status**: Planning Complete, Ready for Review
**Date**: 2026-01-04

---

## Overview

This document summarizes the implementation plans for Milestone M4 (Rust AST Chunking), consisting of two sequential stages:

1. **ST-0701**: Implement Rust AST chunker with symbol metadata (Size: XL, ~21-29 hours)
   - **MERGED**: Previously ST-0701 + ST-0702 (merged to eliminate circular dependencies)
2. **ST-0703**: Reindex Rust code with AST chunker (Size: M, ~12-16 hours)

**Total Estimated Effort**: 33-45 hours (aligns with milestone sizing)

---

## Implementation Plan Documents

- [ST-0701/ST-0702: Rust AST Chunker with Symbol Metadata](st-0701-0702-implementation-plan.md) ← **MERGED** (2 stages in 1 doc)
- [ST-0703: Reindex Rust Code](st-0703-implementation-plan.md)

---

## 🚨 Critical Issues to Fix (latest review)

- Schema versioning is already at `PRAGMA user_version = 2`; we need a **v2 → v3** migration wired into `ensure_schema()` (not a meta-table check) and keep the meta row in sync.
- Chunker constants: retain `CHUNKER_VERSION` for backward compat, add `CHUNKER_VERSION_LINE/AST`, update meta seed and all call sites/tests.
- Use the real DB entry point `open_database()`.
- Chunk struct metadata touches indexer/tests/DB fetch/IPC mirrors; SELECT lists must include new columns.
- Reindex scope: `path LIKE '%.rs'` works with workspace-prefixed paths; decide on clearing matching rows from `files` to force fresh mtimes.
- Module path derivation must strip workspace prefix and leading `src/` to avoid `...::src::` in module names.
- Tree-sitter deps need Rust 2021/MSRV/build verification.
- Refresh the acceptance test symbol list from the current repo before use.

---

## ⚠️ Implementation Update: syn → Tree-sitter

**Date**: 2026-01-04
**Reason**: Initial implementation attempt with `syn` failed due to parse errors on incomplete/invalid syntax.

### Why the Change?

| Issue | syn (Failed) | Tree-sitter (New Approach) |
|-------|--------------|---------------------------|
| **Syntax Errors** | ❌ Complete parse failure | ✅ Produces partial AST |
| **Incomplete Code** | ❌ Cannot parse | ✅ Error-tolerant |
| **Performance** | ⚠️ Moderate | ✅ Very fast |
| **Fallback Rate** | ⚠️ High (defeats purpose) | ✅ Very low |
| **Industry Use** | Proc macros | Editors, GitHub, Neovim |

**Decision**: Switch to Tree-sitter for robustness and better error handling.

---

## Key Decisions Made

### 1. AST Parsing Library
**Choice**: `tree-sitter` + `tree-sitter-rust`

**Rationale**:
- **Error-tolerant**: Produces partial ASTs even with syntax errors (critical advantage over `syn`)
- **Faster**: Designed for incremental parsing in editors
- **Battle-tested**: Used by GitHub, Neovim, Atom, and other major tools
- **Declarative queries**: S-expression query syntax for finding items
- **Industry standard**: Better fit for editor/IDE-like use cases

**Trade-offs**:
- Slightly more complex API than `syn` (but worth it for robustness)
- Query syntax requires learning S-expressions (but more powerful)

### 2. Schema Evolution
**Choice**: Add nullable columns to existing `chunks` table

**Schema v2 → v3 Migration** (v2 already includes `files` table):
```sql
ALTER TABLE chunks ADD COLUMN symbol_kind TEXT;
ALTER TABLE chunks ADD COLUMN symbol_name TEXT;
ALTER TABLE chunks ADD COLUMN module_path TEXT;
```

**Note**: Merged into ST-0701 Phase 0 (was previously ST-0702). Schema versioning uses `PRAGMA user_version`; keep `meta` in sync and introduce `CHUNKER_VERSION_LINE/AST` constants for chunk IDs.

**Rationale**:
- Backward compatible (old chunks have NULL metadata)
- Simpler queries (no joins needed)
- Symbol metadata is intrinsic to the chunk

### 3. Reindex Trigger
**Choice**: Explicit CLI flag `--reindex-code`

**Rationale**:
- User controls when migration happens
- Predictable and explicit
- Can be run independently of normal shell usage

**Alternative Considered**: Auto-detect mixed-era index and prompt user
- **Rejected**: More complex, potentially surprising behavior

### 4. Symbol Metadata Strategy
**Choice**: Best-effort approach (integrated into ST-0701)

**Fields**:
- `symbol_kind`: "fn", "struct", "enum", "impl", "mod", "trait", "type", "const", "static"
- `symbol_name`: Identifier name (e.g., function name, struct name)
  - For `impl` blocks: type being implemented (e.g., `impl Foo` → "Foo")
- `module_path`: File-derived module path (e.g., "talkos_core::semantic_search::chunker")

**Rationale**:
- Simple to implement (no multi-file analysis needed)
- Covers 90%+ of use cases
- Extracted immediately during AST chunking (not separate phase)
- Can be enhanced later if needed

---

## Fallback Strategy

### Parse Failure Handling
**Approach**: Graceful degradation to line chunker (rarely needed with Tree-sitter)

**Implementation**:
```rust
if file.source == SearchSource::Code && file.path_rel.ends_with(".rs") {
    match ast_chunker::chunk_rust_ast(file, &content) {
        Ok(chunks) => return Ok(chunks),
        Err(e) => {
            eprintln!("[WARN] AST chunking failed for {}: {}", file.path_rel, e);
            // Fall through to line chunker
        }
    }
}

// Fallback: line-based chunking
```

**Rationale**:
- Tree-sitter handles syntax errors gracefully (produces partial AST)
- Fallback only triggers if NO items found (very rare)
- Indexing never fails (robust)
- Logged warnings help identify edge cases

---

## Testing Strategy

### ST-0701 Testing
**Unit Tests**:
- Parse success for each item type (fn, struct, enum, impl, mod, trait, type, const, static)
- Line range extraction accuracy
- Doc comment inclusion
- Deterministic chunk ID generation
- Parse failure fallback

**Integration Tests**:
- Search for known function names (should return exact function chunks)
- Verify `.md` files still use line chunker
- Test on real `.rs` files from the codebase

### ST-0702 Testing
**Unit Tests**:
- Symbol kind extraction for each item type
- Symbol name extraction (including `impl` type name)
- Module path derivation from file path
- Schema migration (v2 → v3)

**Integration Tests**:
- Verify symbol metadata in search results
- Backward compatibility (old chunks have NULL metadata)

### ST-0703 Testing
**Unit Tests**:
- Deterministic reindex (run twice, verify same results)
- `.md` preservation (docs chunks untouched)
- Parse failure handling during reindex

**Acceptance Tests**:
- 10-symbol query set (derived from `rg`)
- Before/after comparison
- Success: 8/10 queries return exact symbol in top 3

---

## Acceptance Criteria (Cumulative)

### ST-0701
1. ✅ `.rs` files chunked by AST items (fn, struct, enum, impl, mod)
2. ✅ Parse failures fall back to line chunker (no crashes)
3. ✅ Doc comments included with items when present
4. ✅ Chunk boundaries match item spans (stable line ranges)
5. ✅ Deterministic chunk IDs
6. ✅ `.md` files still use line chunker

### ST-0702
7. ✅ Schema migrates v2 → v3 successfully
8. ✅ AST chunks have `symbol_kind`, `symbol_name`, `module_path`
9. ✅ Line chunks have metadata fields = NULL
10. ✅ Search results include symbol metadata

### ST-0703
11. ✅ `--reindex-code` flag triggers Rust reindex
12. ✅ All `.rs` chunks rebuilt with AST chunker
13. ✅ `.md` chunks untouched
14. ✅ Deterministic reindex (idempotent)
15. ✅ 8/10 symbol queries return exact symbol in top 3

---

## Risk Assessment

### Low Risk ✅
- `tree-sitter` library stability (industry standard, used by GitHub/Neovim)
- **Error tolerance** (handles syntax errors gracefully - major advantage!)
- Backward compatibility (nullable fields, fallback)
- Isolation (`.rs` and `.md` independent)
- Determinism (Tree-sitter parsing is deterministic)
- Performance (Tree-sitter is very fast)

### Medium Risk ⚠️
- **Tree-sitter query complexity**
  - **Mitigation**: Start with simple queries, test incrementally
- **Doc comment handling** (may need sibling traversal)
  - **Mitigation**: Test first; extend span if needed
- **Long reindex time** (100+ files)
  - **Mitigation**: Progress logging, explicit user trigger
- **Line range accuracy**
  - **Mitigation**: Use Tree-sitter Point API; write thorough tests

### Testing Focus
- **Syntax error tolerance** (files with errors still produce chunks)
- Line range accuracy (chunk text matches line range)
- Determinism (same file → same chunks)
- `.md` preservation (docs unchanged)
- Query correctness (matches all top-level items, not nested)

---

## Implementation Order

### Week 1-2: ST-0701 (AST Chunker + Symbol Metadata)
1. **Phase 0**: Database layer refactoring + schema migration (CRITICAL - DO FIRST!)
   - Add dependencies
   - Migrate schema v1 → v2 (add symbol columns)
   - Update Chunk struct
   - Refactor insert_chunk() signature
2. **Phase 1**: Tree-sitter setup
3. **Phase 2**: Query development
4. **Phase 3**: Chunk extraction WITH symbol metadata (merged!)
5. **Phase 4**: Doc comment handling
6. **Phase 5**: Integration with fallback
7. **Phase 6**: Testing

### Week 3: ST-0703 (Reindex)
1. Add `--reindex-code` CLI flag
2. Create `reindex.rs` module
3. Implement `reindex_rust_code()` function
4. Add determinism checks
5. Generate 10-symbol acceptance test set
6. Run before/after comparison
7. Write tests

---

## Questions for Review

### Q1: AST Library Choice
~~Do you approve of using `syn` for AST parsing, or would you prefer a different library?~~
**UPDATED**: Changed to `tree-sitter` + `tree-sitter-rust` for error tolerance and better performance.

### Q2: Reindex CLI Flag
Is `--reindex-code` an acceptable flag name, or would you prefer a different name (e.g., `--force-reindex-rust`, `--rebuild-ast-chunks`)?

### Q3: Module Path Derivation
Decision: ✅ Yes, keep the simple file-path-based derivation (e.g., `talkos_core::semantic_search::chunker`) for ST-0702; full `mod` resolution is deferred to future work.

### Q5: Merged Implementation Approach
ST-0701 and ST-0702 have been **merged into a single implementation** to eliminate circular dependencies. The AST chunker now populates symbol metadata immediately (not in a separate phase).

---

## Summary

The three implementation plans are comprehensive and detailed, covering:
- ✅ Current state analysis
- ✅ What needs to be built
- ✅ Code examples and signatures
- ✅ Testing strategy
- ✅ Risk analysis
- ✅ Acceptance criteria
- ✅ Timeline estimates

**ST-0701 Updated**: Switched from `syn` to `tree-sitter` for better error tolerance and robustness.


**Ready to proceed with Tree-sitter implementation when you give the go-ahead! 🚀**
