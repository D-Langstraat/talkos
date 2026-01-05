# ST-0701 Implementation Plan: Rust AST Chunking with Symbol Metadata

**Status**: Planning (Tree-sitter + Symbol Metadata Merged)
**Milestone**: M4 - Rust AST Chunking
**Size**: XL (Merged ST-0701 + ST-0702)
**Dependencies**: ST-0206

---

## 🎯 Overview

**Goal**: Upgrade chunking from "line slices" to "real Rust items" using Tree-sitter, WITH symbol metadata (kind/name/module_path) populated immediately, so search results hit the exact function/impl with contextual information.

**DoD**: `.rs` files are chunked by Rust items with:
- Stable boundaries and line ranges
- Symbol metadata (kind, name, module path)
- Error-tolerant parsing (handles syntax errors)
- Deterministic chunk IDs

**Quick Test**: Search for a known function name; the top result shows the function with its symbol name and type.

---

## 🚨 Critical Issues to Fix (latest review)

- **Schema versioning mismatch**: Current code already sits at `PRAGMA user_version = 2` (files table). We need a **v2 → v3 migration** wired into `ensure_schema()` using `user_version` as the source of truth; the meta table check in the old plan is incorrect.
- **Version source of truth**: Keep `PRAGMA user_version` authoritative; after migration, update the `meta` row to stay in sync.
- **Chunker version constants**: `CHUNKER_VERSION` lives in `database.rs` today; keep it for backward compat, add `CHUNKER_VERSION_LINE`/`CHUNKER_VERSION_AST`, update the meta seed, and touch all call sites/tests that rely on the old constant.
- **API naming drift**: Use the real `open_database()` entry point (not `open_or_create_db()`).
- **Chunk struct ripple effects**: Adding symbol metadata touches indexer/tests/DB fetch helpers/IPC mirrors; SELECT lists must include new columns.
- **Module path derivation**: `path_rel` includes the workspace prefix; we must strip it and drop leading `src/` to avoid `talkos_core::src::...`. Current helper already does this—keep it intact.
- **Tree-sitter switch checks**: Verify Rust 2021/MSRV compatibility and that builds pass with new deps.
- **Acceptance tests**: Refresh the hardcoded symbol list from the actual repo before using it.

---

## 🔧 Execution Guide (for AI IDE assistant)
- Do Phase 0 in order: add deps → add v2→v3 migration/create_schema_v3 → update chunk struct → add chunker version constants/APIs → refactor insert_chunk + call sites → update line chunker metadata → run tests.
- Use `open_database()` as the DB entry point; migrations are `PRAGMA user_version`-driven.
- When generating chunk IDs: line chunker uses `generate_chunk_id` (LINE version); AST chunker uses `generate_chunk_id_with_version(..., CHUNKER_VERSION_AST)`.
- Keep `meta` in sync when bumping schema/chunker versions.
- Strip workspace prefix and leading `src/` when deriving module paths; keep current helper logic.
- Refresh acceptance test symbol list from the live repo before running.

---

## ⚠️ WHY MERGE ST-0701 + ST-0702?

### **Problem with Sequential Implementation**:
```
ST-0701 (AST Chunker):
  ❌ Creates Chunk { symbol_kind, symbol_name, module_path }
  ❌ Compiler error: fields don't exist yet!

ST-0702 (Symbol Metadata):
  ❌ Adds fields to Chunk
  ❌ But who populates them? AST chunker doesn't exist yet!
```

**Circular dependency = impossible to implement sequentially!**

### **Solution: Atomic Implementation**:
```
ST-0701 (Merged):
  ✅ Add schema columns (symbol_kind, symbol_name, module_path)
  ✅ Update Chunk struct with new fields
  ✅ Build AST chunker that POPULATES those fields
  ✅ Everything compiles and works together
```

**One implementation, one compilation, one test suite!**

---

## Why Tree-sitter Instead of syn?

### Previous Approach (syn) - Failed
- **Problem**: `syn` requires **valid Rust syntax** to parse
- **Issue**: Files with syntax errors, incomplete code, or experimental features fail completely
- **Consequence**: Fallback to line chunker defeats the purpose (no improvement)

### New Approach (Tree-sitter) - Better Fit
- ✅ **Error-tolerant**: Parses files with syntax errors (produces partial AST)
- ✅ **Faster**: Designed for incremental parsing in editors
- ✅ **Node ranges**: Direct byte/point ranges for extraction
- ✅ **Battle-tested**: Used by GitHub, Neovim, Atom, etc.
- ✅ **Rust support**: Official `tree-sitter-rust` grammar maintained by Tree-sitter org

**Trade-off**: Slightly more complex API than `syn`, but worth it for robustness.

---

## Current State Analysis

### ✅ Infrastructure Already in Place

