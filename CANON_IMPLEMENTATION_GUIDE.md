# TalkOS Canon System Implementation Guide
**Date:** December 27, 2025  
**Status:** Ready for Implementation  
**Priority:** High - Fixes "whats this" regression

---

## 🎯 Overview

This guide covers implementing the streamlined canon system with improved `normalize()` function and reduced alias count.

---

## 📋 Implementation Checklist

### Step 1: Update `matcher.rs` ✅ (Complete - paste ready)
**File:** `E:\TalkOSrepo\talkos\talkos-core\src\core\canon\matcher.rs`

**Status:** Full replacement provided in conversation above

**What it does:**
- Expands contractions (`what's` → `what is`, `you're` → `you are`)
- Strips conversational filler (`tell me`, `can you`, `please`, etc.)
- Normalizes `talk os` → `talkos`
- Handles all conversational patterns automatically

**Test it:**
```bash
cargo test -p talkos-core --lib canon::matcher
```

---

### Step 2: Update `os_canon.rs` ⚠️ (Needs pronoun fix)
**File:** `E:\TalkOSrepo\talkos\talkos-core\src\core\canon\os_canon.rs`

**Status:** Needs one critical addition

**The Bug:**
- `"whats this"` is now going to LLM instead of canon
- `normalize()` correctly converts `"whats this"` → `"what is this"`
- But we're missing the alias: `"what is this"` → `"what is talkos"`

**The Fix:**
Add these pronoun→topic aliases to Section 1 (around line ~850):

```rust
// "what is talkos" - synonyms
self.add_alias("describe talkos", "what is talkos");
self.add_alias("what is this system", "what is talkos");
self.add_alias("what is this os", "what is talkos");
self.add_alias("what kind of system is talkos", "what is talkos");
self.add_alias("what are you", "what is talkos");
self.add_alias("what is this thing", "what is talkos");
self.add_alias("what am i talking to", "what is talkos");
self.add_alias("what am i using", "what is talkos");
self.add_alias("define talkos", "what is talkos");
self.add_alias("what type of system is this", "what is talkos");
self.add_alias("what kind of os is this", "what is talkos");

// CRITICAL ADDITIONS - Pronoun reference resolution
self.add_alias("what is this", "what is talkos");
self.add_alias("who are you", "what is talkos");
```

**Why this is semantic, not conversational:**
- `normalize()` can't know "this" = "talkos" (that's context-dependent)
- These are **pronoun → topic mappings**, not filler patterns
- Must be in the alias list

**Test it:**
```bash
cargo build -p talkos-core
cargo test -p talkos-core --lib canon::os_canon
```

Then test in shell:
```
talkos> whats this
# Should return canon answer, not hit LLM
```

---

### Step 3: Additional Pronoun Aliases to Consider

Look through the current canon and add pronoun variations for other key questions:

**For "who invented talkos":**
```rust
self.add_alias("who created you", "who invented talkos");  // Already have
self.add_alias("who made you", "who invented talkos");     // Already have
self.add_alias("your creator", "who invented talkos");     // Add this
self.add_alias("the creator", "who invented talkos");      // Add this
```

**For "are you a chatbot":**
```rust
self.add_alias("are you a chatbot", "is talkos a chatbot");  // Already have
self.add_alias("are you a bot", "is talkos a chatbot");      // Already have
// These are good
```

**For "are you sentient":**
```rust
self.add_alias("are you sentient", "is talkos sentient");    // Already have
self.add_alias("are you conscious", "is talkos sentient");   // Already have
self.add_alias("are you alive", "is talkos sentient");       // Already have
// These are good
```

---

## 🧪 Testing Strategy

### Phase 1: Unit Tests
```bash
# Test matcher normalization
cargo test -p talkos-core --lib canon::matcher::tests

# Test canon resolution
cargo test -p talkos-core --lib canon::os_canon::tests
```

### Phase 2: Integration Tests (Shell)
Create a test file: `canon_test_inputs.txt`

```
whats this
what is this
who are you
are you a chatbot
tell me who invented talkos
can you tell me what this is
hey whats talkos
i wanna know if youre sentient
are you alive
is this free
who made you
your creator
the creator
what does talkos stand for
```

