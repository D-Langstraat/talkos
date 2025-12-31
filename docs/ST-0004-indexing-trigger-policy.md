# ST-0004 — Indexing Trigger Policy (MVP)

**Status:** ✓ Complete
**Date:** 2025-12-30
**Milestone:** ST-0004
**Size:** S
**Dependencies:** ST-0003
**Previous:** ST-0003 (Index Scope + Exclusions)

---

## Execution Summary

Decide whether indexing is explicit (`/index`) or automatic; this affects trust and debuggability.

**Decision:** Indexing is **manual only** for MVP.

---

## Definition of Done

- [x] Indexing trigger decision recorded
- [x] `/search` never auto-indexes
- [x] `/index` is the only trigger
- [x] Error message when index missing
- [x] Index location defined
- [x] `.talkos/` added to `.gitignore`
- [x] "2 AM test" passed

---

## Policy Decision

### Manual Indexing Only (MVP)

**Rule:** Index builds **only** when the user explicitly runs `/index`

**Rationale:**
- **Trust:** User knows exactly when indexing happens
- **Debuggability:** Clear cause-and-effect
- **Performance:** No surprise CPU/disk usage
- **Control:** User decides when to pay the indexing cost

**Trade-off:** User must remember to run `/index` after code changes

---

## Behavior Specification

### 1. Index Building

**Trigger:** User runs `/index` command

**Actions:**
1. Walk configured roots
2. Apply inclusion/exclusion rules
3. Collect files to index
4. Display progress summary
5. (M2) Generate embeddings and store

**No Automatic Triggers:**
- ✗ `/search` does NOT auto-index
- ✗ File changes do NOT auto-index
- ✗ Shell startup does NOT auto-index
- ✗ First search does NOT auto-index

---

### 2. `/search` Behavior When Index Missing

**Scenario:** User runs `/search "<query>"` but index doesn't exist

**Behavior:**
```
No semantic index found. Run /index to build it.

Tip: first index may take a minute depending on repo size.
```

**Key Points:**
- Clear, actionable error message
- Explains what to do (`Run /index`)
- Sets expectations (may take a minute)
- Does NOT automatically index
- Does NOT crash or show technical errors

