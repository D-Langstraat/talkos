ST-0803 — Index shell history (commands + optional output snippets + timestamps)
**M5 implementation order (LOCKED):** ST-0801.1 → ST-0801.5 → ST-0804 → ST-0802 → ST-0803 → ST-0890

Status: Ready for Implementation
Milestone: M5 — Expand sources: logs + history
Size: M
Dependencies: ST-0801, ST-0801.1 (schema v4 evidence columns), ST-0802.1 (schema v5 removes composite UNIQUE), ST-0804 (SearchScope time fields), ST-0206, ST-0301, ST-0601, ST-0801.5 (history capture must exist first)

**IMPORTANT**: ST-0804 runs before ST-0803 in the locked order and adds `min_time_utc_ms` + `max_time_utc_ms` fields to `SearchScope`. All ST-0803 code must compile against the extended struct (fields unused in ST-0803 logic, but must be present for forward compatibility).



Repo truth (LOCKED): Schema must be v5 (v4 evidence columns + v5 uniqueness change). If the v5 migration is not landed, ST-0803 is blocked.

Repo truth (LOCKED today): ST-0801.5 is active; `.talkos/history/shell.jsonl` should be produced during normal shell usage. Missing file still results in zero chunks (expected).

Execution Summary

Index TalkOS-managed shell history as evidence by ingesting .talkos/history/shell.jsonl (JSONL; one JSON object per line) into the existing SQLite-backed semantic store as SearchSource::History chunks. Each history event becomes exactly one deterministic chunk with schema v5 evidence metadata (v4 columns: timestamps + byte offsets), safe under live writes, and queryable via history:"cargo build".

IPC Contract (LOCKED)

ST-0802 introduces `SemanticIndexRequest.target: Option<String>` (None = index all; Some("logs") = logs-only). ST-0803 extends this contract with:
- `target = Some("history")` → history-only indexing
- Shell command `/index history` to send the targeted request

Definition of Done (LOCKED)

.talkos/history/shell.jsonl is discovered (repo-root-relative). Missing file is not an error (indexes zero chunks).

Live-write safety is enforced (never index a partial trailing JSON line).

Chunking is deterministic:

One JSON line that passes validation = one chunk

byte_start is inclusive; byte_end is exclusive. The evidence span is file_bytes[byte_start..byte_end].

If the raw JSONL line ends with a newline byte \n, the evidence span includes that \n by setting byte_end to one past the newline.

Each stored chunk includes schema v5 evidence metadata (v4 columns):

source = SearchSource::History (DB stores "history" via `SearchSource::db_str()` mapping)

source_subtype = Some("shell".to_string())

time_start_utc_ms = time_end_utc_ms = timestamp_utc_ms

byte_start = Some(byte_start_i64) (computed as u64, stored as i64 with checked conversion)

byte_end = Some(byte_end_i64) (computed as u64, stored as i64 with checked conversion)

workspace = "global"

start_line = 0, end_line = 0

DB binding uses rusqlite INTEGER -> i64; byte offsets are stored via checked u64 <-> i64 conversion with skip-on-overflow safety.

Deterministic identity is locked:

CHUNKER_VERSION_HISTORY = "history_v1"

chunk_id = blake3("{source}|{source_subtype}|{rel_path}|{byte_start}|{byte_end}|history_v1").hex()

Chunk text is normalized (not raw JSON), stable, and newline-safe.

history:"cargo build" scope returns only history chunks (no code/docs/logs bleed).

Locked Inputs / Data Contract
Canonical source file (LOCKED)

HISTORY_PATH_REL = ".talkos/history/shell.jsonl"

Absolute path for I/O is repo_root().join(HISTORY_PATH_REL) (never CWD-based).

JSONL line schema (LOCKED)

One JSON object per line:

Field	Required	Type	Notes
timestamp_utc_ms	yes	integer	Event time in UTC millis
command	yes	string	The executed command text
output_snippet	no	string	Optional; may be absent; may be bounded

Invalid JSON or missing required fields: skip deterministically; do not fail the indexing run.

History evidence field population rules (LOCKED)

For each valid JSONL event parsed from .talkos/history/shell.jsonl:

### Timestamp extraction priority (LOCKED)

All stored evidence times are **UTC epoch ms** (`time_start_utc_ms`, `time_end_utc_ms`).

Note: runtime/build log timestamp rules live in ST-0802 (logs indexing); this plan only defines history timing.

