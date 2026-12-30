// ============================================================================
// File: talkos-core/src/core/canon/matcher.rs
// Module: Canon Text Matching
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides deterministic text normalization and matching for canon resolution.
//
// This module handles:
//   - Text normalization (lowercase, trim, punctuation removal)
//   - Conversational filler removal (tell me, can you, etc.)
//   - Contraction expansion (what's -> what is)
//   - Exact matching
//   - Alias matching (multiple phrasings for same question)
//
// Design principles:
//   - Deterministic (same input always produces same match)
//   - Debuggable (no embeddings, no ML)
//   - Fast (simple string operations)
//
// Examples:
//   "Tell me who invented TalkOS?" -> "who invented talkos"
//   "What's TalkOS?"               -> "what is talkos"
//   "Can you tell me about talk os" -> "about talkos"
// ============================================================================

use std::collections::HashMap;

// ----------------------------------------------------------------------------
// Text Normalization
// ----------------------------------------------------------------------------

/// Normalize text for canon matching.
///
/// Steps:
///   1. Convert to lowercase
///   2. Expand contractions (what's -> what is)
///   3. Normalize "talk os" -> "talkos"
///   4. Replace punctuation with spaces
///   5. Collapse multiple spaces to single space
///   6. Strip leading conversational filler (tell me, can you, etc.)
///   7. Strip trailing filler (right, please, etc.)
///
/// This creates a canonical form for matching. Questions of the canon and the
/// text of the user both go through it, so an expansion that is odd English
/// does no harm: it is just as odd on both sides.
pub fn normalize(text: &str) -> String {
    // Step 1: Convert to lowercase
    let mut normalized = text.to_lowercase();

    // Step 2: Expand contractions BEFORE removing punctuation
    normalized = expand_contractions(&normalized);

    // Step 3: Normalize "talk os" (with space) to "talkos"
    normalized = normalized.replace("talk os", "talkos");

    // Step 4: Remove common punctuation (but keep spaces and letters)
    normalized = normalized
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' ' // Replace punctuation with space
            }
        })
        .collect();

    // Step 5: Collapse multiple spaces and trim
    let words: Vec<&str> = normalized.split_whitespace().collect();
    normalized = words.join(" ");

    // Step 6: Strip leading conversational filler
    normalized = strip_leading_filler(&normalized);

    // Step 7: Strip trailing conversational filler
    normalized = strip_trailing_filler(&normalized);

    normalized
}

/// Expand common contractions to their full forms
///
/// Only whole words are replaced, and the text has to be in lower case.
fn expand_contractions(text: &str) -> String {
    let mut result = text.to_string();

    // Common contractions in questions
    let contractions = [
        ("what's", "what is"),
        ("whats", "what is"),
        ("who's", "who is"),
        ("whos", "who is"),
        ("where's", "where is"),
        ("wheres", "where is"),
        ("when's", "when is"),
        ("whens", "when is"),
        ("how's", "how is"),
        ("hows", "how is"),
        ("why's", "why is"),
        ("whys", "why is"),
        ("that's", "that is"),
        ("thats", "that is"),
        ("it's", "it is"),
        ("its", "it is"), // Note: also possessive, but in questions usually contraction
        ("there's", "there is"),
        ("theres", "there is"),
        ("here's", "here is"),
        ("heres", "here is"),
        // Pronouns with verbs
        ("you're", "you are"),
        ("youre", "you are"),
        ("we're", "we are"),
        ("were", "we are"), // Ambiguous, but in questions usually contraction
        ("they're", "they are"),
        ("theyre", "they are"),
        ("i'm", "i am"),
        ("im", "i am"),
        // Negatives
        ("don't", "do not"),
        ("dont", "do not"),
        ("doesn't", "does not"),
        ("doesnt", "does not"),
        ("didn't", "did not"),
        ("didnt", "did not"),
        ("won't", "will not"),
        ("wont", "will not"),
        ("wouldn't", "would not"),
        ("wouldnt", "would not"),
        ("shouldn't", "should not"),
        ("shouldnt", "should not"),
        ("can't", "can not"),
        ("cant", "can not"),
        ("couldn't", "could not"),
        ("couldnt", "could not"),
        ("isn't", "is not"),
        ("isnt", "is not"),
        ("aren't", "are not"),
        ("arent", "are not"),
        ("wasn't", "was not"),
        ("wasnt", "was not"),
        ("weren't", "were not"),
        ("werent", "were not"),
        ("hasn't", "has not"),
        ("hasnt", "has not"),
        ("haven't", "have not"),
        ("havent", "have not"),
        ("hadn't", "had not"),
        ("hadnt", "had not"),
        // Will/would/have contractions
        ("i'll", "i will"),
        ("ill", "i will"),
        ("you'll", "you will"),
        ("youll", "you will"),
        ("he'll", "he will"),
        ("hell", "he will"),
        ("she'll", "she will"),
        ("shell", "she will"),
        ("we'll", "we will"),
        ("well", "we will"),
        ("they'll", "they will"),
        ("theyll", "they will"),
        ("i'd", "i would"),
        ("id", "i would"),
        ("you'd", "you would"),
        ("youd", "you would"),
        ("he'd", "he would"),
        ("hed", "he would"),
        ("she'd", "she would"),
        ("shed", "she would"),
        ("we'd", "we would"),
        ("wed", "we would"),
        ("they'd", "they would"),
        ("theyd", "they would"),
        ("i've", "i have"),
        ("ive", "i have"),
        ("you've", "you have"),
        ("youve", "you have"),
        ("we've", "we have"),
        ("weve", "we have"),
        ("they've", "they have"),
        ("theyve", "they have"),
    ];

    // Replace contractions with proper word boundary checking
    // We need to split by whitespace, check each word, and reassemble
    let words: Vec<&str> = result.split_whitespace().collect();
    let expanded_words: Vec<String> = words
        .iter()
        .map(|word| {
            // Check if this word matches any contraction exactly
            for (contraction, expansion) in &contractions {
                if word == contraction {
                    return expansion.to_string();
                }
            }
            (*word).to_string()
        })
        .collect();
    result = expanded_words.join(" ");

    result
}

