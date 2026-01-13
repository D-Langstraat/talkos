# ST-0890 Implementation Plan: M5 End-to-End Acceptance (Logs + History + Time Scoping)
**M5 implementation order (LOCKED):** ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890

**Status**: Planning
**Milestone**: M5 — Expand Sources: Logs + History
**Size**: S
**Dependencies**: ST-0801, ST-0801.1, ST-0801.5, ST-0802, ST-0803, ST-0804

---

## 🎯 Goal

Provide one end-to-end acceptance test story that validates M5 as a coherent system:

- Capture writes evidence sources under `.talkos/` (logs + history).
- Indexing ingests those sources into the semantic index with evidence metadata.
- `/search` returns correct results with correct defaults and scoping.
- `since:` time scoping filters Logs/History at SQL candidate selection time.

---

## 🔒 Repo Truth (LOCKED Today)

- Schema is v3 today; v4 evidence columns do not exist until ST-0801.1 lands.
- DB path is `<repo_root>/.talkos/semantic_index/semantic_search.sqlite`.
  - `get_db_path()` supports `TALKOS_TEST_DB_PATH` for tests and `create_dir_all()`s the parent.
- Runtime console log timestamps are local time (`chrono::Local::now()`), formatted as `[YYYY-MM-DD HH:MM:SS]`.
- `/search` default scope remains **Code + Docs** when no scope prefix is provided.
- Logs/history are opt-in via explicit `logs:"panic"` / `history:"cargo build"` prefixes.
- IPC indexing is staged:
  - ST-0802 introduces `SemanticIndexRequest.target: Option<String>` (`None` = all, `Some("logs")` = logs-only)
  - ST-0803 extends it with `Some("history")` = history-only

---

## ✅ Definition of Done (LOCKED)

ST-0890 is complete when the following are true (manual or automated, but deterministic and repeatable):

1. **Capture exists (ST-0801.5)**:
   - `.talkos/logs/runtime/` contains two deterministic fixtures:
     - one “old” runtime session file containing `M5_OLD_TOKEN_123`
     - one “new” runtime session file containing `M5_NEW_TOKEN_456`
   - `.talkos/history/shell.jsonl` contains two deterministic fixtures:
     - one “old” history event containing `M5_OLD_TOKEN_123`
     - one “new” history event containing `M5_NEW_TOKEN_456`
   - (Optional) `.talkos/logs/build/` contains at least one `build_<YYYY-MM-DD_HH-MM-SS>_<pid>.log` when a build/tool process actually ran

2. **Indexing works (ST-0802/0803)**:
   - After indexing, the DB contains at least:
     - 1 Logs chunk with `source="logs"`
     - 1 History chunk with `source="history"`
   - Logs/History chunks have evidence fields set (v4 only):
     - `time_start_utc_ms`, `time_end_utc_ms`, `source_subtype`, `byte_start`, `byte_end`
   - Logs/History chunks have:
     - `workspace="global"`
     - `start_line=0`, `end_line=0`

3. **Search behavior is correct (LOCKED)**:
   - `/search "panic"` searches only Code+Docs (default behavior preserved).
   - `/search logs:"panic"` returns only Logs chunks.
   - `/search history:"cargo build"` returns only History chunks.

4. **Time scoping works (ST-0804)**:
   - Token-based proof (no fuzzy-match ambiguity):
     - `/search logs:"M5_OLD_TOKEN_123"` returns results AND `/search since:today logs:"M5_OLD_TOKEN_123"` returns 0
     - `/search logs:"M5_NEW_TOKEN_456"` returns results AND `/search since:today logs:"M5_NEW_TOKEN_456"` returns results
     - same checks for `history:"cargo build"` tokens
   - Code/Docs results are unaffected by since: (time filter applies to Logs/History only).

---

## 🧪 Acceptance Procedure (Manual, Deterministic)

### Phase 0 — Make the run deterministic (clean test DB)

Use a fresh DB so results aren’t polluted by previous indexing runs.

1. Set `TALKOS_TEST_DB_PATH` to a dedicated test DB path:
   - Example (repo-local):
     - `export TALKOS_TEST_DB_PATH="$PWD/.talkos/semantic_index/st0890_test.sqlite"`
2. Delete the DB file if it exists:
   - `rm -f "$TALKOS_TEST_DB_PATH"`

**Pass condition (LOCKED)**: All DB checks in ST-0890 are against this clean DB.