**History (source=history)**
1. Use `timestamp_utc_ms` from each JSONL record (already UTC ms).
2. If a record is missing `timestamp_utc_ms`: skip that record (do not fallback to filename/mtime).

Required JSON inputs:

timestamp_utc_ms (required; integer; parse into i64)

command (required; string)

output_snippet (optional; string)

Chunk metadata assignments:

source = SearchSource::History (DB stores "history" via `SearchSource::db_str()`; do not hardcode)

source_subtype = Some("shell".to_string())

time_start_utc_ms = Some(timestamp_utc_ms)

time_end_utc_ms = Some(timestamp_utc_ms)

byte_start = Some(byte_start_i64) (inclusive; computed as u64, stored as i64 with checked conversion)

byte_end = Some(byte_end_i64) (exclusive; computed as u64, stored as i64 with checked conversion)

And also set:

workspace = "global"

start_line = 0

end_line = 0

Locked Constants
Constant	Value	Purpose
HISTORY_PATH_REL	.talkos/history/shell.jsonl	Canonical repo-relative path
RECENTLY_MODIFIED_THRESHOLD_MS	2000	Live-write detection (shared with logs/history ingestion)
CHUNKER_VERSION_HISTORY	history_v1	Deterministic ID (chunk_id input)
SOURCE_SUBTYPE_HISTORY	shell	source_subtype field value (not "history" to avoid redundancy with source)
WORKSPACE_GLOBAL	global	Logs/history workspace lock
OUTPUT_SNIPPET_MAX_BYTES	2048	Deterministic bound for optional output snippet
NORMALIZED_FIELD_NEWLINE_REPLACEMENT	\\n	Keep normalized chunk text to exactly 3 lines
HISTORY_MAX_BYTES	8_388_608	Hard cap for history file size (skip if exceeded)

DB schema columns (LOCKED)

The migration/schema MUST contain these columns (names + SQLite types):

time_start_utc_ms INTEGER

time_end_utc_ms INTEGER

source_subtype TEXT

byte_start INTEGER

byte_end INTEGER

SQLite INTEGER binding for byte offsets (LOCKED; rusqlite)

TalkOS uses rusqlite, which binds SQLite INTEGER parameters as i64. See talkos-core/src/core/semantic_search/database.rs, specifically insert_chunk and insert_vector, where existing INTEGER fields are passed via params![<values>] as i64.

Therefore, when computing byte offsets from buffer positions (usize), they MUST be converted to i64 using checked conversion (i64::try_from(<value>)). The Chunk struct fields are already `byte_start: Option<i64>` and `byte_end: Option<i64>` for SQLite INTEGER binding. If conversion fails (overflow), the chunk MUST be skipped deterministically (counter + debug log), and indexing continues (best-effort; never crash).

Read-back rule (optional but consistent)

When reading byte_start/byte_end from DB (if/when needed), stored i64 values MUST be non-negative and converted with u64::try_from(i64_value). Negative values are treated as invalid and ignored (best-effort, no crash).

Notes (LOCKED):

History uses newline-driven safe-end exactly per ST-0803 rules (recent files only index through the last full newline).

Only output_snippet is bounded by ST-0803; command is stored as-is (with newline sanitization).

OUTPUT_SNIPPET bounding applies before newline escaping and may result in a longer final string after escaping; this is intended.

Normalized Chunk Text Format (LOCKED)

Never store raw JSON as the chunk text. For each event:

Normalize command and output_snippet as follows:

Command normalization: replace any \r\n, \n, or \r with the literal two-character sequence \\n (ASCII); no byte cap.

Output_snippet normalization: if present, apply OUTPUT_SNIPPET_MAX_BYTES cap to raw bytes (UTF-8 boundary safe), then replace newlines with literal \\n. The final out= line may exceed OUTPUT_SNIPPET_MAX_BYTES after escaping.

Then build chunk text exactly:

ts_utc_ms=<timestamp_utc_ms>
cmd=<command_sanitized>
out=<output_snippet_sanitized_or_empty>

The normalized chunk text does not end with a trailing newline.


If output_snippet is absent: out= is an empty string (still include the line).

Deterministic Chunk Identity (LOCKED)

source = SearchSource::History (DB stores "history" via `SearchSource::db_str()`; never hardcode)

source_subtype = "shell" (not "history" to avoid redundancy with source)

rel_path = HISTORY_PATH_REL (exact string)

chunk_id_input = "{source}|{source_subtype}|{rel_path}|{byte_start}|{byte_end}|{CHUNKER_VERSION_HISTORY}"