/// Strip leading conversational filler phrases
///
/// They are taken off again and again until none is left, so "okay so tell me
/// who made this" becomes "who made this".
fn strip_leading_filler(text: &str) -> String {
    let filler_phrases = [
        // Polite/conversational openers
        "tell me ",
        "can you tell me ",
        "could you tell me ",
        "please tell me ",
        "i want to know ",
        "i wanna know ",
        "i would like to know ",
        "id like to know ",
        "can you ",
        "could you ",
        "would you ",
        "will you ",
        "please ",
        "hey ",
        "hi ",
        "hello ",
        "so ",
        "okay ",
        "ok ",
        "alright ",
        "do you know ",
        "can you explain ",
        "could you explain ",
        "help me understand ",
        "i need to know ",
        "just curious ",
        "quick question ",
        // Question markers that add no semantic value
        "let me ask you ",
        "i was wondering ",
        "i have a question ",
        "i want to ask ",
        "can i ask ",
    ];

    let mut result = text.to_string();

    // Strip filler phrases (may need multiple passes for stacked fillers)
    let mut changed = true;
    while changed {
        changed = false;
        for filler in &filler_phrases {
            // "Everything" alone doesn't ask whether I know everything.
            let rest = result.strip_prefix(filler);
            if rest.is_some_and(|rest| *filler != "do you know " || rest.contains(' ')) {
                result = result[filler.len()..].to_string();
                changed = true;
                break;
            }
        }
    }

    result.trim().to_string()
}

/// Strip trailing conversational filler
///
/// Each phrase is tried once, in the order of the list.
fn strip_trailing_filler(text: &str) -> String {
    let filler_phrases = [" right", " please", " thanks", " thank you"];

    let mut result = text.to_string();

    for filler in &filler_phrases {
        if result.ends_with(filler) {
            result = result[..result.len() - filler.len()].to_string();
        }
    }

    result.trim().to_string()
}

// ----------------------------------------------------------------------------
// Alias Mapping
// ----------------------------------------------------------------------------

/// Maps multiple phrasings to a canonical question form.
///
/// This allows different ways of asking the same question to resolve
/// to the same canon entry.
///
/// Example:
///   "who made talkos" -> "who invented talkos"
///   "who created talkos" -> "who invented talkos"
#[derive(Clone)]
pub struct AliasMatcher {
    /// Maps alias -> canonical form
    aliases: HashMap<String, String>,
}

impl AliasMatcher {
    /// Create a new alias matcher with no aliases
    ///
    /// It returns every text only normalized until aliases are added.
    pub fn new() -> Self {
        Self {
            aliases: HashMap::new(),
        }
    }

    /// Add an alias mapping
    ///
    /// Both alias and canonical are normalized before storage.
    ///
    /// `alias` is another way to ask, `canonical` the question that it stands
    /// for.
    pub fn add_alias(&mut self, alias: &str, canonical: &str) {
        let alias_norm = normalize(alias);
        let canonical_norm = normalize(canonical);
        self.aliases.insert(alias_norm, canonical_norm);
    }

