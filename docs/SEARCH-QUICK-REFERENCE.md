# TalkOS Semantic Search - Quick Reference

**Version:** M1
**Date:** 2025-12-30

---

## Commands

### `/search "<query>"`
Search your codebase semantically

**Examples:**
```bash
/search "LLM routing logic"
/search audio capture
/search "how does conversation history work"
```

**Notes:**
- Quotes are optional
- Returns ranked results with relevance scores
- Results are cached for `open`, `show`, `explain` commands

---

### `open <n>`
Print editor commands to open result #n

**Example:**
```bash
talkos> /search "tts backend"
[1] talkos-tts-piper/src/piper_tts.rs:45

talkos> open 1

VS Code: code -g talkos-tts-piper/src/piper_tts.rs:45
Nano:    nano +45 talkos-tts-piper/src/piper_tts.rs
```

**Notes:**
- Prints commands, doesn't execute them
- Copy and paste the command you prefer
- Shows both VS Code and Nano

---

### `show <n>`
Display expanded code snippet for result #n

**Example:**
```bash
talkos> show 1

--- talkos-tts-piper/src/piper_tts.rs:45-55 ---
  35   use std::fs::File;
  36   use std::io::BufReader;
  37
  ...
  45 > pub struct PiperTts {
  46 >     config: PiperConfig,
  47 >     process: Option<Child>,
  48 > }
  49
  50   impl PiperTts {
  51       pub fn new(config: PiperConfig) -> Self {
  ...
--- end ---
```

**Notes:**
- Shows ±10 lines of context
- Match lines marked with `>`
- Always reads fresh from disk

---

### `explain <n>`
Get LLM explanation of result #n

**Example:**
```bash
talkos> explain 1

=== Explanation for talkos-tts-piper/src/piper_tts.rs:45 ===

This is a Rust struct definition for PiperTts, which appears to be a
text-to-speech client using the Piper TTS engine...

=================================
```