1. **Line-Based Chunker** ([chunker.rs:67-165](talkos-core/src/core/semantic_search/chunker.rs#L67-L165))
   ```rust
   pub fn chunk_file(file: &FileToIndex) -> Result<Vec<Chunk>, String>
   ```
   - Window-based chunking: 80 lines for `.rs`, 60 lines for `.md`
   - Overlap: 20 lines for `.rs`, 15 lines for `.md`
   - Returns `Vec<Chunk>` with `start_line`, `end_line`, `text`

2. **Chunk Structure** ([chunker.rs:43-62](talkos-core/src/core/semantic_search/chunker.rs#L43-L62))
   ```rust
   pub struct Chunk {
       pub id: String,
       pub source: SearchSource,
       pub workspace: String,
       pub path: String,
       pub start_line: u32,
       pub end_line: u32,
       pub text: String,
       pub updated_at_ms: u64,
   }
   ```
   - **⚠️ MISSING**: `symbol_kind`, `symbol_name`, `module_path` (Phase 0 will add)

3. **Chunker Version** ([chunker.rs:37](talkos-core/src/core/semantic_search/chunker.rs#L37))
   ```rust
   const CHUNKER_VERSION: &str = "mvp_line_v1";
   ```
   - **⚠️ ISSUE**: Will be moved to `database.rs` (Phase 0)

4. **Database insert_chunk()** ([database.rs:337-384](talkos-core/src/core/semantic_search/database.rs#L337-L384))
   ```rust
   pub fn insert_chunk(
       conn: &Connection,
       source: &SearchSource,
       workspace: &str,
       path: &str,
       start_line: u32,
       end_line: u32,
       text: &str,
   ) -> Result<String, DatabaseError>
   ```
   - **⚠️ MISSING**: `chunk_id`, `symbol_kind`, `symbol_name`, `module_path` parameters (Phase 0 will add)

5. **Database Schema** ([database.rs:186-197](talkos-core/src/core/semantic_search/database.rs#L186-L197))
   ```sql
   CREATE TABLE chunks (
       id TEXT PRIMARY KEY,
       source TEXT NOT NULL,
       workspace TEXT NOT NULL,
       path TEXT NOT NULL,
       start_line INTEGER NOT NULL,
       end_line INTEGER NOT NULL,
       text TEXT NOT NULL,
       updated_at INTEGER NOT NULL
   );
   ```
   - **⚠️ MISSING**: `symbol_kind`, `symbol_name`, `module_path` columns (Phase 0 will add)

---

## What We Need to Build

### Phase 0: Foundation (CRITICAL - DO FIRST!)

**⚠️ THIS PHASE MUST BE COMPLETED BEFORE ANY OTHER WORK!**

This phase establishes the foundation:
- Dependencies available
- Database schema updated
- Data structures extended
- Database functions accept metadata

**If Phase 0 is incomplete, NOTHING else will compile!**

---

#### Step 0a: Add Dependencies

**File**: `talkos-core/Cargo.toml`

**Add** (after line 88):
```toml
tree-sitter = "0.20"
tree-sitter-rust = "0.20"
```

**Verify**:
```bash
cd talkos-core
cargo build
```

**Acceptance**: `cargo build` succeeds without errors.

---

#### Step 0b: Migrate Database Schema (v2 → v3, PRAGMA-driven)

**Context**: Current `PRAGMA user_version` is `2` (files table). We add symbol metadata columns in a v3 migration and keep `meta` in sync.

**Files**: `talkos-core/src/core/semantic_search/database.rs`

**Add**:
- `migrate_v2_to_v3(conn: &Connection)` that:
  - Adds nullable columns to `chunks`: `symbol_kind TEXT`, `symbol_name TEXT`, `module_path TEXT`
  - Updates `meta` table rows to reflect `schema_version = 3` and the new chunker version seed
  - Executes `PRAGMA user_version = 3`
- `create_schema_v3(conn)` that creates v2 schema plus the new columns/meta seed (for fresh DBs)
- Update `ensure_schema()` match arm to handle `2 => migrate_v2_to_v3(conn)?;` and default new DB creation to v3.

**Key rules**:
- Use `PRAGMA user_version` as the source of truth (not `meta`).
- Columns are nullable for backward compatibility.
- Keep the existing `CHUNKER_VERSION` default for line chunks; add `CHUNKER_VERSION_LINE`/`AST` constants and seed `meta.chunker_version` accordingly.

**Acceptance**: New databases are created at v3 with symbol columns; existing v2 databases upgrade to v3 without data loss.

---

#### Step 0c: Update Chunk Struct

**File**: `talkos-core/src/core/semantic_search/chunker.rs`

**Replace** (lines 43-62):
```rust
/// A chunk of code or documentation ready for indexing
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Deterministic chunk ID (from ST-0201 scheme)
    pub id: String,
    /// Source type (Code, Docs, etc.)
    pub source: SearchSource,
    /// Workspace name (e.g., "talkos-core")
    pub workspace: String,
    /// Repository-relative path
    pub path: String,
    /// Starting line number (1-based inclusive)
    pub start_line: u32,
    /// Ending line number (1-based inclusive)
    pub end_line: u32,
    /// Chunk text content
    pub text: String,
    /// Timestamp in milliseconds since epoch
    pub updated_at_ms: u64,
    /// Symbol kind (e.g., "fn", "struct", "impl") - None for line chunks
    pub symbol_kind: Option<String>,
    /// Symbol name (e.g., function name, struct name) - None for line chunks
    pub symbol_name: Option<String>,
    /// Module path (e.g., "talkos_core::semantic_search::chunker") - None for line chunks
    pub module_path: Option<String>,
}
```

**Acceptance**: `cargo build` succeeds.

---

#### Step 0d: Add Chunker Version Constants + API

**File**: `talkos-core/src/core/semantic_search/database.rs`

**Add** (before `generate_chunk_id()`):
```rust
// ============================================================================
// Chunker Version Constants
// ============================================================================

/// Chunker version for line-based chunks
pub const CHUNKER_VERSION_LINE: &str = "mvp_line_v1";

/// Chunker version for AST-based chunks (Tree-sitter)
pub const CHUNKER_VERSION_AST: &str = "mvp_ast_v1";
```

**Update** `generate_chunk_id()` to delegate to a new `generate_chunk_id_with_version()` that takes an explicit version and defaults to `CHUNKER_VERSION_LINE`. Add the new function so AST chunks can stamp `CHUNKER_VERSION_AST`.

**Update call sites/tests**:
- Line chunker continues to use `generate_chunk_id` (LINE version).
- AST chunker uses `generate_chunk_id_with_version(..., CHUNKER_VERSION_AST)`.
- `insert_chunk` callers pass precomputed IDs (and metadata).
- Tests that assert IDs/chunker version strings use the new constants.

**Acceptance**: Constants are public and accessible.

---

#### Step 0e: Add `generate_chunk_id_with_version()`

**File**: `talkos-core/src/core/semantic_search/database.rs`

**Add** (after `generate_chunk_id()`):
```rust
/// Generate chunk ID with explicit chunker version
pub fn generate_chunk_id_with_version(
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
    chunker_version: &str,
) -> String {
    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

    let input = format!(
        "{}|{}|{}|{}|{}|{}",
        source_str, workspace, path, start_line, end_line, chunker_version
    );

    let hash = blake3::hash(input.as_bytes());
    hex::encode(hash.as_bytes())
}
```

**Update `generate_chunk_id()`** to use new function:
```rust
/// Generate chunk ID with default line chunker version (backward compat)
pub fn generate_chunk_id(
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
) -> String {
    generate_chunk_id_with_version(
        source,
        workspace,
        path,
        start_line,
        end_line,
        CHUNKER_VERSION_LINE,
    )
}
```

**Acceptance**: Both functions compile and work.

---

#### Step 0f: Refactor `insert_chunk()` Signature

**File**: `talkos-core/src/core/semantic_search/database.rs`

**Replace** `insert_chunk()` (lines 338-384):
```rust
/// Insert a chunk into the database.
///
/// Takes pre-computed chunk ID and optional symbol metadata.
pub fn insert_chunk(
    conn: &Connection,
    chunk_id: &str,  // ← NEW: Pre-computed by chunker
    source: &SearchSource,
    workspace: &str,
    path: &str,
    start_line: u32,
    end_line: u32,
    text: &str,
    symbol_kind: Option<&str>,  // ← NEW: Symbol metadata
    symbol_name: Option<&str>,  // ← NEW: Symbol metadata
    module_path: Option<&str>,  // ← NEW: Symbol metadata
) -> Result<String, DatabaseError> {
    // Use provided chunk_id (trust the chunker)
    let updated_at = chrono::Utc::now().timestamp_millis();

    let source_str = match source {
        SearchSource::Code => "code",
        SearchSource::Docs => "docs",
        SearchSource::Logs => "logs",
        SearchSource::History => "history",
    };

    conn.execute(
        r#"
        INSERT INTO chunks (id, source, workspace, path, start_line, end_line, text, updated_at, symbol_kind, symbol_name, module_path)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(id) DO UPDATE SET
            source=excluded.source,
            workspace=excluded.workspace,
            path=excluded.path,
            start_line=excluded.start_line,
            end_line=excluded.end_line,
            text=excluded.text,
            updated_at=excluded.updated_at,
            symbol_kind=excluded.symbol_kind,
            symbol_name=excluded.symbol_name,
            module_path=excluded.module_path
        "#,
        params![
            chunk_id,
            source_str,
            workspace,
            path,
            start_line as i64,
            end_line as i64,
            text,
            updated_at,
            symbol_kind,
            symbol_name,
            module_path,
        ],
    )
    .map_err(|e| DatabaseError::SqlFailed(format!("Failed to upsert chunk: {}", e)))?;

    Ok(chunk_id.to_string())
}
```

**Acceptance**: Function compiles with new signature.

---

#### Step 0g: Update Line Chunker Call Sites

**File**: `talkos-core/src/core/semantic_search/chunker.rs`

**Update** `chunk_file()` to generate IDs and pass metadata:

```rust
pub fn chunk_file(file: &FileToIndex) -> Result<Vec<Chunk>, String> {
    // Read file content
    let content = fs::read_to_string(&file.abs_path)
        .map_err(|e| format!("Failed to read file {}: {}", file.abs_path.display(), e))?;

    // Split into lines
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();

    if total_lines == 0 {
        return Ok(vec![]);
    }

    // Determine chunking parameters based on source
    let (window_lines, overlap_lines) = match file.source {
        SearchSource::Code => (RS_WINDOW_LINES, RS_OVERLAP_LINES),
        SearchSource::Docs => (MD_WINDOW_LINES, MD_OVERLAP_LINES),
        _ => (RS_WINDOW_LINES, RS_OVERLAP_LINES),
    };

    let mut chunks = Vec::new();
    let mut i = 0;

    while i < total_lines {
        let start_idx = i;
        let end_idx = (i + window_lines).min(total_lines);
        let chunk_lines = &lines[start_idx..end_idx];
        let chunk_text = chunk_lines.join("\n");

        if chunk_text.trim().is_empty() {
            if end_idx == total_lines {
                break;
            }
            i = end_idx - overlap_lines;
            continue;
        }

        let start_line = (start_idx + 1) as u32;
        let end_line = end_idx as u32;

        // Generate deterministic chunk ID with line version
        let chunk_id = database::generate_chunk_id(
            &file.source,
            &file.workspace,
            &file.path_rel,
            start_line,
            end_line,
        );

        let chunk = Chunk {
            id: chunk_id,
            source: file.source.clone(),
            workspace: file.workspace.clone(),
            path: file.path_rel.clone(),
            start_line,
            end_line,
            text: chunk_text,
            updated_at_ms: file.modified_ms,
            symbol_kind: None,  // ← Line chunks have no metadata
            symbol_name: None,  // ← Line chunks have no metadata
            module_path: None,  // ← Line chunks have no metadata
        };

        chunks.push(chunk);

        if end_idx == total_lines {
            break;
        }

        i = end_idx - overlap_lines;
    }

    Ok(chunks)
}
```

**Remove** old `CHUNKER_VERSION` constant (line 37):
```rust
// DELETE THIS LINE:
// const CHUNKER_VERSION: &str = "mvp_line_v1";
```

**Acceptance**: `cargo build` succeeds.

---

#### Step 0h: Update Database Call Sites

**Find and update ALL calls to `insert_chunk()`** to use new signature.

**Example** (in indexing code):
```rust
// OLD:
database::insert_chunk(
    &conn,
    &chunk.source,
    &chunk.workspace,
    &chunk.path,
    chunk.start_line,
    chunk.end_line,
    &chunk.text,
)?;

// NEW:
database::insert_chunk(
    &conn,
    &chunk.id,  // ← Pre-computed ID
    &chunk.source,
    &chunk.workspace,
    &chunk.path,
    chunk.start_line,
    chunk.end_line,
    &chunk.text,
    chunk.symbol_kind.as_deref(),  // ← Metadata
    chunk.symbol_name.as_deref(),  // ← Metadata
    chunk.module_path.as_deref(),  // ← Metadata
)?;
```

**Search for call sites**:
```bash
rg "insert_chunk" --type rust
```

**Update each one** to match new signature.

**Acceptance**: `cargo build` succeeds, all call sites updated.

---

#### Step 0i: Run All Existing Tests

```bash
cd talkos-core
cargo test
```

**Acceptance**: All existing tests pass.

---

### Phase 0 Validation Checklist

**BEFORE proceeding to Phase 1, verify ALL of these**:

- [ ] ✅ `tree-sitter` and `tree-sitter-rust` in `Cargo.toml`
- [ ] ✅ `cargo build` succeeds
- [ ] ✅ Database schema has `symbol_kind`, `symbol_name`, `module_path` columns
- [ ] ✅ `Chunk` struct has optional metadata fields
- [ ] ✅ `CHUNKER_VERSION_LINE` and `CHUNKER_VERSION_AST` constants exist in `database.rs`
- [ ] ✅ `generate_chunk_id_with_version()` function exists
- [ ] ✅ `insert_chunk()` accepts 10 parameters (not 6)
- [ ] ✅ Line chunker sets metadata fields to `None`
- [ ] ✅ All `insert_chunk()` call sites updated
- [ ] ✅ `cargo test` passes
- [ ] ✅ Database can be opened without errors

**If ANY checkbox is unchecked, DO NOT PROCEED!**

---

### Phase 1: Tree-sitter Parser Setup

**Goal**: Create the AST chunker module and verify Tree-sitter can parse Rust code.

---

#### Step 1a: Create Module File

**Create file**: `talkos-core/src/core/semantic_search/ast_chunker.rs`

```rust
// ============================================================================
// File: talkos-core/src/core/semantic_search/ast_chunker.rs
// Module: AST-Based Chunker for Rust Code
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This module provides AST-based chunking for Rust source files using Tree-sitter.
// It extracts top-level items (functions, structs, enums, impls, etc.) as chunks
// with symbol metadata (kind, name, module path).
//
// Key Features:
//   - Error-tolerant parsing (handles syntax errors)
//   - Root-anchored queries (only top-level items, not nested)
//   - O(1) line number extraction (uses Tree-sitter Point API)
//   - Symbol metadata extraction (kind, name, module path)
//   - Deterministic chunk IDs (same file → same chunks)
// ============================================================================

use tree_sitter::{Parser, Language, Query, QueryCursor};
use crate::core::semantic_search::chunker::Chunk;
use crate::core::semantic_search::indexer::FileToIndex;
use crate::core::semantic_search::database;
use crate::interprocess_communication::messages::SearchSource;

// Rust grammar from tree-sitter-rust
extern "C" { fn tree_sitter_rust() -> Language; }

/// Create and configure a Tree-sitter parser for Rust
fn create_rust_parser() -> Parser {
    let mut parser = Parser::new();
    let language = unsafe { tree_sitter_rust() };
    parser
        .set_language(language)
        .expect("Failed to load Rust grammar");
    parser
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parser_creation() {
        let parser = create_rust_parser();
        assert!(parser.language().is_some());
    }

    #[test]
    fn test_parse_simple_function() {
        let content = r#"
pub fn hello() {
    println!("Hello");
}
"#;
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();
        assert!(tree.root_node().child_count() > 0);
    }
}
```

**Acceptance**: File exists, basic tests pass.

---

#### Step 1b: Declare Module

**File**: `talkos-core/src/core/semantic_search/mod.rs`

**Add** (after existing module declarations):
```rust
pub mod ast_chunker;
```

**Acceptance**: `cargo build` succeeds.

---

#### Step 1c: Run Parser Tests

```bash
cargo test -p talkos-core ast_chunker::tests
```

**Acceptance**: Both tests pass.

---

### Phase 2: Query Development

**Goal**: Define Tree-sitter query that matches ONLY top-level Rust items.

---

#### Step 2a: Define Query Constant

**File**: `talkos-core/src/core/semantic_search/ast_chunker.rs`

**Add** (after `create_rust_parser()`):
```rust
/// Tree-sitter query for top-level Rust items
///
/// CRITICAL: Anchored to `source_file` to match ONLY top-level items.
/// Without anchoring, this would match methods inside impl blocks (wrong!).
const RUST_TOP_LEVEL_ITEMS_QUERY: &str = r#"
;; CRITICAL: Anchor to source_file to match ONLY top-level items
;; Without this, we'd match methods inside impl blocks (wrong!)

;; Top-level function declarations
(source_file
  (function_item) @item)

;; Top-level struct definitions
(source_file
  (struct_item) @item)

;; Top-level enum definitions
(source_file
  (enum_item) @item)

;; Top-level impl blocks (entire block as one chunk)
(source_file
  (impl_item) @item)

;; Top-level trait definitions
(source_file
  (trait_item) @item)

;; Top-level type aliases
(source_file
  (type_item) @item)

;; Top-level const declarations
(source_file
  (const_item) @item)

;; Top-level static declarations
(source_file
  (static_item) @item)

;; Top-level inline modules with body (mod foo { ... })
(source_file
  (mod_item
    body: (declaration_list)) @item)
"#;
```

**Acceptance**: Constant defined correctly.

---

#### Step 2b: Test Query Matches

**Add tests** (in `ast_chunker.rs`):
```rust
#[cfg(test)]
mod tests {
    // ... existing tests ...

    #[test]
    fn test_query_matches_function() {
        let content = "pub fn hello() {}";
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();

        let language = unsafe { tree_sitter_rust() };
        let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY).unwrap();
        let mut cursor = QueryCursor::new();
        let matches: Vec<_> = cursor.matches(&query, tree.root_node(), content.as_bytes()).collect();

        assert_eq!(matches.len(), 1, "Should match one function");
    }

    #[test]
    fn test_query_does_not_match_nested_method() {
        let content = r#"
impl MyStruct {
    fn method(&self) {}
}
"#;
        let mut parser = create_rust_parser();
        let tree = parser.parse(content, None).unwrap();

        let language = unsafe { tree_sitter_rust() };
        let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY).unwrap();
        let mut cursor = QueryCursor::new();
        let matches: Vec<_> = cursor.matches(&query, tree.root_node(), content.as_bytes()).collect();

        // Should match impl block, NOT the method inside it
        assert_eq!(matches.len(), 1, "Should match impl block only, not nested method");

        let impl_node = matches[0].captures[0].node;
        assert_eq!(impl_node.kind(), "impl_item");
    }
}
```

**Run**:
```bash
cargo test -p talkos-core test_query
```

**Acceptance**: Both tests pass.

---

### Phase 3: Chunk Extraction WITH Symbol Metadata

**Goal**: Extract chunks from Tree-sitter AST with ALL fields populated (text, line range, AND metadata).

---

#### Step 3a: Implement Helper Functions

**File**: `talkos-core/src/core/semantic_search/ast_chunker.rs`

**Add** (after query constant):
```rust
/// Extract text for a node from file content
fn extract_node_text<'a>(node: &tree_sitter::Node, content: &'a str) -> &'a str {
    let start_byte = node.start_byte();
    let end_byte = node.end_byte();
    &content[start_byte..end_byte]
}

/// Extract line range from Tree-sitter node (0-based → 1-based)
///
/// Uses Tree-sitter's Point API for O(1) extraction (not byte scanning!).
fn extract_line_range(node: &tree_sitter::Node) -> (u32, u32) {
    // Tree-sitter Point has 0-based row numbers
    let start_line = (node.start_position().row + 1) as u32;  // Convert to 1-based
    let end_line = (node.end_position().row + 1) as u32;
    (start_line, end_line)
}

/// Extract symbol kind from Tree-sitter node
fn get_symbol_kind(node: &tree_sitter::Node) -> Option<String> {
    match node.kind() {
        "function_item" => Some("fn".to_string()),
        "struct_item" => Some("struct".to_string()),
        "enum_item" => Some("enum".to_string()),
        "impl_item" => Some("impl".to_string()),
        "mod_item" => Some("mod".to_string()),
        "trait_item" => Some("trait".to_string()),
        "type_item" => Some("type".to_string()),
        "const_item" => Some("const".to_string()),
        "static_item" => Some("static".to_string()),
        _ => None,
    }
}

/// Extract symbol name from Tree-sitter node
fn get_symbol_name(node: &tree_sitter::Node, content: &str) -> Option<String> {
    let mut cursor = node.walk();

    match node.kind() {
        "function_item" | "struct_item" | "enum_item" | "trait_item"
        | "type_item" | "const_item" | "static_item" | "mod_item" => {
            // Look for "identifier" or "type_identifier" child
            for child in node.children(&mut cursor) {
                if child.kind() == "identifier" || child.kind() == "type_identifier" {
                    return Some(extract_node_text(&child, content).to_string());
                }
            }
        }
        "impl_item" => {
            // For impl blocks, extract the type name
            return extract_impl_type_name(node, content);
        }
        _ => {}
    }

    None
}

/// Extract type name from impl block
///
/// For "impl Foo" returns "Foo"
/// For "impl Trait for Foo" returns "Foo" (last type_identifier before body)
fn extract_impl_type_name(impl_node: &tree_sitter::Node, content: &str) -> Option<String> {
    let mut cursor = impl_node.walk();
    let mut type_name = None;

    for child in impl_node.children(&mut cursor) {
        if child.kind() == "type_identifier" {
            type_name = Some(extract_node_text(&child, content).to_string());
        }
        // Stop before the impl body
        if child.kind() == "declaration_list" {
            break;
        }
    }

    type_name
}

/// Derive module path from file path
///
/// Example: "talkos-core/src/core/semantic_search/chunker.rs"
///       -> "talkos_core::core::semantic_search::chunker"
fn derive_module_path(file: &FileToIndex) -> Option<String> {
    let path_str = &file.path_rel;

    // Remove workspace prefix and file extension
    let path_without_workspace = path_str.strip_prefix(&format!("{}/", file.workspace))?;
    let path_without_ext = path_without_workspace.strip_suffix(".rs")?;

    // Remove "src/" prefix if present
    let module_path = path_without_ext.strip_prefix("src/").unwrap_or(path_without_ext);

    // Replace "/" with "::"
    let module_path = module_path.replace('/', "::");

    // Replace "-" with "_" in workspace name and prepend
    let workspace_normalized = file.workspace.replace('-', "_");
    let full_path = format!("{}::{}", workspace_normalized, module_path);

    Some(full_path)
}
```

**Acceptance**: All helper functions compile.

---

#### Step 3b: Implement Chunk Extraction

**File**: `talkos-core/src/core/semantic_search/ast_chunker.rs`

**Add**:
```rust
/// Extract chunks from parsed Tree-sitter tree
fn extract_chunks_from_tree(
    tree: &tree_sitter::Tree,
    content: &str,
    file: &FileToIndex,
) -> Vec<Chunk> {
    let language = unsafe { tree_sitter_rust() };

    // Create query for top-level items
    let query = Query::new(language, RUST_TOP_LEVEL_ITEMS_QUERY)
        .expect("Failed to create query");

    let mut cursor = QueryCursor::new();
    let root_node = tree.root_node();
    let matches = cursor.matches(&query, root_node, content.as_bytes());

    let mut chunks = Vec::new();

    for match_ in matches {
        for capture in match_.captures {
            let node = capture.node;

            // Extract line range (Tree-sitter Point API, 0-based -> 1-based)
            let (start_line, end_line) = extract_line_range(&node);

            // Extract text
            let text = extract_node_text(&node, content).to_string();

            // Skip empty chunks
            if text.trim().is_empty() {
                continue;
            }

            // Extract symbol metadata
            let symbol_kind = get_symbol_kind(&node);
            let symbol_name = get_symbol_name(&node, content);
            let module_path = derive_module_path(file);

            // Generate chunk ID with AST version
            let chunk_id = database::generate_chunk_id_with_version(
                &file.source,
                &file.workspace,
                &file.path_rel,
                start_line,
                end_line,
                database::CHUNKER_VERSION_AST,
            );

            chunks.push(Chunk {
                id: chunk_id,
                source: file.source.clone(),
                workspace: file.workspace.clone(),
                path: file.path_rel.clone(),
                start_line,
                end_line,
                text,
                updated_at_ms: file.modified_ms,
                symbol_kind,
                symbol_name,
                module_path,
            });
        }
    }

    // Sort chunks by start_line for determinism
    chunks.sort_by_key(|c| c.start_line);

    chunks
}

/// Chunk Rust file using Tree-sitter AST parsing
///
/// Takes pre-read content to avoid double file read.
pub fn chunk_rust_ast(file: &FileToIndex, content: &str) -> Result<Vec<Chunk>, String> {
    // Create parser
    let mut parser = create_rust_parser();

    // Parse into Tree-sitter tree
    let tree = parser
        .parse(content, None)
        .ok_or_else(|| "Tree-sitter parse failed".to_string())?;

    // Extract chunks using queries
    let chunks = extract_chunks_from_tree(&tree, content, file);

    if chunks.is_empty() {
        // If no items found, return error to trigger line chunker fallback
        return Err("No top-level items found in file".to_string());
    }

    Ok(chunks)
}
```

**Acceptance**: Functions compile.

---

#### Step 3c: Test Chunk Extraction

**Add tests**:
```rust
#[cfg(test)]
mod tests {
    // ... existing tests ...

    fn create_test_file_to_index(content: &str, filename: &str) -> FileToIndex {
        use tempfile::NamedTempFile;
        use std::io::Write;

        let mut temp_file = NamedTempFile::new().unwrap();
        write!(temp_file, "{}", content).unwrap();

        let metadata = std::fs::metadata(temp_file.path()).unwrap();
        let mtime_ns = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);

        FileToIndex {
            workspace: "test-workspace".to_string(),
            source: SearchSource::Code,
            path_rel: format!("test-workspace/{}", filename),
            abs_path: temp_file.path().to_path_buf(),
            size_bytes: content.len() as u64,
            modified_ms: 0,
            mtime_ns,
        }
    }

    #[test]
    fn test_chunk_function_with_metadata() {
        let content = r#"pub fn hello_world() {
    println!("Hello");
}"#;
        let file = create_test_file_to_index(content, "test.rs");
        let chunks = chunk_rust_ast(&file, content).unwrap();

        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].symbol_kind, Some("fn".to_string()));
        assert_eq!(chunks[0].symbol_name, Some("hello_world".to_string()));
        assert!(chunks[0].module_path.is_some());
        assert!(chunks[0].text.contains("hello_world"));
    }

    #[test]
    fn test_chunk_multiple_items_with_metadata() {
        let content = r#"
fn first() {}

struct MyStruct {
    field: i32,
}

impl MyStruct {
    fn method(&self) {}
}
"#;
        let file = create_test_file_to_index(content, "test.rs");
        let chunks = chunk_rust_ast(&file, content).unwrap();

        assert_eq!(chunks.len(), 3);

        // Check first chunk (function)
        assert_eq!(chunks[0].symbol_kind, Some("fn".to_string()));
        assert_eq!(chunks[0].symbol_name, Some("first".to_string()));

        // Check second chunk (struct)
        assert_eq!(chunks[1].symbol_kind, Some("struct".to_string()));
        assert_eq!(chunks[1].symbol_name, Some("MyStruct".to_string()));

        // Check third chunk (impl)
        assert_eq!(chunks[2].symbol_kind, Some("impl".to_string()));
        assert_eq!(chunks[2].symbol_name, Some("MyStruct".to_string()));
    }
}
```

**Run**:
```bash
cargo test -p talkos-core test_chunk
```

**Acceptance**: All tests pass.

---

### Phase 4: Doc Comment Handling

**Goal**: Verify doc comments are included in chunk text.

---

#### Step 4a: Test Doc Comment Inclusion

**Add test**:
```rust
#[test]
fn test_doc_comments_included() {
    let content = r#"/// This is a doc comment
/// Second line
pub fn foo() {
    println!("hello");
}"#;
    let file = create_test_file_to_index(content, "test.rs");
    let chunks = chunk_rust_ast(&file, content).unwrap();

    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].text.contains("/// This is a doc comment"));
    assert!(chunks[0].text.contains("/// Second line"));
}
```

**Run**:
```bash
cargo test -p talkos-core test_doc_comments_included
```

**If test passes**: ✅ Tree-sitter includes doc comments automatically!
**If test fails**: ⚠️ Need to implement sibling comment traversal (see Phase 4b)

**Acceptance**: Doc comments are included in chunk text.

---

#### Step 4b: (CONDITIONAL) Implement Doc Comment Extension

**ONLY if Phase 4a test fails!**

**Add function**:
```rust
/// Extend node span to include preceding doc comments
fn extend_span_for_doc_comments(
    node: &tree_sitter::Node,
    tree: &tree_sitter::Tree,
    content: &str,
) -> (usize, usize) {
    let mut start_byte = node.start_byte();
    let end_byte = node.end_byte();

    // Walk backwards to find preceding doc comments
    // (Implementation here if needed)

    (start_byte, end_byte)
}
```

**Update `extract_node_text()` to use extended span if needed**.

**Acceptance**: Doc comments are included after implementing extension.

---

### Phase 5: Integration with Main Chunker

**Goal**: Wire up AST chunker in `chunk_file()` with fallback to line chunker.

---

#### Step 5a: Update chunk_file()

**File**: `talkos-core/src/core/semantic_search/chunker.rs`

**Add import**:
```rust
use crate::core::semantic_search::ast_chunker;
```

**Replace `chunk_file()` function**:
```rust
pub fn chunk_file(file: &FileToIndex) -> Result<Vec<Chunk>, String> {
    // Read file ONCE (for both AST and line chunkers)
    let content = fs::read_to_string(&file.abs_path)
        .map_err(|e| format!("Failed to read file {}: {}", file.abs_path.display(), e))?;

    // Try AST chunker for Rust files first
    if file.source == SearchSource::Code && file.path_rel.ends_with(".rs") {
        match ast_chunker::chunk_rust_ast(file, &content) {
            Ok(chunks) if !chunks.is_empty() => {
                // AST chunking succeeded
                return Ok(chunks);
            }
            Ok(_) => {
                // AST chunker found no items (very rare)
                eprintln!(
                    "[WARN] AST chunker found no items in {}. Falling back to line chunker.",
                    file.path_rel
                );
                // Fall through to line chunker
            }
            Err(e) => {
                // AST parsing failed (extremely rare with Tree-sitter)
                eprintln!(
                    "[WARN] AST chunking failed for {}: {}. Falling back to line chunker.",
                    file.path_rel, e
                );
                // Fall through to line chunker
            }
        }
    }

    // Fallback: line-based chunking (for .md files or .rs files with no items/parse errors)
    chunk_lines(file, &content)
}

/// Extract line-based chunks from file content
///
/// Extracted from chunk_file to reuse content already read from disk.
fn chunk_lines(file: &FileToIndex, content: &str) -> Result<Vec<Chunk>, String> {
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();

    if total_lines == 0 {
        return Ok(vec![]);
    }

    // Determine chunking parameters based on source
    let (window_lines, overlap_lines) = match file.source {
        SearchSource::Code => (RS_WINDOW_LINES, RS_OVERLAP_LINES),
        SearchSource::Docs => (MD_WINDOW_LINES, MD_OVERLAP_LINES),
        _ => (RS_WINDOW_LINES, RS_OVERLAP_LINES),
    };

    let mut chunks = Vec::new();
    let mut i = 0;

    while i < total_lines {
        let start_idx = i;
        let end_idx = (i + window_lines).min(total_lines);
        let chunk_lines = &lines[start_idx..end_idx];
        let chunk_text = chunk_lines.join("\n");

        if chunk_text.trim().is_empty() {
            if end_idx == total_lines {
                break;
            }
            i = end_idx - overlap_lines;
            continue;
        }

        let start_line = (start_idx + 1) as u32;
        let end_line = end_idx as u32;

        // Generate chunk ID with line version
        let chunk_id = database::generate_chunk_id(
            &file.source,
            &file.workspace,
            &file.path_rel,
            start_line,
            end_line,
        );

        let chunk = Chunk {
            id: chunk_id,
            source: file.source.clone(),
            workspace: file.workspace.clone(),
            path: file.path_rel.clone(),
            start_line,
            end_line,
            text: chunk_text,
            updated_at_ms: file.modified_ms,
            symbol_kind: None,
            symbol_name: None,
            module_path: None,
        };

        chunks.push(chunk);

        if end_idx == total_lines {
            break;
        }

        i = end_idx - overlap_lines;
    }

    Ok(chunks)
}
```

**Acceptance**: `cargo build` succeeds, integration complete.

---

### Phase 6: Comprehensive Testing

**Goal**: Validate ALL functionality end-to-end.

---

#### Test Suite

**Run all tests**:
```bash
cargo test -p talkos-core
```

**Manual validation**:
1. Index a real `.rs` file
2. Search for a function name
3. Verify result contains:
   - Correct function text
   - Symbol kind = "fn"
   - Symbol name = function name
   - Module path populated

**Acceptance**: All tests pass, manual validation succeeds.

---

## Implementation Checklist

### **Phase 0: Foundation (DO FIRST!)**
- [ ] Add `tree-sitter` and `tree-sitter-rust` to `Cargo.toml`
- [ ] Verify `cargo build` succeeds
- [ ] Add schema migration function (v2 → v3) and wire into `ensure_schema()` (PRAGMA-driven)
- [ ] Add `create_schema_v3()` for fresh DBs
- [ ] Update `open_database()` path if needed to call the new migration
- [ ] Update `Chunk` struct with optional metadata fields
- [ ] Add `CHUNKER_VERSION_LINE` and `CHUNKER_VERSION_AST` constants
- [ ] Add `generate_chunk_id_with_version()` function
- [ ] Update `generate_chunk_id()` to use new function
- [ ] Refactor `insert_chunk()` signature (precomputed ID + metadata)
- [ ] Update line chunker to set metadata = `None`
- [ ] Update ALL `insert_chunk()` call sites
- [ ] Remove `CHUNKER_VERSION` constant from `chunker.rs`
- [ ] Run all tests to ensure refactoring didn't break anything

### **Phase 1: Tree-sitter Setup**
- [ ] Create `ast_chunker.rs` module
- [ ] Add module declaration in `mod.rs`
- [ ] Implement `create_rust_parser()` function
- [ ] Write test to verify parser loads successfully
- [ ] Write test to verify basic parsing works

### **Phase 2: Query Development**
- [ ] Define `RUST_TOP_LEVEL_ITEMS_QUERY` constant
- [ ] Test query matches functions
- [ ] Test query matches structs
- [ ] Test query matches enums
- [ ] Test query matches impl blocks
- [ ] Test query matches traits
- [ ] Test query matches type aliases
- [ ] Test query matches const/static items
- [ ] Test query matches inline modules
- [ ] Test query does NOT match nested items

### **Phase 3: Chunk Extraction WITH Metadata**
- [ ] Implement `extract_node_text()` helper
- [ ] Implement `extract_line_range()` helper (Point API)
- [ ] Implement `get_symbol_kind()` helper
- [ ] Implement `get_symbol_name()` helper
- [ ] Implement `extract_impl_type_name()` helper
- [ ] Implement `derive_module_path()` helper
- [ ] Implement `extract_chunks_from_tree()` function
- [ ] Implement `chunk_rust_ast(file, content)` function
- [ ] Test chunk extraction with metadata
- [ ] Test line number conversion accuracy
- [ ] Test chunk ID generation with AST version
- [ ] Test chunks are sorted by `start_line`

### **Phase 4: Doc Comment Handling**
- [ ] Write test to verify doc comments are included
- [ ] If needed, implement sibling comment traversal

### **Phase 5: Integration**
- [ ] Update `chunk_file()` to try AST chunker for `.rs` files
- [ ] Extract `chunk_lines()` helper function
- [ ] Test fallback behavior
- [ ] Verify `.md` files still use line chunker

### **Phase 6: Testing**
- [ ] Run all unit tests
- [ ] Test with real `.rs` files from codebase
- [ ] Test syntax error tolerance
- [ ] Test determinism
- [ ] Verify metadata accuracy
- [ ] Verify line chunk compatibility (metadata = NULL)
- [ ] Manual validation with search queries

---

## Acceptance Criteria

1. ✅ Schema migrated v2 → v3 with symbol metadata columns
2. ✅ `Chunk` struct has optional metadata fields
3. ✅ `.rs` files chunked by AST items (fn, struct, enum, impl, mod, trait, type, const, static)
4. ✅ **Syntax errors handled**: Files with errors still produce chunks (Tree-sitter tolerance)
5. ✅ Doc comments included with items when present
6. ✅ Chunk boundaries match item spans (stable line ranges)
7. ✅ Chunk IDs deterministic (same file → same IDs)
8. ✅ AST chunks have different IDs than line chunks (different version)
9. ✅ **Symbol metadata populated**: AST chunks have kind, name, module_path
10. ✅ **Line chunks have NULL metadata**: Backward compatible
11. ✅ `.md` files still use line chunker (unchanged behavior)
12. ✅ Search for function names returns exact function chunks WITH metadata

---

## Timeline Estimate

- **Phase 0 (Foundation)**: 4-6 hours ⚠️ CRITICAL, DO FIRST
- **Phase 1 (Tree-sitter Setup)**: 2-3 hours
- **Phase 2 (Query Development)**: 3-4 hours
- **Phase 3 (Chunk Extraction + Metadata)**: 5-6 hours ← MERGED with symbol extraction
- **Phase 4 (Doc Comment Handling)**: 1-2 hours
- **Phase 5 (Integration)**: 2-3 hours
- **Phase 6 (Testing)**: 4-5 hours

**Total**: 21-29 hours (aligns with XL size)

---

## Success Metrics

- **Quality**: Symbol searches return exact item definitions WITH metadata
- **Robustness**: Syntax errors don't prevent chunking (Tree-sitter advantage!)
- **Determinism**: Same file produces same chunks every time
- **Correctness**: AST chunks persist correctly with metadata
- **Metadata Coverage**: 95%+ of AST chunks have symbol metadata
- **Performance**: AST parsing adds <50ms per file (Tree-sitter is fast)
- **Backward Compatibility**: Line chunks still work (metadata = NULL)

---

## Next Steps

1. **Review this merged plan**
2. **Approve the merged approach**
3. **Begin Phase 0 (Foundation) - CRITICAL!**
4. **Proceed through phases sequentially**

**Ready to implement AST chunking with symbol metadata in ONE atomic stage! 🚀**
