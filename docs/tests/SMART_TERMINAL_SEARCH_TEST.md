# ST-0490B: Self-Contained M1 Acceptance Test - repo + docs search works

## Overview

This acceptance test validates that semantic search reliably finds correct files for real "where is X" queries. The test is **fully self-contained**: it builds its own index in a temp directory, then runs acceptance queries. No manual `/index` step is required.

## Running the Test

### Prerequisites

None! The test is self-contained and builds its own index automatically.

### Automated Test

Run the automated acceptance test:

```bash
cargo test --package talkos-core test_m1_acceptance_repo_docs_search -- --ignored
```

This test:
- **Builds its own index** in a temp directory (does not use your real index)
- Runs 10 acceptance queries
- Checks if correct files appear in top 5 results (using `ends_with` matching)
- Scores pass/fail (threshold: >= 7/10)
- Prints index summary and per-query pass/fail results

## Expected File Locations

The test uses `ends_with` matching for file paths (tolerant to absolute vs relative paths):

1. "SemanticSearchService" → `service.rs` (in semantic_search directory)
2. "build_index" → `service.rs` (in semantic_search directory)
3. "SemanticSearchRequest" → `messages.rs` (in interprocess_communication directory)
4. "SemanticSearchResults" → `messages.rs` (in interprocess_communication directory)
5. "SearchScope" → `messages.rs` (in interprocess_communication directory)
6. "SearchOptions" → `messages.rs` (in interprocess_communication directory)
7. "fetch_candidates" → `database.rs` (in semantic_search directory)
8. "vectorize_text" → `vectorizer.rs` (in semantic_search directory)
9. "format_snippet" → `service.rs` (in semantic_search directory)
10. "SemanticIndexRequest" → `messages.rs` (in interprocess_communication directory)

## Test Output

The test prints:
1. **Index summary**: `INDEX: files=<n> chunks=<n> vectors=<n> time=<ms>ms`
2. **Per-query results**:
   - `PASS <query> rank=<n> path=<...>` for successful queries
   - `FAIL <query> top1=<...>` for failed queries
3. **Final score**: Pass count and status

## Pass Criteria

- **Threshold**: >= 7/10 queries must have correct file in top 5 results
- **Indexing**: Test must successfully build index (non-zero files/chunks/vectors)
- **Matching**: Uses `ends_with` matching for file paths (tolerant to path format)
- **Isolation**: Uses temp DB path, does not affect developer's real index

## Failure Analysis

If < 7/10 queries pass, categorize failures:

- **"wrong file"**: Ranking issue - correct file exists but wrong file ranked higher
- **"right file but rank > 5"**: Recall ok, ranking weak - correct file exists but not in top 5
- **"snippet unhelpful"**: Formatting/chunking issue - file is correct but snippet doesn't help

## Technical Details

- **Temp DB**: Test uses `TALKOS_TEST_DB_PATH` environment variable to override database location
- **Indexing**: Calls `SemanticSearchService::build_index()` directly (same as IPC handler)
- **Searching**: Uses IPC bus to run searches (same path as shell `/search` command)
- **Matching**: Uses `path.ends_with(expected_suffix)` for tolerant path matching