Example: "history|shell|.talkos/history/shell.jsonl|0|100|history_v1" (matches ST-0802 pattern)

chunk_id = blake3(chunk_id_input).to_hex() (64-char hex)

CHUNKER_VERSION_HISTORY is used only in chunk_id generation and is not stored in DB in schema v5.

Byte range semantics (LOCKED; no ambiguity)

byte_start is inclusive, byte_end is exclusive.

The exact raw evidence span is the slice: file_bytes[byte_start as usize .. byte_end as usize].

If the raw JSONL line ends with a newline byte \n, that newline byte is included in the evidence span by setting byte_end to one past the newline.

byte_start/byte_end used in hashing and stored metadata follow this exclusive-end convention consistently; no off-by-one adjustments elsewhere.

Live-write Safety Rules (LOCKED)

Compute:

mtime_ms from file metadata

now_ms

is_recent = now_ms.saturating_sub(mtime_ms) <= RECENTLY_MODIFIED_THRESHOLD_MS

Then compute safe_end over the full file byte buffer:

If is_recent == true (recently modified)

safe_end = last '\n' byte position + 1

If there is no newline anywhere: safe_end = 0 (index nothing)

If is_recent == false (stable)

If there is no newline anywhere: safe_end = buffer.len() (index full buffer)

Else: safe_end = last '\n' byte position + 1

Only bytes [0..safe_end] are eligible for parsing/chunking.

This mirrors the logs safe-end contract while honoring ST-0803’s “newline-less stable file is allowed” rule.

File Touch List (LOCKED)

Goal: mirror ST-0802 structure (discovery + safe read + chunker + indexer + wiring).

M5-ST-0803-IMPLEMENTATION

File	Change	Purpose
talkos-core/src/core/semantic_search/history_discovery.rs	new	Resolve history file (single-file discovery)
talkos-core/src/core/semantic_search/history_ingestion.rs	new	safe_read_history_jsonl() with safe-end rules
talkos-core/src/core/semantic_search/history_chunker.rs	new	Parse JSONL lines -> chunks (byte offsets + normalized text)
talkos-core/src/core/semantic_search/history_indexer.rs	new	Vectorize + DB upsert for history chunks
talkos-core/src/core/semantic_search/mod.rs	modify	Export history index entry point (see Module Exports section below)
talkos-core/src/interprocess_communication/bus.rs	modify	Wire target=history in dispatcher (see Dispatcher Wiring section below)
talkos-shell/src/main.rs	modify	Add /index history command + history:"query" scope parsing

### Module Exports (LOCKED)

In `talkos-core/src/core/semantic_search/mod.rs`, add:

```rust
// Add module declarations
mod history_discovery;
mod history_ingestion;
mod history_chunker;
mod history_indexer;

// Add public exports
pub use history_indexer::index_history;
```

### Dispatcher Wiring (LOCKED)

Wire `target=Some("history")` in the same match that handles `Some("logs")` in `talkos-core/src/interprocess_communication/bus.rs` (around line 495):

```rust
match target.as_deref() {
    Some("logs") => self.semantic_search.index_logs(),
    Some("history") => self.semantic_search.index_history(),  // <-- NEW
    None => self.semantic_search.build_index(&repo_root),
}
```

In `talkos-shell/src/main.rs`, add `/index history` command parallel to `/index logs`:
- Parse "/index history"
- Send `SemanticIndexRequest { target: Some("history"), .. }`
talkos-core/src/interprocess_communication/messages.rs	no change	Reuse existing SearchSource::History (canonical)
Function Contracts (LOCKED)
1) Discovery

File: history_discovery.rs

fn history_path_abs() -> PathBuf

Returns repo_root().join(HISTORY_PATH_REL)

fn history_path_rel() -> &'static str

Returns HISTORY_PATH_REL exactly

fn history_exists() -> bool

True only if file exists and is a regular file

2) Safe read

File: history_ingestion.rs

fn safe_read_history_jsonl(abs_path: &Path, now_ms: u64) -> io::Result<Vec<u8>>

LOCKED behavior:

Reads full file bytes

If file size > HISTORY_MAX_BYTES, skip indexing history for this pass (increment a counter + debug log) and return an empty buffer.

Computes is_recent using saturating_sub

Computes safe_end with newline rules (above)

Truncates buffer to safe_end

Returns the truncated buffer (may be empty)

3) Chunking

File: history_chunker.rs

struct HistoryEvent { timestamp_utc_ms: i64, command: String, output_snippet: Option<String> }