### Phase A — Preflight gates (must pass)

1. Initialize the DB file, then confirm schema is v4 (ST-0801.1 complete):
   - Important: do **not** run `PRAGMA table_info` against a missing/uninitialized DB file (SQLite may create an empty file and mislead you).
   - Run one indexing action to create the DB and apply migrations:
     - `/index` (or `/index logs` / `/index history` once those targets exist — any indexing action must call the same `open_database()` + migrations path)
   - Assert schema version:
     - `sqlite3 "$TALKOS_TEST_DB_PATH" "PRAGMA user_version;"`
     - Expected during M5 acceptance (after ST-0801.1): `4`
     - Note: on current main before ST-0801.1, this is `3` and v4 evidence columns will not exist.
   - Verify the v4 columns exist:
     - `sqlite3 "$TALKOS_TEST_DB_PATH" "PRAGMA table_info(chunks)"`
     - `time_start_utc_ms`, `time_end_utc_ms`, `source_subtype`, `byte_start`, `byte_end`

2. Confirm capture outputs exist (ST-0801.5 complete):
   - `.talkos/logs/runtime/` has at least two deterministic fixtures:
     - One “old” runtime session file containing `M5_OLD_TOKEN_123`
     - One “new” runtime session file containing `M5_NEW_TOKEN_456`
   - `.talkos/history/shell.jsonl` has at least two deterministic fixtures:
     - One “old” history event containing `M5_OLD_TOKEN_123`
     - One “new” history event containing `M5_NEW_TOKEN_456`

   If capture does not naturally generate “old” evidence, create fixtures by hand (acceptable for ST-0890):
   - Create two runtime session files under `.talkos/logs/runtime/`:
     - `session_<yesterday_YYYY-MM-DD_HH-MM-SS>_00000.log` containing at least one line with a “yesterday” timestamp + `M5_OLD_TOKEN_123`
     - `session_<today_YYYY-MM-DD_HH-MM-SS>_00000.log` containing at least one line with a “today” timestamp + `M5_NEW_TOKEN_456`
     - Example helpers:
       - `YESTERDAY="$(date -d yesterday +%Y-%m-%d_%H-%M-%S)"`
       - `TODAY="$(date +%Y-%m-%d_%H-%M-%S)"`
   - Append two JSONL events to `.talkos/history/shell.jsonl`:
     - one with `timestamp_utc_ms` < today and `command` including `M5_OLD_TOKEN_123`
     - one with `timestamp_utc_ms` >= today and `command` including `M5_NEW_TOKEN_456`

Stop condition: if either gate fails, ST-0890 is blocked (by definition).

### Phase B — Generate evidence (minimal)

1. Start TalkOS.
2. Execute at least 3 commands including:
   - One that should cause a recognizable runtime log line (error/warn/info)
   - One command string that will be easy to search in history (e.g., `cargo build --workspace`)
   - Ensure the old/new tokens exist in the capture sources:
     - Old log/history contains `M5_OLD_TOKEN_123`
     - New log/history contains `M5_NEW_TOKEN_456`
3. Exit TalkOS to ensure writes are flushed.

### Phase C — Index targeted sources

1. Trigger logs-only indexing:
   - `/index logs`
   - Note (avoid SQLite flakiness): after indexing completes, ensure TalkOS has released the DB (recommended: exit TalkOS) before running the `sqlite3` checks below.

   DB checks (LOCKED) — targeted indexing isolates sources:
   - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs';"` → `> 0`
   - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history';"` → `= 0`

2. Trigger history-only indexing:
   - `/index history`
   - Note (avoid SQLite flakiness): after indexing completes, ensure TalkOS has released the DB (recommended: exit TalkOS) before running the `sqlite3` checks below.

   DB checks (LOCKED) — history indexing does not backfill logs:
   - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history';"` → `> 0`
   - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs';"` → still `> 0`

3. Backward compatibility check (LOCKED):
   - Reset to a clean DB again:
     - `rm -f "$TALKOS_TEST_DB_PATH"`
   - Run legacy indexing:
     - `/index`
   - Pass condition:
     - does not crash
     - indexes at least Code/Docs (exact sources may expand over time; document behavior if it changes)
     - DB sanity check (must not be a “did nothing” pass):
       - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='code';"` → `> 0`
       - `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='docs';"` → `> 0` (if your repo indexes docs; otherwise require `code` only and document why)

### Phase D — Validate search defaults + scoping

