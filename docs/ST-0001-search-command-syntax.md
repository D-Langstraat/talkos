# ST-0001 — Semantic Search UX Contract

**Status:** ✓ Locked for M1
**Milestone:** M0
**Size:** S
**Dependencies:** None
**Date:** 2025-12-30

---

## Execution Summary

Lock the user-facing entry point for semantic search so backend upgrades never force UX rewrites.

---

## Definition of Done

- [x] Command syntax specified
- [x] Error behaviors documented (no index, no results)
- [x] Five example commands validated
- [ ] Implementation in talkos-shell (M1)
- [ ] Integration tests (M1)

---

## 1. Command Syntax

### Primary (M1)

```bash
/search "query"
```

**Characteristics:**
- Slash-command format matching TalkOS conventions
- Query enclosed in quotes for clarity
- All text between quotes is the search query
- Command name is case-insensitive

### Optional Shorthand (Future - Not M1)

```bash
? query
```

**Status:** Deferred - not required for M1
**Rationale:** Start with explicit `/search` for discoverability, add shorthand based on user feedback

---

## 2. Behavior: No Index Yet (Friendly Prompt)

### Scenario

User runs `/search ...` but the semantic index does not exist.

### Response

```
No semantic index found. Run /index to build it.

Tip: first index may take a minute depending on repo size.
```

**Characteristics:**
- Clear, friendly message explaining the issue
- Actionable next step: run `/index`
- Sets expectations: indexing takes time
- **Does NOT auto-index in M1** (explicit user action required)

### Implementation Pattern

```rust
if trimmed.starts_with("/search ") {
    let query = extract_quoted_query(trimmed);

    if query.is_empty() {
        log_warn("Usage: /search \"query\"");
        continue;
    }

    // Check if index exists
    if !search_index_exists() {
        println!();
        println!("No semantic index found. Run /index to build it.");
        println!();
        println!("Tip: first index may take a minute depending on repo size.");
        println!();
        continue;
    }

    // Proceed with search...
}
```

---

## 3. Behavior: No Results

### Scenario

Index exists but nothing matches the query.

### Response

```
No matches found for: "tts backend router"

Try: /search "tts router" or /search "piper backend"
```

**Characteristics:**
- Echo the failed query so user knows what was searched
- Provide 1–2 actionable suggestions:
  - Try fewer words
  - Try a different term
  - (Future) Add scopes like `code:` / `docs:`
- Suggestions are contextual when possible

### Implementation Pattern

```rust
match perform_semantic_search(&query) {
    Ok(results) if results.is_empty() => {
        println!();
        println!("No matches found for: \"{}\"", query);
        println!();

        // Generate helpful suggestions
        let suggestions = generate_search_suggestions(&query);
        if !suggestions.is_empty() {
            println!("Try: {}", suggestions.join(" or "));
        } else {
            println!("Try: fewer words or different terms");
        }
        println!();
    }
    Ok(results) => {
        // Display results...
    }
    Err(e) => {
        log_error(&format!("Search failed: {}", e));
    }
}
```

### Suggestion Examples

| Original Query | Suggested Alternatives |
|----------------|------------------------|
| `"tts backend router"` | `/search "tts router"` or `/search "piper backend"` |
| `"audio capture implementation code"` | `/search "audio capture"` or `/search "cpal implementation"` |
| `"how does conversation history work internally"` | `/search "conversation history"` or `/search "memory cache"` |

**Suggestion Strategy (M1):**
- Split query into chunks
- Suggest shorter versions (remove 1-2 words)
- Extract technical terms if present
- (Future) Use embeddings to suggest related terms

---

## 4. Five Example Commands

### Validation Criteria
- ✓ Terminal-native feel (quotes for clarity)
- ✓ Cover different query types (code, architecture, features)
- ✓ Natural language that developers would actually type
- ✓ Multi-word queries (stress-test whitespace handling)
- ✓ Technical terms mixed with natural language

### Examples

#### Example 1: Architecture + Technical Terms
```bash
/search "tts backend router"
```
**Expected matches:**
- TTS routing logic in InferenceRouter
- Piper TTS backend initialization
- Audio output pipeline

**Demonstrates:** Multi-word query with technical terms

---

#### Example 2: Code Pattern Search
```bash
/search "inference router route_text"
```
**Expected matches:**
- `route_text()` function in InferenceRouter
- LLM request routing logic
- Skill vs Canon decision logic

**Demonstrates:** Function name + context

---

#### Example 3: Feature Concept
```bash
/search "canon response priority"
```
**Expected matches:**
- Canon priority system documentation
- Response prioritization logic
- Canon vs Skill routing decisions

**Demonstrates:** Conceptual/architectural search

---

#### Example 4: System Component
```bash
/search "paco pinned memory sqlite"
```
**Expected matches:**
- PACO memory implementation
- Pinned memory management
- SQLite integration for conversation storage

**Demonstrates:** Multiple technical components

---