**Notes:**
- One-off LLM call (doesn't clutter conversation history)
- Grounded in the code snippet only
- Lower temperature for accuracy
- Says "context missing" if needs more code

---

### `/index`
Build the semantic search index

**Subcommands:**
```bash
/index         # Build index (same as /index build)
/index build   # Build index
/index rebuild # Rebuild from scratch
/index status  # Show index info
```

**Example:**
```bash
talkos> /index

Building semantic search index...
(This may take a minute depending on repo size)

✓ Index built successfully!

  Files indexed: 348
  Chunks created: 4,521
  Build time: 43,287ms
```

**Notes:**
- First index takes ~1 minute for large repos
- Rebuilds are faster (only changed files)
- Run after pulling new code

---

## Workflow Examples

### Example 1: Find and Fix a Bug

```bash
# Search for the bug
talkos> /search "conversation history pruning"

=== Search Results ===
[1] talkos-shell/src/main.rs:672
    Conversation history pruning with LLM summarization
    Relevance: 0.94

# Get context
talkos> show 1

--- talkos-shell/src/main.rs:672-695 ---
 662       /// Prune conversation history when token limit is approaching
 663       pub fn prune_with_llm(&mut self, llm: &dyn LlmClient) {
 664           if self.messages.len() <= 3 {
 665               return; // Keep minimum recent context
 666           }
 667
 668           // Find oldest messages to summarize
 669           let messages_to_summarize = self.messages
 670               .iter()
 671               .take(self.messages.len() - 3)
 672 >             .filter(|m| m.is_original())
 673 >             .collect::<Vec<_>>();
 674 >
 675 >         if messages_to_summarize.is_empty() {
 676 >             return;
 677 >         }
 678
 679           // Generate summary using LLM
 680           let summary = self.summarize_messages(&messages_to_summarize, llm);
 681           ...
 682       }
--- end ---

# Open in editor
talkos> open 1

VS Code: code -g talkos-shell/src/main.rs:672
```

**Then in terminal:**
```bash
code -g talkos-shell/src/main.rs:672
```

---

### Example 2: Understand Unfamiliar Code

```bash
# Search for what you're looking for
talkos> /search "paco pinned memory"

=== Search Results ===
[1] talkos-core/src/core/memory/paco.rs:45
    PACO (Pinned Active Conversation Objects) implementation
    Relevance: 0.96

# Get explanation
talkos> explain 1

=== Explanation for talkos-core/src/core/memory/paco.rs:45 ===

PACO stands for "Pinned Active Conversation Objects". This struct manages
conversation data that should remain in memory and not be pruned during
token management. It's used for critical context that the LLM always needs
to reference, such as user preferences, active tasks, or important facts.

The implementation uses SQLite for persistence and maintains an in-memory
cache for fast access...

=================================

# Now understand the full implementation
talkos> show 1

--- talkos-core/src/core/memory/paco.rs:45-78 ---
  35   use rusqlite::{Connection, params};
  36   use std::sync::Mutex;
  37
  38   /// PACO: Pinned Active Conversation Objects
  39   ///
  40   /// Manages conversation context that should never be pruned:
  41   /// - User preferences and settings
  42   /// - Active tasks and goals
  43   /// - Important facts and decisions
  44   ///
  45 > pub struct Paco {
  46 >     db: Mutex<Connection>,
  47 >     cache: Mutex<HashMap<String, String>>,
  48 > }
  ...
--- end ---
```

---

### Example 3: Quick Code Navigation

```bash
# Find all usages
talkos> /search "RouteDecision"

=== Search Results ===
[1] talkos-core/src/core/inference_router.rs:78
    pub enum RouteDecision { ... }
    Relevance: 0.98

[2] talkos-shell/src/main.rs:1826
    match decision: RouteDecision in voice pipeline
    Relevance: 0.91

[3] talkos-shell/src/main.rs:2248
    CoreToShellMessage::RouteResult { decision, ... }
    Relevance: 0.88

# Jump to definition
talkos> open 1

VS Code: code -g talkos-core/src/core/inference_router.rs:78

# Jump to usage
talkos> open 2

VS Code: code -g talkos-shell/src/main.rs:1826
```

---

## Error Messages

### No Index Found
```
No semantic index found. Run /index to build it.

Tip: first index may take a minute depending on repo size.
```

**Fix:** Run `/index` to build the search index

---

### No Recent Results
```
No recent search results. Run /search "<query>" first.
```

**Fix:** Run `/search` before using `open`, `show`, or `explain`

---

### Invalid Result Number
```
Invalid result number: 5. Try 1..3.
```

**Fix:** Use a valid result number from your last search (1-indexed)

---

### Empty Query
```
[WARN] Usage: /search "<query>"
```

**Fix:** Provide a search query: `/search "your query here"`

---

### LLM Unavailable
```
LLM unavailable. Try again or check backend. (connection refused)
```

**Fix:** Check that Ollama is running: `ollama serve`

---

## Tips

### 1. Natural Language Queries Work
```bash
/search "how does audio capture work"
/search "where is the LLM called"
/search "conversation history pruning logic"
```

---

### 2. Technical Terms Work Too
```bash
/search "AudioCapture struct"
/search "route_text function"
/search "ConversationHistory::add_user_message"
```

---

### 3. Mix and Match
```bash
/search "piper tts backend initialization"
/search "sqlite query conversation_id"
```

---

### 4. Use `show` Before `open`
```bash
# Check if it's the right code
talkos> show 1

# Looks good, open it
talkos> open 1
```

---

### 5. Use `explain` for Unfamiliar Code
```bash
# Find something you don't understand
talkos> /search "tier summary"

# Get an explanation first
talkos> explain 1

# Then dig deeper with show
talkos> show 1
```

---

## Coming Soon (M2)

- **Scopes:** `code:`, `docs:`, `chat:` filters
- **History:** Switch between recent searches
- **Auto-complete:** Suggest queries as you type
- **Incremental index:** Auto-update on file changes
- **Result highlighting:** Syntax coloring in `show`
- **Fuzzy matching:** Better handling of typos
- **Related results:** "Similar to result #1"

---

## Keyboard Shortcuts (Planned)

| Shortcut | Command |
|----------|---------|
| `Ctrl+S` | Quick search prompt |
| `Ctrl+O` | Open top result |
| `Ctrl+E` | Explain top result |
| `↑/↓` | Navigate results |
| `Enter` | Open selected result |

---

## Troubleshooting

### Search Returns No Results

**Try:**
1. Simpler query: `/search "audio"` instead of `/search "audio capture implementation details"`
2. Different words: `/search "tts"` instead of `/search "text-to-speech"`
3. Check index: `/index status`
4. Rebuild index: `/index rebuild`

---

### `show` Command Shows Wrong File

**Reason:** File was modified after indexing

**Fix:** Rebuild the index to reflect latest changes
```bash
/index rebuild
```

---

### `explain` Takes Too Long

**Reason:** LLM is generating response (can take 5-10 seconds)

**Fix:** Be patient, or press `Ctrl+C` to cancel

---

## Support

**Issues:** https://github.com/anthropics/talkos/issues
**Docs:** /home/user/dev/talkos/docs/

---

**Last Updated:** 2025-12-30 (M1 Release)