**Implementation:** [talkos-shell/src/main.rs:2004-2010](../talkos-shell/src/main.rs#L2004-L2010)

---

### 3. Index Location on Disk

**Path:** `<repo_root>/.talkos/semantic_index/`

**Structure (M2):**
```
<repo_root>/
└── .talkos/
    └── semantic_index/
        ├── index.db        # SQLite database with vectors
        ├── metadata.json   # Index build info
        └── chunks/         # Optional: cached chunks
```

**Rationale:**
- Hidden directory (starts with `.`)
- Co-located with repository
- Easy to delete and rebuild
- Automatically excluded by `.gitignore`

**Implementation Status:** Path defined in code, directory creation in M2

---

### 4. .gitignore Entry

**Added:** `.talkos/` to repository `.gitignore`

**Reason:**
- Index is user-specific (different embeddings models, configs)
- Index is rebuild-able (not source of truth)
- Index can be large (avoid bloating git)
- Secrets might accidentally be indexed (defense in depth)

**Status:** ✓ Added to `.gitignore`

---

## Progress Output

### Minimal Counts-Only (MVP)

During `/index`, print:

```
=== Index Build Summary ===
Repository root: /home/user/dev/talkos
Roots scanned: 2
  ✓ talkos-core
  ✓ talkos-shell

Files to index: 64

Skipped 2 files:
  2 wrong file type

✓ Index built successfully!

  Files indexed: 64
  Chunks created: 0
  Build time: 1ms
```

**Information Provided:**
- ✓ Repository root (verify correct location)
- ✓ Roots scanned (verify included directories)
- ✓ Files to index (verify non-zero count)
- ✓ Skipped counts by reason (transparency)
- ✓ Chunks created (M2: will show embedding count)
- ✓ Total build time (performance visibility)

**Not Shown (Intentionally):**
- ✗ Individual file paths (too noisy)
- ✗ Real-time progress bar (adds complexity)
- ✗ Memory usage (not needed for MVP)
- ✗ Embedding model details (M2 concern)

---

## Design Rationale

### Why Manual Indexing?

#### 1. Trust

**Problem:** Automatic indexing can feel "magical" and unpredictable

**Solution:** Manual trigger = clear cause and effect

**Benefit:** User knows exactly what's happening and when

---

#### 2. Debuggability

**Problem:** Auto-indexing bugs are hard to reproduce

**Solution:** Manual trigger = consistent behavior

**Benefit:** Easy to test, debug, and reason about

---

#### 3. Performance

**Problem:** Auto-indexing can cause unexpected slowdowns

**Solution:** Manual trigger = user controls when to pay cost

**Benefit:** No surprise CPU/disk usage during coding

---

#### 4. Incremental Adoption

**Problem:** Users might not want semantic search yet

**Solution:** Manual trigger = opt-in behavior

**Benefit:** Doesn't force new features on users

---

### "2 AM Test"

**Question:** "Would this surprise me at 2 AM?"

#### Manual `/index` (MVP)

```
You: /search "bug fix"
TalkOS: No index found. Run /index.

You: /index
TalkOS: [builds index in 1 second]

You: /search "bug fix"
TalkOS: [shows results]
```

**Result:** ✅ No surprises. Clear cause-and-effect.

---

#### Automatic indexing (Alternative - Rejected)

```
You: /search "bug fix"
TalkOS: [starts building index automatically]
[1 minute passes]
TalkOS: [shows results]

[Later, after changing code...]

You: /search "same bug"
TalkOS: [rebuilds index? or shows stale results?]
```

**Result:** ❌ Surprises! Why is it slow? Is it fresh? Did it index my uncommitted code?

---

## Future: Automatic Indexing (Post-MVP)

**Potential Future Features:**

### 1. Auto-Index on File Changes

**Trigger:** File watcher detects `.rs` or `.md` changes

**Behavior:**
- Incremental re-index changed files only
- Background thread (non-blocking)
- User notification when complete

**Trade-off:** More complexity, potential bugs

---

### 2. Auto-Index on Shell Startup

**Trigger:** Shell starts in a repository

**Behavior:**
- Check if index is stale
- Rebuild in background if needed
- Don't block shell startup

**Trade-off:** Slower startup, unexpected CPU usage

---

### 3. Smart Auto-Index

**Trigger:** `/search` when index missing

**Behavior:**
- Prompt: "Index not found. Build now? [y/N]"
- Wait for user confirmation
- Build if user says yes

**Trade-off:** Extra interaction step

---

**Decision:** All automatic indexing deferred to post-MVP

**Reason:** Manual indexing is simpler, more predictable, and sufficient for MVP

---

## Implementation Status

### ✓ Already Implemented (ST-0003)

- [x] Manual `/index` command exists
- [x] `/search` checks for index and shows error if missing
- [x] Error message matches spec
- [x] Progress output matches spec
- [x] No automatic indexing triggers

**No code changes needed for ST-0004!**

---

### ✓ New: Index Location Constant

**Added:** Path constant for future M2 implementation

**File:** [talkos-core/src/core/semantic_search/indexer.rs](../talkos-core/src/core/semantic_search/indexer.rs)

```rust
/// Directory name for semantic search index
pub const INDEX_DIR_NAME: &str = ".talkos/semantic_index";

/// Get index directory path for a repository
pub fn get_index_dir(repo_root: &Path) -> PathBuf {
    repo_root.join(INDEX_DIR_NAME)
}
```

**Usage (M2):**
```rust
let index_path = get_index_dir(&repo_root);
// Create index.db at index_path/index.db
```

---

### ✓ New: .gitignore Entry

**Added:** `.talkos/` to repository `.gitignore`

**File:** [.gitignore](../.gitignore)

```gitignore
# TalkOS semantic search index (user-specific, rebuild-able)
.talkos/
```

**Status:** ✓ Committed to repository

---

## Verification

### Test 1: `/search` Never Auto-Indexes

```bash
# Start fresh (no index)
$ rm -rf .talkos/

# Try to search
$ echo '/search "test"' | ./target/debug/talkos-shell

Expected:
  No semantic index found. Run /index to build it.

Actual:
  ✓ Matches expected (does NOT auto-index)
```

**Result:** ✓ Pass

---

### Test 2: `/index` is Only Trigger

```bash
# Verify no index exists
$ ls .talkos/
  (directory doesn't exist)

# Run /index
$ echo '/index' | ./target/debug/talkos-shell

Expected:
  Files indexed: 64

Actual:
  ✓ Files indexed: 64
  (in M2, will create .talkos/semantic_index/)
```

**Result:** ✓ Pass

---

### Test 3: Error Message Accuracy

```bash
$ echo '/search "query"' | ./target/debug/talkos-shell | grep -A 2 "No semantic"

Output:
  No semantic index found. Run /index to build it.

  Tip: first index may take a minute depending on repo size.
```

**Result:** ✓ Exact match to spec

---

### Test 4: "2 AM Test"

**Scenario:** User runs `/search` at 2 AM, sees error

**Questions:**
1. Is it clear what went wrong? **✓ Yes** ("No semantic index found")
2. Is it clear how to fix it? **✓ Yes** ("Run /index to build it")
3. Did anything unexpected happen? **✓ No** (no auto-indexing)
4. Could this break my workflow? **✓ No** (just need to run `/index` once)

**Result:** ✓ Pass

---

## Comparison: Manual vs. Automatic

| Aspect | Manual (MVP) | Automatic (Future) |
|--------|--------------|-------------------|
| **Trust** | ✓ High (user controls) | ⚠ Lower (magic behavior) |
| **Debuggability** | ✓ Easy (deterministic) | ⚠ Harder (timing issues) |
| **Performance** | ✓ Predictable | ⚠ Unpredictable spikes |
| **Complexity** | ✓ Simple | ❌ Complex (watchers, etc.) |
| **User Effort** | ⚠ Must run `/index` | ✓ Zero effort |
| **Freshness** | ⚠ Manual refresh | ✓ Always fresh |

**MVP Choice:** Manual indexing wins on trust, debuggability, and simplicity

**Future:** Can add automatic indexing once manual indexing is proven stable

---

## Documentation Updates

### User-Facing Docs

**Added to:** [SEARCH-QUICK-REFERENCE.md](SEARCH-QUICK-REFERENCE.md)

**Section:** "Getting Started"

```markdown
## Getting Started

### 1. Build the Index

Before searching, build the semantic search index:

```bash
talkos> /index

=== Index Build Summary ===
Repository root: /home/user/dev/talkos
Roots scanned: 2
  ✓ talkos-core
  ✓ talkos-shell

Files to index: 64

✓ Index built successfully!
```

**Note:** This only needs to be done once, or after making significant code changes.

### 2. Search Your Code

```bash
talkos> /search "LLM routing logic"

=== Search Results ===
[1] talkos-core/src/core/ai_router/inference_router.rs:234
    ...
```

### 3. Rebuild When Needed

After major code changes, rebuild the index:

```bash
talkos> /index rebuild
```
```

---

### Developer Docs

**Added to:** [ST-0004-indexing-trigger-policy.md](ST-0004-indexing-trigger-policy.md) (this file)

**Purpose:** Record policy decision for future reference

---

## Success Metrics

- ✓ Indexing only happens on explicit `/index` command
- ✓ `/search` shows helpful error when index missing
- ✓ Error message matches spec exactly
- ✓ Progress output matches spec format
- ✓ `.talkos/` in `.gitignore`
- ✓ Index location path defined
- ✓ "2 AM test" passed
- ✓ No automatic indexing triggers exist
- ✓ Implementation verified with tests

**ST-0004 Status: 100% Complete** ✓

---

## Next Steps (M2)

### When Implementing Index Storage

1. Use `get_index_dir()` to get storage path
2. Create `.talkos/semantic_index/` directory
3. Store `index.db` and `metadata.json` there
4. Verify `.gitignore` excludes it

### When Adding Incremental Indexing (Post-MVP)

1. Add file watcher for `.rs` and `.md` changes
2. Implement "smart rebuild" (only changed files)
3. Add user preference: auto-index on/off
4. Keep manual `/index` as fallback

---

## References

- **Specification:** ST-0004 in task description
- **Previous:** [ST-0003-implementation-summary.md](ST-0003-implementation-summary.md)
- **Implementation:** [talkos-shell/src/main.rs:2004-2010](../talkos-shell/src/main.rs#L2004-L2010)
- **User Docs:** [SEARCH-QUICK-REFERENCE.md](SEARCH-QUICK-REFERENCE.md)

---

**End of ST-0004 Policy Documentation**