Use a stable token (avoid tests that depend on a particular word being present in the repo).

1. `/search "semantic_search"` → default behavior:
   - may return 0+ results, but must not include logs/history bleed
   - pass criteria: every result is source=code/docs (if source shown) and/or has `path` not under `.talkos/`
2. `/search logs:"M5_NEW_TOKEN_456"` → must return Logs only (results paths under `.talkos/logs/`)
3. `/search history:"M5_NEW_TOKEN_456"` → must return History only (results path is `.talkos/history/shell.jsonl`)

### Phase E — Validate time scoping

Use token-based assertions to avoid fuzzy-match ambiguity.

Prereq: ST-0802 (logs indexed with `time_end_utc_ms`) and/or ST-0803 (history indexed with `time_end_utc_ms`) must have produced timestamped chunks, otherwise `since:` queries may legitimately return 0 results.

Timezone basis (LOCKED): since:today uses LOCAL midnight for the user's current local date, then converts that instant to UTC epoch ms for comparisons against time_*_utc_ms.
LOCKED: since: is a pre-query modifier parsed before scope prefixes; '/search since:today logs:"TOKEN"' must be accepted.

LOCKED: Time scoping filters on chunk event time via time_end_utc_ms; those fields must be populated at ingest via the canonical priority order (runtime/build/history).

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

**Logs**
1. `/search logs:"M5_OLD_TOKEN_123"` → returns `>= 1` result
2. `/search since:today logs:"M5_OLD_TOKEN_123"` → returns `0` results
3. `/search logs:"M5_NEW_TOKEN_456"` → returns `>= 1` result
4. `/search since:today logs:"M5_NEW_TOKEN_456"` → returns `>= 1` result

**History**
1. `/search history:"M5_OLD_TOKEN_123"` → returns `>= 1` result
2. `/search since:today history:"M5_OLD_TOKEN_123"` → returns `0` results
3. `/search history:"M5_NEW_TOKEN_456"` → returns `>= 1` result
4. `/search since:today history:"M5_NEW_TOKEN_456"` → returns `>= 1` result

**Code/Docs are unaffected by since: (LOCKED)**
1. Pick a stable code/docs token (example: `semantic_search`)
2. `/search "semantic_search"` → returns code/docs results
3. `/search since:today "semantic_search"` → still returns code/docs results (since must not wipe out Code/Docs)

---

## 🔍 Debug Checklist (If ST-0890 Fails)

- Capture missing:
  - Confirm ST-0801.5 writes `.talkos/logs/**` and `.talkos/history/shell.jsonl` (repo truth: these did not exist prior to M5).
- Indexing missing evidence fields:
  - Confirm ST-0801.1 migration is applied and ST-0802/0803 write v4 fields as `Some(<value>)`.
- Scope mismatches:
  - Confirm SearchSource ↔ DB `chunks.source` mapping is unified via a single helper (no ad-hoc strings).
  - Confirm `/search` parser allows `logs:`/`history:` and defaults remain Code+Docs.
- since: not filtering:
  - Confirm ST-0804 applies the time predicate in SQL candidate selection before scoring, and excludes NULL times for Logs/History when since is active.

## 🧷 Evidence Field Invariants (v4 sanity checks)

After indexing, verify evidence fields are not just present, but internally consistent.

Logs invariants (LOCKED):
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs' AND (time_start_utc_ms IS NULL OR time_end_utc_ms IS NULL OR time_start_utc_ms > time_end_utc_ms);"` → `0`
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs' AND (byte_start IS NULL OR byte_end IS NULL OR byte_start < 0 OR byte_end < 0 OR byte_end <= byte_start);"` → `0`
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs' AND (source_subtype NOT IN ('runtime','build'))"` → `0`
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='logs' AND workspace != 'global';"` → `0`

History invariants (LOCKED):
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history' AND (time_start_utc_ms IS NULL OR time_end_utc_ms IS NULL OR time_start_utc_ms > time_end_utc_ms);"` → `0`
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history' AND (byte_start IS NULL OR byte_end IS NULL OR byte_start < 0 OR byte_end < 0 OR byte_end <= byte_start);"` → `0`
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history' AND (source_subtype != 'history')"` → `0` (ST-0803 locks `source_subtype = "history"`)
- `sqlite3 "$TALKOS_TEST_DB_PATH" "SELECT COUNT(*) FROM chunks WHERE source='history' AND workspace != 'global';"` → `0`