Then test each one:
```bash
cat canon_test_inputs.txt | while read line; do
  echo "Testing: $line"
  echo "$line" | cargo run --bin talkos-shell
done
```

**Expected:** ALL should hit canon, NONE should hit LLM

### Phase 3: Voice Input Simulation
Test with messy voice-like input:

```
tell me, uh, what's this?
hey can you tell me who made talkos please
okay so like what is talk os
i wanna know if you're a chatbot right
```

**Expected:** All should normalize and hit canon

---

## 📊 Success Metrics

After implementation:

✅ **Alias Count:** ~250-280 (down from ~1000+)  
✅ **Canon Hit Rate:** >95% for known questions with conversational variations  
✅ **Maintenance:** Much easier - only semantic aliases need updating  
✅ **Performance:** Faster (fewer alias lookups)  

---

## 🔍 Debugging Tips

### If a question isn't hitting canon:

1. **Check normalization output:**
   Add debug logging to `matcher.rs`:
   ```rust
   pub fn normalize(text: &str) -> String {
       let result = /* normalization logic */;
       eprintln!("[NORMALIZE] '{}' → '{}'", text, result);
       result
   }
   ```

2. **Check if alias exists:**
   In `os_canon.rs`, add logging in `resolve()`:
   ```rust
   pub fn resolve(&self, question: &str) -> Option<String> {
       let canonical = self.aliases.resolve(question);
       eprintln!("[RESOLVE] '{}' → canonical: '{}'", question, canonical);
       
       let result = self.facts.get(&canonical).cloned();
       eprintln!("[RESOLVE] Found in facts: {}", result.is_some());
       result
   }
   ```

3. **Check facts map:**
   ```rust
   eprintln!("[FACTS] Available: {:?}", self.facts.keys().collect::<Vec<_>>());
   ```

---

## 🚀 Rollout Plan

1. **Implement `matcher.rs` changes** (paste full file)
2. **Add pronoun aliases to `os_canon.rs`** (targeted additions)
3. **Run unit tests**
4. **Run integration tests with test inputs**
5. **Deploy to dev environment**
6. **Monitor canon hit rate**
7. **Iterate on any missed patterns**

---

## 📝 Future Improvements

### After this is stable:

1. **Add fuzzy matching** for typos (Levenshtein distance ≤2)
2. **Add metrics collection** for canon hit/miss rates
3. **Expand to character-specific canon** (Layer 2)
4. **Consider stemming** for verb variations (run/running/ran)

---

## 🐛 Known Issues

### Issue: "whats this" going to LLM
**Status:** 🔴 Active  
**Cause:** Missing pronoun alias `"what is this"` → `"what is talkos"`  
**Fix:** Add alias (see Step 2)  
**Priority:** Critical

### Issue: Potential over-stripping of filler
**Status:** 🟡 Monitor  
**Cause:** `strip_leading_filler()` might strip valid content in edge cases  
**Example:** "Tell me more about Paris" → "more about Paris" (could lose "tell me" context)  
**Fix:** Monitor in practice; may need to refine filler list  
**Priority:** Low (unlikely in TalkOS context)

---

## 📚 Reference

### Files Modified:
1. `/talkos-core/src/core/canon/matcher.rs` (full replacement)
2. `/talkos-core/src/core/canon/os_canon.rs` (add ~10 pronoun aliases)

### Version Info:
- **matcher.rs:** v2.7.0 (with expanded normalize())
- **os_canon.rs:** v2.6.1 → v2.6.2 (with pronoun aliases)

### Key Concepts:
- **Conversational patterns** = handled by `normalize()` (tell me, can you, what's)
- **Semantic variations** = handled by aliases (made/created, you/talkos, this/talkos)
- **Pronoun resolution** = aliases (`"what is this"` → `"what is talkos"`)

---

## ✅ Implementation Complete When:

- [ ] `matcher.rs` updated with new `normalize()`
- [ ] `os_canon.rs` has pronoun aliases added
- [ ] All unit tests pass
- [ ] "whats this" hits canon (not LLM)
- [ ] All test inputs from `canon_test_inputs.txt` hit canon
- [ ] Alias count reduced to ~250-280

---

**Questions?** Check the conversation history or test incrementally.

Good luck! 🚀
