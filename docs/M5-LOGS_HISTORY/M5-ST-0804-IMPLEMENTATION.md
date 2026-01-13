ST-0804 Codex IDE Order (no ambiguity, implement exactly)
**M5 implementation order (LOCKED):** ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890


Goal: Add since: time scoping for Logs/History so time filtering happens in candidate filtering (before similarity scoring), independent of retrieval backend (BruteForce SQL today; HNSW in M6+).

Locked decisions: 1B (local midnight), 2A (since is pre-query modifier only), 3 supports today, YYYY-MM-DD, <N>h, <N>m (lowercase only, N>=1), 4A (overlap semantics time_end >= min), U1 (unscoped applies time filter to logs/history only), 5A (NULL times are non-matches for logs/history when since active, no fallback).

Order & Alignment

Full end-to-end validation only becomes meaningful once Logs/History chunks carry event-time fields (schema v4 + indexing). This is a query-time filter feature that depends on ST-0802/0803 producing evidence-grade timestamps.
Reason ST-0804 comes before ST-0802/0803: lock the `/search since:` parsing + IPC + filtering contract so log/history ingestion can be validated immediately when it lands.

Hard prerequisite gate (must be true before implementation starts):

ST-0801.1 schema v4 migration is implemented and applied, adding these chunks columns:

time_start_utc_ms INTEGER

time_end_utc_ms INTEGER

source_subtype TEXT

byte_start INTEGER

byte_end INTEGER

ST-0802 logs indexing writes time_start_utc_ms/time_end_utc_ms for Logs chunks.

ST-0803 history indexing writes time_start_utc_ms/time_end_utc_ms for History chunks.

### Timestamp extraction priority (LOCKED)

All stored evidence times are **UTC epoch ms** (`time_start_utc_ms`, `time_end_utc_ms`).

**Runtime logs (source_subtype=runtime)**
1. Parse per-line `[YYYY-MM-DD HH:MM:SS]` timestamps from chunk text (**LOCAL time**) -> convert to UTC ms.
   - Chunk start = first parsed timestamp in chunk; end = last parsed timestamp in chunk.
2. If none found in chunk: parse timestamp from filename (**LOCAL time**, lexicographically sortable) -> convert to UTC ms.
   - Use same value for start/end.
3. If filename parse fails: use file `mtime` (UTC ms) as final fallback.
   - Use same value for start/end.

**Build logs (source_subtype=build)**
1. Parse `Build started: [YYYY-MM-DD HH:MM:SS] UTC` header -> UTC ms.
   - Use same value for start/end unless per-line timestamps exist.
2. If header missing: parse timestamp from filename (**LOCAL time**) -> convert to UTC ms.
3. If filename parse fails: use file `mtime` (UTC ms) as final fallback.

**History (source=history)**
1. Use `timestamp_utc_ms` from each JSONL record (already UTC ms).
   - For multi-record chunks: start = first record ts; end = last record ts.
2. If a record is missing `timestamp_utc_ms`: skip that record (do not fallback to filename/mtime).

**Deterministic DST rule (LOCAL -> UTC conversion)**
- If LOCAL conversion is ambiguous (DST fall-back), choose the earliest valid instant.
- If LOCAL conversion is nonexistent (DST spring-forward gap), treat as unparseable and fall back to the next priority.

Stop Condition (Full validation): If the schema columns above do not exist yet, ST-0804 implementation must stop and return “blocked by ST-0801.1”. If logs/history indexing does not populate them, full validation is blocked (smoke validation is still allowed).

## Validation (LOCKED)

ST-0804 is the **query contract layer** for time scoping (`since:`). It can be implemented and merged after ST-0801.1.

### Phase 1: Smoke validation (available immediately after ST-0804)
- Shell accepts `since:` as a modifier (not a scope prefix).
- The `since:` token is stripped before scope parsing (so `since:today logs:"X"` parses correctly).
- IPC and core receive the computed `min_time_utc_ms` (or equivalent) without crashing.
- With no timestamped chunks present yet, it is acceptable for `since:` queries to return 0 results.