Parsing uses serde_json; missing output_snippet => None

fn chunk_history_jsonl(buffer: &[u8]) -> Vec<HistoryChunkCandidate>

Where HistoryChunkCandidate contains (LOCKED):

byte_start: u64

byte_end: u64

timestamp_utc_ms: i64

normalized_text: String

LOCKED behavior:

Iterate buffer by finding \n boundaries to produce line byte spans.

When scanning for newline boundaries, if the buffer does not end with \n, treat the remaining tail [cursor..buffer.len()) as a final line span and attempt to parse it as one JSON event (byte_end = len, exclusive).

Each non-empty line span attempts UTF-8 decode and JSON parse:

If invalid UTF-8 or invalid JSON: skip deterministically (increment counters; debug log)

If missing required fields or wrong types: skip deterministically

If command.trim().is_empty(): skip deterministically (empty commands are noise; increment skipped_empty_command counter)

For each valid event:

Normalize command

Normalize + bound output_snippet if present:

Bound by OUTPUT_SNIPPET_MAX_BYTES with deterministic truncation:

Prefer byte cap

Ensure UTF-8 boundary using locked algorithm (see below)

Replace newlines with \\n

### UTF-8 Safe Truncation Algorithm (LOCKED)

```rust
/// Truncate string to max_bytes, ensuring valid UTF-8 boundary.
/// LOCKED algorithm:
/// 1. If s.len() <= max_bytes, return unchanged
/// 2. Walk backward from max_bytes to find valid char boundary
/// 3. Return slice up to that boundary
fn truncate_utf8_safe(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
```

Note: If a shared helper already exists in `log_chunker.rs`, reuse it instead of duplicating.

Build normalized chunk text (3 lines exactly)

Record exact byte_start/byte_end for the line (includes trailing \n if present in span)

4) ID + metadata population

File: history_indexer.rs

fn generate_history_chunk_id(source: &str, source_subtype: &str, rel_path: &str, byte_start: u64, byte_end: u64) -> String

Uses SOURCE_SUBTYPE_HISTORY="shell" and CHUNKER_VERSION_HISTORY

Format: blake3("{source}|{source_subtype}|{rel_path}|{byte_start}|{byte_end}|history_v1") -> hex

Example: blake3("history|shell|.talkos/history/shell.jsonl|0|100|history_v1") -> 64-char hex

fn make_history_chunk_record(candidate: &HistoryChunkCandidate) -> ChunkRecord

Populates schema v5 fields (v4 evidence columns) (LOCKED):

source = SearchSource::History (DB stores "history" via `SearchSource::db_str()` mapping)

source_subtype = Some("shell") (not "history" to avoid redundancy)

path = HISTORY_PATH_REL

workspace = "global"

start_line=0, end_line=0

time_start_utc_ms = Some(timestamp_utc_ms)

time_end_utc_ms = Some(timestamp_utc_ms)

byte_start, byte_end

text = normalized_text

5) Index entry point

pub fn index_history(<args>) -> Result<IndexReport, IndexError>

Discovery -> safe read -> chunk -> vectorize -> DB upsert

Upsert keyed on deterministic chunk_id (idempotent)

Implementation Phases (Codex Execution Order)
Phase 0 — Repo confirmation (no code changes)

Codex should confirm these facts in-repo before implementing:

# 1) Confirm SearchSource::History exists and DB string mapping is unified
rg -n "enum SearchSource" talkos-core/src
rg -n "History" talkos-core/src/interprocess_communication/messages.rs
# Repo truth today: there is no as_str/db_str helper yet; ST-0802 introduces `db_str()` + `from_db_str()` and refactors ad-hoc mappings.

# 2) Confirm schema v5 includes v4 evidence columns in chunks table code/migrations
rg -n "time_start_utc_ms|time_end_utc_ms|source_subtype|byte_start|byte_end" talkos-core/src

# 3) Confirm indexing entry point pattern used by ST-0802 (target=logs)
rg -n "target=.*logs|index_logs" -S talkos-core/src talkos-shell/src

# 4) Confirm search scope parsing location (where docs:/code:/logs:/history: are parsed)
rg -n "docs:\"|code:\"|logs:\"|history:\"" talkos-shell/src


Stop condition: If any of the above is missing, implementation proceeds by mirroring ST-0802 wiring patterns.

M5-ST-0803-IMPLEMENTATION

Phase 1 — Add history discovery module

Implement history_path_abs(), history_path_rel(), history_exists()