#### Example 5: Feature Implementation
```bash
/search "open app skill mapping"
```
**Expected matches:**
- App launching skill implementation
- Skill registry mappings
- Linux app open functionality

**Demonstrates:** Action-oriented query (verb + feature)

---

## 5. Output Format (Preview)

**Note:** Detailed output format can evolve post-M1, but here's the expected baseline:

```
=== Search Results for: "tts backend router" ===

[1] talkos-core/src/core/ai_router/inference_router.rs:234
    TTS request routing to Piper backend
    Relevance: 0.94

[2] talkos-tts-piper/src/piper_tts.rs:45
    Piper TTS client initialization and audio generation
    Relevance: 0.89

[3] docs/architecture.md:67
    Overview of TTS pipeline and backend selection
    Relevance: 0.82

============================================

Found 3 results in 38ms
```

**Characteristics:**
- Structured block format (matches TalkOS command output patterns)
- Clickable file paths with line numbers (VSCode integration)
- Context snippet (1 line per result)
- Relevance scores (can be hidden in future versions)
- Performance metrics
- Clear visual boundaries

---

## 6. Implementation Location

### Primary Command Handler

**File:** [talkos-shell/src/main.rs](../talkos-shell/src/main.rs)
**Location:** Lines ~1320-1925 (command dispatch section)
**Pattern:** Follow `/skill` command structure (line 1753)

### Helper Module (Optional)

**File:** `talkos-shell/src/search.rs` (new)
**Exports:**
```rust
pub fn search_index_exists() -> bool;
pub fn perform_semantic_search(query: &str) -> Result<Vec<SearchResult>, SearchError>;
pub fn generate_search_suggestions(query: &str) -> Vec<String>;
pub fn extract_quoted_query(input: &str) -> String;
```

### Integration Points

1. **Index Management:** `/index` command (build, rebuild, status)
2. **Search Backend:** Embedding generation + similarity search (M1 implementation)
3. **Error Handling:** Existing `log_error()`, `log_warn()` functions

---

## 7. Error Handling Summary

| Scenario | Error Level | Message | Action |
|----------|-------------|---------|--------|
| Empty query | `WARN` | `Usage: /search "query"` | Show usage |
| No index | `INFO` | `No semantic index found. Run /index to build it.` | Prompt user |
| No results | `INFO` | `No matches found for: "<query>"` | Suggest alternatives |
| Backend error | `ERROR` | `Search failed: <technical_error>` | Log error |
| Corrupted index | `ERROR` | `Index corrupted. Run /index rebuild` | Recovery hint |

---

## 8. Future Extensions (Post-M1)

### Shorthand Syntax
```bash
? query
```

### Search Scopes
```bash
/search code:"AudioCapture"
/search docs:"installation"
/search chat:"how to use skills"
```

### Advanced Filters
```bash
/search "audio capture" --file-type rs
/search "LLM routing" --path src/core
/search "conversation history" --limit 20
```

### Interactive Mode
```bash
/search
> Enter query: tts router
> Results: [...]
> Refine search? [y/N]: y
> Enter query: piper backend
```

**Decision Point:** Implement based on M1 user feedback and usage patterns.

---

## 9. Testing Checklist

### Manual Testing (M1)

- [ ] Run `/search "test query"` with no index → friendly prompt appears
- [ ] Run `/index` → index builds successfully
- [ ] Run `/search "tts backend router"` → results appear
- [ ] Run `/search "zzz_nonexistent_term_zzz"` → no results, suggestions shown
- [ ] Run `/search ""` → usage warning appears
- [ ] Run `/search` (no args) → usage warning appears
- [ ] All 5 example commands execute without errors
- [ ] File paths are clickable in VSCode
- [ ] Response time is under 200ms for typical queries

### Integration Testing (M1)

- [ ] Search works after shell restart
- [ ] Search works in different directories
- [ ] Index persists across sessions
- [ ] Concurrent searches don't crash
- [ ] Large result sets display properly

---

## 10. Success Metrics

### M1 Goals

- ✓ Command syntax locked (no breaking changes)
- ✓ Error messages are clear and actionable
- ✓ Users can search without reading documentation
- ✓ Backend can be upgraded without UX changes

### User Experience Validation

- Users find relevant results in top 3 matches
- Users understand error messages without help
- Users can build index on first try
- Average search completion time < 30 seconds (query + review results)

---

## References

- TalkOS Command Patterns: [talkos-shell/src/main.rs:1320-1925](../talkos-shell/src/main.rs#L1320-L1925)
- Error Handling: [talkos-shell/src/main.rs:897-916](../talkos-shell/src/main.rs#L897-L916)
- Similar Commands: `/skill` (line 1753), `/delete` (line 1450)
- Milestone Overview: M0 UX Contract Definition

---

## Approval

**Locked for M1:** Yes
**Breaking Changes Allowed:** No
**Backend Implementation:** Deferred to M1
**UX Contract:** ✓ Complete