### Phase 2: Full end-to-end validation (requires ST-0802/0803)
Full behavioral validation of time scoping requires chunks that have populated `time_end_utc_ms`:
- ST-0802 populates timestamps for logs (runtime/build).
- ST-0803 populates timestamps for history records/chunks.

Once ST-0802/0803 land, validate that `since:` filtering correctly includes/excludes results based on stored evidence time (`time_end_utc_ms`) and does not rely on query-time fallbacks.

0) Preflight checks (must do first)

Preflight (must pass)

Confirm SearchScope type exists at the expected path and is used in SemanticSearchRequest (IPC path sanity).

Confirm schema v4 columns exist in the chunks table:

Check the migration SQL file(s) include the columns, and/or

Use a quick runtime check (if you have a dev DB) like PRAGMA table_info(chunks); to verify the columns exist.

Search for time_end_utc_ms in the codebase; it must appear in either migration SQL or query SQL before proceeding (rg -n "time_end_utc_ms" talkos-core/src).

Confirm the current BruteForce retrieval path (fetch_candidates() selecting from chunks c) will accept extra WHERE predicates on c.time_end_utc_ms. (In future backends like HNSW, the same predicate must still be applied as a candidate filter before scoring.)

Confirm at least one Logs or History chunk exists with non-NULL time_end_utc_ms after indexing (required for Phase 2 full validation).

Do not proceed if database.rs does not yet have the v4 schema/migration applied. If logs/history chunks have NULL event-time fields, Phase 2 full validation is blocked (Phase 1 smoke validation is still allowed).

1) Core: extend SearchScope (IPC contract)

File: talkos-core/src/interprocess_communication/messages.rs

1.1 Modify SearchScope

Add fields to the struct:

pub min_time_utc_ms: Option<i64>,

pub max_time_utc_ms: Option<i64>, (reserved; unused in M5)

Do not rename existing fields and do not change SearchSource.

1.2 Update any Default usage

SearchScope derives Default; adding Option fields must preserve default None.

Adding fields to SearchScope will cause compile errors until all SearchScope { <fields> } struct literals and any Default/test constructors are updated across the repo (shell, core, tests). This is expected and required.

1.3 Compile gate (SearchScope literals)

After modifying SearchScope, run a ripgrep for SearchScope { and update every struct literal to include:

min_time_utc_ms: <value>

max_time_utc_ms: <value>

2) Shell: extend ParsedSearchQuery + parse since: strictly

File: talkos-shell/src/main.rs

2.1 Modify ParsedSearchQuery struct

Current struct has:

query, sources, workspace, path_prefix

Add:

min_time_utc_ms: Option<i64>

All constructors must populate it.

2.2 Enable logs and history in parse_scope_prefix

Inside parse_search_command(), in parse_scope_prefix(prefix: &str):

Replace the current error arms:

"logs" => return Err(<message>)

"history" => return Err(<message>)

With:

"logs" => SearchSource::Logs

"history" => SearchSource::History

No other source name behavior changes.

2.3 Implement deterministic since: extraction (pre-query modifier only)

Add a new helper inside parse_search_command():

Rules (implement exactly)

Define quote_pos = rest.find('"').

Define modifier_region:

if quote_pos.is_some(): &rest[..quote_pos]

else: rest

Scan modifier_region tokens split by ASCII whitespace.

A token is a since token if it starts with "since:".

Parse only the first since token; ignore all others.

Remove all since: tokens from the modifier_region before continuing parsing (so leftover : never breaks unquoted query parsing).

If since: appears inside the quoted query text, it is treated as plain text (no scoping).

Trailing since: after query is not supported; do not add support.

Accepted specs

today

YYYY-MM-DD (exact format)

