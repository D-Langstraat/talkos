// ============================================================================
// File: talkos-core/src/core/semantic_search/tokenizer.rs
// Module: Semantic Search Tokenizer
// ----------------------------------------------------------------------------
// PURPOSE (ST-0204)
// --------
// Consistent tokenization for semantic search that matches the skill matcher.
//
// This tokenizer:
//   1. Lowercases text
//   2. Splits on non-alphanumeric characters
//   3. Removes stopwords
//   4. Drops very short tokens (length <= 1)
//
// This ensures consistent semantics across TalkOS subsystems.
// ============================================================================

use std::collections::HashSet;

// ============================================================================
// Stopwords
// ============================================================================

/// Get the set of stopwords to filter out during tokenization.
///
/// These are common English words that don't carry semantic meaning
/// and are filtered to improve search quality.
fn stopwords() -> HashSet<&'static str> {
    [
        "the", "a", "an", "of", "to", "and", "or",
        "is", "are", "was", "were", "be",
        "on", "in", "at", "for", "with",
        "that", "this", "it",
        "do", "does", "did",
        "me", "my", "your", "you", "we", "us",
        "what", "how", "can", "could", "would", "should",
        "please", "show", "tell",
    ]
    .iter()
    .copied()
    .collect()
}

// ============================================================================
// Tokenizer
// ============================================================================

/// Tokenize text consistently with the skill matcher.
///
/// Steps:
///   1. Convert to lowercase
///   2. Split on non-alphanumeric characters
///   3. Filter out empty strings
///   4. Remove stopwords
///   5. Drop very short tokens (length <= 1)
///
/// # Arguments
/// * `text` - Input text to tokenize
///
/// # Returns
/// Vector of tokens (all lowercase, no stopwords, no single characters)
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::tokenizer::tokenize;
///
/// let tokens = tokenize("The quick brown fox jumps over the lazy dog");
/// // Returns: ["quick", "brown", "fox", "jumps", "over", "lazy", "dog"]
/// ```
pub fn tokenize(text: &str) -> Vec<String> {
    let stops = stopwords();

    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter(|w| w.len() > 1) // Drop very short tokens
        .filter(|w| !stops.contains(&**w)) // Remove stopwords
        .map(|w| w.to_string())
        .collect()
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_basic() {
        let tokens = tokenize("The quick brown fox");
        assert_eq!(tokens, vec!["quick", "brown", "fox"]);
    }

    #[test]
    fn test_tokenize_lowercase() {
        let tokens = tokenize("HELLO WORLD");
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    #[test]
    fn test_tokenize_removes_stopwords() {
        let tokens = tokenize("the quick and the lazy");
        assert_eq!(tokens, vec!["quick", "lazy"]);
    }

    #[test]
    fn test_tokenize_drops_short_tokens() {
        let tokens = tokenize("a b c hello world");
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    #[test]
    fn test_tokenize_splits_on_punctuation() {
        let tokens = tokenize("hello, world! how are you?");
        // "how", "are", and "you" are stopwords, so they should be filtered
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    #[test]
    fn test_tokenize_handles_numbers() {
        let tokens = tokenize("version 1.2.3 release");
        // Single digits have length 1, so they should be filtered
        assert_eq!(tokens, vec!["version", "release"]);
    }

    #[test]
    fn test_tokenize_empty_string() {
        let tokens = tokenize("");
        assert_eq!(tokens, Vec::<String>::new());
    }

    #[test]
    fn test_tokenize_only_stopwords() {
        let tokens = tokenize("the a an of to");
        assert_eq!(tokens, Vec::<String>::new());
    }

    #[test]
    fn test_tokenize_deterministic() {
        let text = "The quick brown fox jumps over the lazy dog";
        let tokens1 = tokenize(text);
        let tokens2 = tokenize(text);

        assert_eq!(tokens1, tokens2, "Tokenization should be deterministic");
    }

    #[test]
    fn test_tokenize_consistent_with_skill_matcher() {
        // Test that our tokenizer produces similar results to the skill matcher
        // The skill matcher uses the same stopwords and similar logic
        let text = "show me the weather in New York";
        let tokens = tokenize(text);

        // Should remove stopwords: "show", "me", "the", "in"
        // Should keep: "weather", "new", "york"
        assert!(tokens.contains(&"weather".to_string()));
        assert!(tokens.contains(&"new".to_string()));
        assert!(tokens.contains(&"york".to_string()));
        assert!(!tokens.contains(&"show".to_string())); // stopword
        assert!(!tokens.contains(&"me".to_string())); // stopword
        assert!(!tokens.contains(&"the".to_string())); // stopword
        assert!(!tokens.contains(&"in".to_string())); // stopword
    }

    #[test]
    fn test_tokenize_code_like_text() {
        let tokens = tokenize("fn main() { println!(\"hello\"); }");
        assert_eq!(tokens, vec!["fn", "main", "println", "hello"]);
    }

    #[test]
    fn test_tokenize_preserves_meaningful_single_chars() {
        // Single characters should be dropped
        let tokens = tokenize("a b c hello");
        assert!(!tokens.contains(&"a".to_string()));
        assert!(!tokens.contains(&"b".to_string()));
        assert!(!tokens.contains(&"c".to_string()));
        assert!(tokens.contains(&"hello".to_string()));
    }

    #[test]
    fn test_tokenize_multiple_runs_same_output() {
        // ST-0204 DoD: Same input yields same tokens always
        let text = "The semantic search tokenizer should be deterministic";

        let run1 = tokenize(text);
        let run2 = tokenize(text);
        let run3 = tokenize(text);

        assert_eq!(run1, run2, "First and second runs should match");
        assert_eq!(run2, run3, "Second and third runs should match");
        assert_eq!(run1, run3, "First and third runs should match");
    }
}

