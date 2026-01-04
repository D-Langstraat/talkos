# ST-0601 Implementation Plan: Explicit Source Scopes

**Status**: Planning
**Milestone**: M3 - Scope Filters (Precision)
**Size**: M
**Dependencies**: ST-0301, ST-0401

---

## Overview

**Goal**: Let users constrain search domain to prevent noise as index grows.

**DoD**: `/search docs:"..."` returns only docs chunks.

**Quick Test**: docs-scoped query returns only .md paths.

---

## Current State Analysis

### ✅ Infrastructure Already in Place

1. **SearchSource Enum** ([messages.rs:127-139](talkos-core/src/interprocess_communication/messages.rs#L127-L139))
   ```rust
   pub enum SearchSource {
       Code,    // .rs, .py, .ts, etc.
       Docs,    // .md, .txt, etc.
       Logs,    // System logs and debug output
       History, // Conversation history and past interactions
   }
   ```

2. **SearchScope Struct** ([messages.rs:145-157](talkos-core/src/interprocess_communication/messages.rs#L145-L157))
   ```rust
   pub struct SearchScope {
       pub sources: Option<Vec<SearchSource>>,  // ✅ Already exists
       pub workspace: Option<String>,
       pub path_prefix: Option<String>,
   }
   ```

3. **Database Filtering** ([database.rs:583-677](talkos-core/src/core/semantic_search/database.rs#L583-L677))
   - `fetch_candidates()` already filters by `scope.sources`
   - Converts enum to DB strings: "code", "docs", "logs", "history"
   - Builds SQL `IN` clause dynamically
   - ✅ **Backend logic is complete and working**

4. **Current Shell Behavior** ([main.rs:2466-2470](talkos-shell/src/main.rs#L2466-L2470))
   ```rust
   let scope = SearchScope {
       sources: Some(vec![SearchSource::Code, SearchSource::Docs]),  // Hardcoded
       workspace: None,
       path_prefix: None,
   };
   ```
   - Currently hardcoded to search `Code + Docs`
   - **This is what we need to make user-configurable**

---

## What We Need to Build

### 1. Query Syntax Parser (NEW)

**Goal**: Parse queries with explicit source scopes.

**Supported Syntax**:
```
/search docs:"tts backend"          → Only search Docs
/search code:"repo_root"            → Only search Code
/search code+docs:"search"          → Search Code AND Docs
/search logs:"error"                → Only search Logs (M5 future)
/search history:"conversation"      → Only search History (M5 future)
/search "query"                     → Default to Code+Docs (backward compatible)
```

**Parser Design**:

```rust
/// Parsed search query with optional scope prefix
struct ParsedSearchQuery {
    /// The actual search text
    query: String,

    /// Optional source scope filter (None = default to Code+Docs)
    sources: Option<Vec<SearchSource>>,
}

/// Parse search command line into query and scope
///
/// Supports:
/// - `/search docs:"query text"` → sources=[Docs], query="query text"
/// - `/search code+docs:"query"` → sources=[Code, Docs], query="query"
/// - `/search "query"` → sources=None (defaults to Code+Docs), query="query"
/// - `/search query` → sources=None, query="query"
///
/// # Examples
/// ```
/// assert_eq!(
///     parse_search_command("/search docs:\"tts backend\""),
///     Ok(ParsedSearchQuery {
///         query: "tts backend".to_string(),
///         sources: Some(vec![SearchSource::Docs]),
///     })
/// );
/// ```
fn parse_search_command(line: &str) -> Result<ParsedSearchQuery, String>
```

**Implementation Steps**:

1. **Extract `/search` prefix** (reuse existing logic)
2. **Check for scope prefix** (`code:`, `docs:`, `logs:`, `history:`, `code+docs:`)
3. **Parse multi-source syntax** (`code+docs`, `code+logs`, etc.)
4. **Extract query** (after `:` or entire rest if no scope)
5. **Handle quotes** (existing quote handling)
6. **Validate sources** (reject unknown sources like `foo:`)

**Edge Cases**:
- `/search docs:` → Error: empty query
- `/search docs:"` → Error: unclosed quote
- `/search unknown:"query"` → Error: invalid source "unknown"
- `/search docs+code+docs:"query"` → Deduplicate to [Docs, Code]
- `/search DOCS:"query"` → Case-insensitive, normalize to Docs
- `/search  code+docs :"query"` → Define whitespace tolerance around `+`/`:`
- `/search docs:path:src` → Decide whether colons inside unquoted query should error (recommended: require quotes when using `:`)
- `/search logs:"q"` or `/search history:"q"` → Decide: reject with "coming in M5" vs accept silently (recommended: explicit "not yet supported")

---

### 2. Shell Integration (MODIFY)

**File**: `talkos-shell/src/main.rs`

**Current Code** (lines 2451-2470):
```rust
if trimmed.starts_with("/search") {
    let query = match parse_search_query(trimmed) {
        Ok(q) => q,
        Err(_) => {
            println!("No cached search. Run /search with your query");
            continue;
        }
    };

    // ST-0401 defaults: sources = Code + Docs
    let scope = SearchScope {
        sources: Some(vec![SearchSource::Code, SearchSource::Docs]),  // ❌ Hardcoded
        workspace: None,
        path_prefix: None,
    };
```

**New Code**:
```rust
if trimmed.starts_with("/search") {
    // ST-0601: Parse query with optional source scope
    let parsed = match parse_search_command(trimmed) {
        Ok(p) => p,
        Err(msg) => {
            println!("Invalid search query: {}", msg);
            println!("Syntax: /search [source:]\"query\"");
            println!("Sources: code, docs, logs, history (default: code+docs)");
            continue;
        }
    };

    // ST-0601: Use parsed sources or default to Code+Docs
    let sources = parsed.sources.unwrap_or_else(|| vec![SearchSource::Code, SearchSource::Docs]);

    let scope = SearchScope {
        sources: Some(sources.clone()),  // ✅ User-configurable
        workspace: None,
        path_prefix: None,
    };

    // Log the scope for debugging
    log_debug(&format!("Search scope: {:?}", sources));
```

**Changes Required**:
1. Replace `parse_search_query()` with `parse_search_command()`
2. Use `parsed.sources` instead of hardcoded sources
3. Update error messages to show syntax help
4. Add debug logging for scope
5. Optionally print a one-liner when defaulting to Code+Docs to improve discoverability

---

### 3. User Feedback (ENHANCE)

**Goal**: Show users what scope was used in their search.

**Current Output**:
```
5 results:
1) talkos-core/src/core/fs/repo_root.rs L61-140 0.909 ...
```

**Enhanced Output** (ST-0601):
```
Searching [Code + Docs] for "repo_root"...
5 results:
1) [Code] talkos-core/src/core/fs/repo_root.rs L61-140 0.909 ...
2) [Docs] docs/repo-root-resolution.md L1-80 0.657 ...
```

**Implementation**:
```rust
// Before sending IPC request
let source_labels: Vec<&str> = sources.iter().map(|s| match s {
    SearchSource::Code => "Code",
    SearchSource::Docs => "Docs",
    SearchSource::Logs => "Logs",
    SearchSource::History => "History",
}).collect();
println!("Searching [{}] for \"{}\"...", source_labels.join(" + "), query);

// In result rendering (render_search_results)
fn render_search_results(results: &[SearchResult]) -> String {
    for (i, result) in results.iter().enumerate() {
        let source_tag = match result.source {
            SearchSource::Code => "[Code]",
            SearchSource::Docs => "[Docs]",
            SearchSource::Logs => "[Logs]",
            SearchSource::History => "[History]",
        };
        println!("{}) {} {} L{}-{} {:.3} ...",
            i+1, source_tag, result.path, result.start_line, result.end_line, result.score);
    }
}
```

---

## Implementation Checklist

### Phase 1: Query Parser
- [ ] Add `ParsedSearchQuery` struct to `main.rs`
- [ ] Implement `parse_search_command()` function
  - [ ] Extract scope prefix (regex or string matching)
  - [ ] Parse multi-source syntax (`code+docs`)
  - [ ] Handle case-insensitive sources
  - [ ] Validate source names
  - [ ] Extract query after `:`
  - [ ] Handle quoted and unquoted queries
- [ ] Write unit tests for parser
  - [ ] Test `docs:"query"`
  - [ ] Test `code+docs:"query"`
  - [ ] Test `"query"` (default)
  - [ ] Test `query` (default, unquoted)
  - [ ] Test invalid sources
  - [ ] Test empty queries
  - [ ] Test case insensitivity

### Phase 2: Shell Integration
- [ ] Replace `parse_search_query()` calls with `parse_search_command()`
- [ ] Remove hardcoded `sources` in SearchScope
- [ ] Use `parsed.sources` with fallback to `[Code, Docs]`
- [ ] Add debug logging for scope
- [ ] Update error messages to show syntax

### Phase 3: User Feedback
- [ ] Add "Searching [X] for Y..." message before IPC
- [ ] Add source tags `[Code]`, `[Docs]` to result rendering
- [ ] Update help text to mention source scoping

### Phase 4: Testing
- [ ] Manual test: `/search docs:"repo root"`
  - [ ] Verify only .md files returned
  - [ ] Verify no .rs files returned
- [ ] Manual test: `/search code:"repo_root"`
  - [ ] Verify only .rs files returned
  - [ ] Verify no .md files returned
- [ ] Manual test: `/search code+docs:"search"`
  - [ ] Verify both .rs and .md files returned
- [ ] Manual test: `/search "query"` (backward compatibility)
  - [ ] Verify defaults to Code+Docs
- [ ] Manual test: Invalid syntax
  - [ ] `/search unknown:"query"` shows error
  - [ ] `/search docs:` shows error

### Phase 5: Documentation
- [ ] Update shell help text (`/help` command)
- [ ] Add examples to README
- [ ] Document scope syntax in user guide

---

## Testing Strategy

### Unit Tests (in `main.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_search_docs_only() {
        let parsed = parse_search_command("/search docs:\"tts backend\"").unwrap();
        assert_eq!(parsed.query, "tts backend");
        assert_eq!(parsed.sources, Some(vec![SearchSource::Docs]));
    }

    #[test]
    fn test_parse_search_code_only() {
        let parsed = parse_search_command("/search code:\"repo_root\"").unwrap();
        assert_eq!(parsed.query, "repo_root");
        assert_eq!(parsed.sources, Some(vec![SearchSource::Code]));
    }

    #[test]
    fn test_parse_search_multi_source() {
        let parsed = parse_search_command("/search code+docs:\"search\"").unwrap();
        assert_eq!(parsed.query, "search");
        assert_eq!(parsed.sources.as_ref().unwrap().len(), 2);
        assert!(parsed.sources.as_ref().unwrap().contains(&SearchSource::Code));
        assert!(parsed.sources.as_ref().unwrap().contains(&SearchSource::Docs));
    }

    #[test]
    fn test_parse_search_default_scope() {
        let parsed = parse_search_command("/search \"query\"").unwrap();
        assert_eq!(parsed.query, "query");
        assert_eq!(parsed.sources, None); // Defaults to Code+Docs in shell
    }

    #[test]
    fn test_parse_search_case_insensitive() {
        let parsed = parse_search_command("/search DOCS:\"query\"").unwrap();
        assert_eq!(parsed.sources, Some(vec![SearchSource::Docs]));
    }

    #[test]
    fn test_parse_search_invalid_source() {
        let result = parse_search_command("/search unknown:\"query\"");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("invalid source"));
    }

    #[test]
    fn test_parse_search_empty_query() {
        assert!(parse_search_command("/search docs:").is_err());
        assert!(parse_search_command("/search docs:\"\"").is_err());
    }

    #[test]
    fn test_parse_search_dedup_and_order() {
        let parsed = parse_search_command("/search docs+code+docs:\"q\"").unwrap();
        let sources = parsed.sources.unwrap();
        assert_eq!(sources.len(), 2);
        // Ensure deterministic order (e.g., based on first appearance or canonical sort)
        assert_eq!(sources, vec![SearchSource::Docs, SearchSource::Code]);
    }

    #[test]
    fn test_parse_search_whitespace_and_unclosed_quote_error() {
        let err = parse_search_command("/search  code + docs :\"q").unwrap_err();
        assert!(err.to_lowercase().contains("quote"));
    }
}
```

### Integration Tests (Manual)

**Test 1: Docs-only search**
```bash
$ ./talkos-shell
talkos> /search docs:"repo root"
Searching [Docs] for "repo root"...
5 results:
1) [Docs] docs/repo-root-resolution.md L1-80 0.909 ...
2) [Docs] docs/repo-root-resolution.md L121-200 0.657 ...
...
```

**Test 2: Code-only search**
```bash
talkos> /search code:"repo_root"
Searching [Code] for "repo_root"...
5 results:
1) [Code] talkos-core/src/core/fs/repo_root.rs L61-140 0.909 ...
2) [Code] talkos-core/src/lib.rs L1-80 0.657 ...
...
```

**Test 3: Multi-source search**
```bash
talkos> /search code+docs:"search"
Searching [Code + Docs] for "search"...
10 results:
1) [Code] talkos-core/src/core/semantic_search/service.rs L40-120 0.913 ...
2) [Docs] docs/m1-acceptance.md L1-50 0.887 ...
...
```

**Test 4: Backward compatibility (default scope)**
```bash
talkos> /search "repo root"
Searching [Code + Docs] for "repo root"...
5 results:
1) [Code] talkos-core/src/core/fs/repo_root.rs L61-140 0.909 ...
2) [Docs] docs/repo-root-resolution.md L1-80 0.657 ...
...
```

**Test 5: Invalid source**
```bash
talkos> /search unknown:"query"
Invalid search query: invalid source "unknown"
Syntax: /search [source:]"query"
Sources: code, docs, logs, history (default: code+docs)
```

---

## Risk Analysis

### Low Risk ✅
- **Backend filtering already works**: `fetch_candidates()` handles source filtering correctly
- **SearchScope structure exists**: No schema changes needed
- **Backward compatible**: Queries without scope default to Code+Docs

### Medium Risk ⚠️
- **Parser complexity**: Multi-source syntax (`code+docs+logs`) needs careful parsing
  - **Mitigation**: Start with single-source, add multi-source in iteration 2
- **User confusion**: Syntax might not be intuitive
  - **Mitigation**: Good error messages and examples in help text
- **Ordering/IPC assumptions**: Stable source ordering and `None` vs `Some(default)` must align with existing IPC expectations
  - **Mitigation**: Canonicalize ordering (or preserve first-seen) and confirm IPC accepts both `None` and explicit defaults

### Testing Focus
- Parser edge cases (empty queries, invalid sources, malformed syntax)
- Backward compatibility (existing queries still work)
- Multi-source deduplication (`code+code` → `code`)
- Whitespace tolerance and unclosed-quote errors (`code + docs :"q"`)

---

## Future Enhancements (Out of Scope for ST-0601)

### ST-0602: Workspace Scoping
```
/search in:talkos-core "semantic search"
/search workspace:talkos-shell code:"main"
```

### ST-0603: Path Prefix Scoping
```
/search path:src/core/tts "piper"
/search code:path:talkos-core/src "repo_root"
```

### Combined Scoping (M3 Complete)
```
/search docs:in:talkos-core path:src "search"
/search code+docs:workspace:talkos-shell "voice"
```

---

## Acceptance Criteria (ST-0601)

1. ✅ `/search docs:"query"` returns only Docs chunks
2. ✅ `/search code:"query"` returns only Code chunks
3. ✅ `/search code+docs:"query"` returns both Code and Docs chunks
4. ✅ `/search "query"` defaults to Code+Docs (backward compatible)
5. ✅ Invalid sources show helpful error message
6. ✅ Results display source tags (`[Code]`, `[Docs]`)
7. ✅ Unit tests pass for all parser cases
8. ✅ Manual testing confirms no cross-domain bleed

---

## Timeline Estimate

- **Phase 1 (Parser)**: 2-3 hours
- **Phase 2 (Shell Integration)**: 1-2 hours
- **Phase 3 (User Feedback)**: 1 hour
- **Phase 4 (Testing)**: 2-3 hours
- **Phase 5 (Documentation)**: 1 hour

**Total**: 7-10 hours (aligns with M size)

---

## Implementation Order

1. **Start with parser** (isolated, testable)
2. **Add unit tests** (validate parser logic)
3. **Integrate into shell** (wire up to existing IPC)
4. **Add user feedback** (make scope visible)
5. **Manual testing** (end-to-end validation)
6. **Documentation** (help text, examples)

---

## Questions for Clarification

1. **Should we support `logs` and `history` sources now, or wait for M5?**
   - **Recommendation**: Add to parser but reject with clear "Coming in M5 / not yet supported" message so we don't silently ignore or accept

2. **Should multi-source order matter (`code+docs` vs `docs+code`)?**
   - **Recommendation**: No, treat as unordered set but keep deterministic ordering (e.g., first-seen or canonical sort) for predictable display/tests

3. **Should we support negation (`-docs` = all except docs)?**
   - **Recommendation**: No, out of scope for M3

4. **Should scope be case-sensitive?**
   - **Recommendation**: No, normalize to lowercase

---

## Success Metrics

- **Correctness**: 100% of scoped queries return only matching source types
- **Usability**: Users can discover syntax from error messages
- **Performance**: No measurable impact on search speed
- **Backward Compatibility**: All existing queries work unchanged