<N>h where unit is lowercase h and N is base-10 digits only and N >= 1

<N>m where unit is lowercase m and N is base-10 digits only and N >= 1

Invalid spec => return Err(<message>) with deterministic message.

2.4 Time computation (local midnight + UTC ms)

You must use chrono unless an existing helper already exists.

Dependency rule

Verify where dependencies are declared for the talkos-shell crate (crate-level Cargo.toml vs workspace dependency management).

Add chrono = "0.4" in the correct place if no existing time helper exists in the repo.

Computation rule

now_utc_ms = Utc::now().timestamp_millis()

since:<N>h => now_utc_ms.saturating_sub(N * 3_600_000)

since:<N>m => now_utc_ms.saturating_sub(N * 60_000)

since:today => local midnight of current local date -> convert to UTC -> millis

since:YYYY-MM-DD => local midnight of that local date -> convert to UTC -> millis

If local midnight conversion is ambiguous, choose the earliest valid instant deterministically.

If invalid date, return an error.

Store result in ParsedSearchQuery.min_time_utc_ms.

After parsing since:: remove the first since:<value> token from rest (only in the modifier region, i.e., before the first "). Remove the token plus any single adjacent whitespace on either side.
Then continue existing parsing on the resulting rest (scope prefix detection + quoted query extraction).

Example:
rest = 'since:today logs:"X"' → strip → rest = 'logs:"X"'

2.5 Ensure every return Ok(ParsedSearchQuery { <fields> }) sets min_time_utc_ms

If no since: token: min_time_utc_ms: None

If parsed: Some(<utc_ms>)

3) Shell: wire min_time_utc_ms into SearchScope and update defaults

File: talkos-shell/src/main.rs in the /search handler (around line 3168)

3.1 Update default sources for M5

Currently defaults to Code + Docs when parsed.sources.is_none().

LOCKED: Preserve current default /search behavior.

- If the user provides no scope prefix, default sources remain: `Code + Docs`
- Logs/history remain opt-in via explicit `logs:` / `history:` prefixes
- Keep defaulted_scope behavior (still true if user didn’t specify sources)

3.2 Populate time fields in SearchScope

Current scope literal:

let scope = SearchScope {
    sources: Some(sources.clone()),
    workspace: parsed.workspace.clone(),
    path_prefix: parsed.path_prefix.clone(),
};


Change to:

let scope = SearchScope {
    sources: Some(sources.clone()),
    workspace: parsed.workspace.clone(),
    path_prefix: parsed.path_prefix.clone(),
    min_time_utc_ms: parsed.min_time_utc_ms,
    max_time_utc_ms: None,
};

3.3 Update invalid syntax help text

Update:

Remove “logs/history coming in M5”

Include sources: code, docs, logs, history

Update default scope line to reflect Code+Docs.

4) Core retrieval: apply time scoping before scoring (backend-agnostic)

Contract (backend-agnostic)

- since: is a pre-query modifier parsed by the shell (not part of quoted query text).
- It becomes a scope constraint: min_time_utc_ms.
- It MUST be applied as a candidate filter BEFORE similarity scoring/reranking.
- BruteForce backend: implement as a SQL WHERE predicate.
- HNSW backend (future): implement by overfetching candidate IDs, then filtering by metadata (including time_end_utc_ms) BEFORE reranking; if filtering drops below top_k, the backend may overfetch more and/or fall back to BruteForce.

### since: filtering (LOCKED)

When `since:` is active, the core filters using stored evidence time (`time_end_utc_ms`).
- Chunks with NULL `time_end_utc_ms` are excluded.
- No query-time fallback to `updated_at`, `mtime`, or other fields.

BruteForce (current) implementation site

File: talkos-core/src/core/semantic_search/database.rs

4.1 Modify fetch_candidates(<args>)

Add logic: if scope.min_time_utc_ms.is_some() then append a WHERE clause that:

Filters Logs/History rows by event time (overlap semantics).

Leaves Code/Docs rows unaffected.

Exact SQL predicate (append as AND clause)

Use the literal source strings stored in DB (code, docs, logs, history):

AND (
  c.source NOT IN ('logs', 'history')
  OR (
    c.time_start_utc_ms IS NOT NULL
    AND c.time_end_utc_ms IS NOT NULL
    AND c.time_end_utc_ms >= ?{min_param}
  )
)

Parameter binding rules

Keep existing parameter order.

Use the next param_idx for min_time_utc_ms.

Bind scope.min_time_utc_ms.unwrap() as i64.

Do not change ordering:

keep ORDER BY c.path ASC, c.start_line ASC.

HNSW (future) compatibility note (M6+)

When HNSW (or any non-SQL retrieval backend) is introduced, keep the exact same semantics, but apply the time predicate after candidate generation and before reranking:

- Ask HNSW for an overfetch set (e.g., top_k * 5, bounded).
- For each candidate, fetch metadata (at least source, time_start_utc_ms, time_end_utc_ms) and apply the same predicate used by BruteForce (Logs/History only).
- Rerank only the survivors.
- If survivors < top_k, overfetch more and/or fall back to BruteForce.

Backend compatibility (LOCKED)

- BruteForce: SQL WHERE uses `time_end_utc_ms >= min_time_utc_ms` for Logs/History; excludes NULL times when since: is active.
- HNSW: apply the same predicate after HNSW candidate generation and before reranking.
- Code/Docs are unaffected by since:.
- Determinism requirement: filtering happens before scoring/rerank, not after.

5) Tests (must add)
5.1 Shell parser tests

Add tests for parse_search_command() covering:

Valid:

/search since:1h logs:"panic"

/search since:30m "panic"

/search since:today history:"cargo build --workspace"

/search since:2026-01-07 "panic"

Invalid:

/search logs:"panic" since:1h (since after query; must fail)

/search since:0m "panic" (N must be >=1)

/search since:1H "panic" (uppercase rejected)

/search since:bogus "panic" (invalid)

Determinism:

/search since:1h since:24h logs:"panic" => first wins, parse succeeds

5.2 Core DB tests for time scoping

Create a test DB with:

2 logs chunks:

one old: time_end_utc_ms < min

one new: time_end_utc_ms >= min

1 code chunk (NULL time fields)

Test cases:

scope.sources=None, min_time_utc_ms=Some(min):

new logs included, old logs excluded

code chunk included

scope.sources=Some([Logs]), min_time_utc_ms=Some(min):

only new logs included

logs chunk with NULL time fields + since active:

excluded

6) Manual quick test (after implementation)

Ensure logs/history are indexed (M5 sources exist).

Note: Any manual test that expects logs/history hits requires ST-0801.5 capture + ST-0802/0803 indexing to have run at least once.

Run:

/search since:today logs:"error:"

Confirm:

only today’s log evidence appears (older logs filtered before scoring; SQL WHERE in BruteForce).

Stop conditions (do not improvise)

Stop immediately if the DB schema does not include time_start_utc_ms and time_end_utc_ms columns in chunks yet.

Stop if, after indexing logs/history, all candidate rows still have NULL time_end_utc_ms (feature can’t be validated).

Do not support since: after the query in M5.

Do not time-filter code/docs at all.

LOCKED: No query-time fallback when since: is active (do not fallback to updated_at or file mtime at query time).
Note: Ingest-time fallback is allowed for runtime/build (filename/mtime) because it becomes stored time_*; history missing timestamp_utc_ms is skipped (no mtime fallback).

Use local-midnight semantics for today and YYYY-MM-DD.

Use overlap semantics (time_end >= min) for Logs/History time filtering.

If any compile error happens due to added fields, fix by updating all struct literals and serde derives, not by removing fields or changing the contract.