Ensure path is always repo-root-derived and rel path is constant.

Phase 2 — Implement safe_read_history_jsonl()

Implement safe-end logic exactly as locked.

Use now_ms.saturating_sub(mtime_ms) to handle clock skew safely.

Return empty buffer when is_recent and no newline exists.

Phase 3 — Implement history chunker (JSONL -> candidates)

Iterate by byte offsets, not lines() (byte offsets must be exact).

For each line span:

Skip empty/whitespace-only lines deterministically.

Skipping empty/whitespace-only lines or invalid JSON does not reflow offsets; byte_start/byte_end are always computed from the raw file buffer positions based on newline boundaries.

Parse JSON; validate required fields.

Normalize text and bound output snippet.

Emit HistoryChunkCandidate.

Phase 4 — Implement history indexer (candidates -> DB)

For each candidate:

Generate deterministic chunk_id

Vectorize normalized_text

Upsert chunk + vector (same conflict strategy as existing index pipeline)

Phase 5 — Wire indexing request: target=history

Mirror ST-0802’s target=logs integration:

Add history to the index dispatcher so /index history or equivalent triggers index_history().

Keep target string lowercase "history".

Phase 6 — Ensure scoped search works: history:"cargo build"

If history scope parsing already exists, only add tests.

If missing, add parsing alongside docs:"" / code:"" / logs:"" patterns:

Set scope.sources = Some(vec![SearchSource::History])

Strip history:"cargo build" wrapper to produce the raw query string.

Test Plan (LOCKED)
Unit tests (talkos-core)

Safe-end rules

Recent file (mtime within 2s), no newline => returns empty buffer

Recent file with newline => returns through last newline

Stable file, no newline => returns full buffer

Stable file with newline => returns through last newline

Byte offsets

Given a buffer with 3 JSONL lines:

Confirm emitted candidates’ byte_start/byte_end match exact spans (including \n)

Invalid lines

Invalid UTF-8 line => skipped (no panic)

Invalid JSON line => skipped

Missing timestamp_utc_ms or command => skipped

Empty/whitespace-only command => skipped (noise filter)

Normalization

Command containing newline characters => normalized to literal \\n and remains single-line

Output snippet truncation:

Enforced at OUTPUT_SNIPPET_MAX_BYTES

UTF-8 boundary safe

Deterministic result across runs

Deterministic IDs

Same inputs => same chunk_id

Different byte ranges => different chunk_id

Verify chunk_id depends on byte_start/byte_end and CHUNKER_VERSION_HISTORY

Integration tests (core + DB)

Index then search scope

Create .talkos/history/shell.jsonl with known commands

Run index_history()

Query with scope.sources=[History]

Assert only history chunks returned, correct metadata populated

Idempotent reindex

Run index_history() twice

Assert row count does not double (upsert by chunk_id)

CRITICAL edge case tests (add these)

UTF-8 boundary handling: output_snippet with multi-byte char at truncation boundary => safe truncation without corruption

Workspace enforcement: DB query `SELECT COUNT(*) FROM chunks WHERE source='history' AND workspace != 'global'` => returns 0

Manual quick test

Run TalkOS and execute 3 commands (ensures capture writes JSONL).

Cross-ref: M5-ST-0801.5-IMPLEMENTATION

Trigger history indexing (the same way logs indexing is triggered in ST-0802).

Cross-ref: M5-ST-0802-IMPLEMENTATION

Run: /search history:"cargo"

Expect:

Hits only from .talkos/history/shell.jsonl

source_subtype="shell" (not "history" — avoids redundancy with source)

time_start_utc_ms == time_end_utc_ms

Non-zero byte_start/byte_end

Acceptance Checklist (LOCKED)

 .talkos/history/shell.jsonl missing => indexes 0 chunks, no crash

 Live-write safety: never indexes partial trailing line

 One line => one chunk, exact byte offsets stored

 Schema v5 fields (v4 evidence columns) populated correctly for every history chunk

 Deterministic chunk IDs (stable across reindex)

 history:"cargo build" scope returns only history chunks

 No regressions to code/docs/logs behavior

References (contracts this plan must match)

ST-0801 (contracts: paths, determinism, evidence fields)

M5-ST-0801-IMPLEMENTATION

ST-0801.5 (history capture source exists at .talkos/history/shell.jsonl)

M5-ST-0801.5-IMPLEMENTATION

ST-0802 (wiring patterns, deterministic ID + upsert philosophy)

Cross-ref: M5-ST-0802-IMPLEMENTATION