    /// Resolve text to canonical form, or return normalized input if no alias
    pub fn resolve(&self, text: &str) -> String {
        let normalized = normalize(text);

        // Check if this is an alias
        if let Some(canonical) = self.aliases.get(&normalized) {
            canonical.clone()
        } else {
            normalized
        }
    }

    /// Returns the other phrasings of a question. `canonical` has to be
    /// normalized already.
    pub fn leading_to(&self, canonical: &str) -> Vec<&str> {
        self.aliases
            .iter()
            .filter(|(_, to)| *to == canonical)
            .map(|(alias, _)| alias.as_str())
            .collect()
    }
}

impl Default for AliasMatcher {
    /// The same as `new`, for code that asks for a default value.
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Capitals and extra spaces are gone.
    #[test]
    fn test_normalize_basic() {
        assert_eq!(normalize("TalkOS"), "talkos");
        assert_eq!(normalize("  extra   spaces  "), "extra spaces");
    }

    /// Question marks, commas and an apostrophe in a contraction are gone.
    #[test]
    fn test_normalize_punctuation() {
        assert_eq!(normalize("Who invented TalkOS?"), "who invented talkos");
        assert_eq!(normalize("What's TalkOS?"), "what is talkos");
        assert_eq!(
            normalize("What is TalkOS, exactly?"),
            "what is talkos exactly"
        );
    }

    /// Contractions become whole words, with and without the apostrophe.
    #[test]
    fn test_normalize_contractions() {
        assert_eq!(normalize("what's talkos"), "what is talkos");
        assert_eq!(normalize("whats this"), "what is this");
        assert_eq!(normalize("you're a chatbot"), "you are a chatbot");
        assert_eq!(normalize("don't know"), "do not know");
    }

    /// "Talk os" in two words is the same as "talkos".
    #[test]
    fn test_normalize_talk_os_spacing() {
        assert_eq!(normalize("what is talk os"), "what is talkos");
        assert_eq!(normalize("who invented talk os"), "who invented talkos");
    }

    /// Polite words before a question are taken off.
    #[test]
    fn test_normalize_leading_filler() {
        assert_eq!(
            normalize("tell me who invented talkos"),
            "who invented talkos"
        );
        assert_eq!(
            normalize("can you tell me what talkos is"),
            "what talkos is"
        );
        assert_eq!(normalize("please explain talkos"), "explain talkos");
        assert_eq!(normalize("i want to know what this is"), "what this is");
        assert_eq!(normalize("hey what's talkos"), "what is talkos");
    }

    /// Polite words behind a question are taken off.
    #[test]
    fn test_normalize_trailing_filler() {
        assert_eq!(
            normalize("who invented talkos right"),
            "who invented talkos"
        );
        assert_eq!(normalize("what is talkos please"), "what is talkos");
    }

    /// Several of them are taken off together, on both sides.
    #[test]
    fn test_normalize_multiple_fillers() {
        assert_eq!(
            normalize("hey can you tell me what talkos is please"),
            "what talkos is"
        );
        assert_eq!(normalize("okay so tell me who made this"), "who made this");
    }

    /// An alias leads to its question, and any other text comes back
    /// normalized.
    #[test]
    fn test_alias_matcher() {
        let mut matcher = AliasMatcher::new();

        matcher.add_alias("who made talkos", "who invented talkos");
        matcher.add_alias("who created talkos", "who invented talkos");

        // Exact match
        assert_eq!(
            matcher.resolve("who invented talkos"),
            "who invented talkos"
        );

        // Alias resolution
        assert_eq!(matcher.resolve("who made talkos"), "who invented talkos");

        assert_eq!(matcher.resolve("who created talkos"), "who invented talkos");

        // Unknown text (normalized but not aliased)
        assert_eq!(matcher.resolve("something else"), "something else");
    }

    /// An alias is found with polite words around it.
    #[test]
    fn test_alias_with_filler() {
        let mut matcher = AliasMatcher::new();
        matcher.add_alias("who made talkos", "who invented talkos");

        // Should match even with filler
        assert_eq!(
            matcher.resolve("tell me who made talkos"),
            "who invented talkos"
        );

        assert_eq!(
            matcher.resolve("can you tell me who made talkos please"),
            "who invented talkos"
        );
    }

    /// Texts as people speak them, with several things to clean up at once.
    #[test]
    fn test_comprehensive_normalization() {
        // Real voice input examples
        assert_eq!(normalize("Tell me, what's TalkOS?"), "what is talkos");
        assert_eq!(
            normalize("Can you explain what talk os does?"),
            "explain what talkos does"
        );
        assert_eq!(normalize("Hey, who's the creator?"), "who is the creator");
        assert_eq!(
            normalize("I wanna know if you're a chatbot"),
            "if you are a chatbot"
        );
    }
}

// END OF FILE
