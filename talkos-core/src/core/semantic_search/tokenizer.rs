// ============================================================================
// File: talkos-core/src/core/semantic_search/tokenizer.rs
// Module: Semantic Search Tokenizer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Cuts text into the words that count for search (ST-0204). The vectorizer uses
// it for both sides, the indexed text and the question, so the same word always
// ends up as the same token.
//
// `tokenize` does this:
//   1. Lowercases text
//   2. Splits on non-alphanumeric characters
//   3. Removes stopwords
//   4. Drops tokens of a single byte
//
// The skill matcher (ai_router/embedding.rs) has a tokenizer of its own with the
// same stopwords, but it keeps single characters.
//
// `says_something` and `telling` are for talk. They use a longer list of small
// words, because a chat holds much more of them than code does.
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
        "the", "a", "an", "of", "to", "and", "or", "is", "are", "was", "were", "be", "on", "in",
        "at", "for", "with", "that", "this", "it", "do", "does", "did", "me", "my", "your", "you",
        "we", "us", "what", "how", "can", "could", "would", "should", "please", "show", "tell",
    ]
    .iter()
    .copied()
    .collect()
}

/// Words that hold a sentence together and never say what it is about. They
/// are a small closed group in a language, unlike the rest of it.
const HOLDS_TOGETHER: &str =
    "a about above across after again against ago all almost along already \
    also although always am among an and another any anybody anyone anything are around as at away \
    back be because been before behind being below beside between both but by can cannot could did \
    do does doing done down during each either else ever every everyone everything few find for \
    from get gets getting give gives go goes going gone got had has have having he her here hers \
    him his how i if in inside instead into is it its just last leaving let made make makes many \
    may maybe me might mine more most much must my never no nobody none nor not nothing now of off \
    often on once one only onto or other others our ours out outside over own perhaps please put \
    quite rather really said same say says shall she should show since so some somebody someone \
    something sometimes soon still such take tell than that the their theirs them then there these \
    they thing things this those though through time to today together told tomorrow too toward \
    under until up upon us use used using very want wanted was way we went were what whatever when \
    whenever where whether which while who whole whom whose why will with within without would yes \
    yesterday yet you your yours";

/// Words that pick from what was just shown.
const PICKS: &str = "ok okay sure first second third fourth fifth thanks thank";

/// Returns true if a message is about something by itself, unlike "yes, do
/// that", "2" or "the second one".
pub fn says_something(text: &str) -> bool {
    let low = text.to_lowercase();
    let mut words = low
        .split(|c: char| !c.is_alphanumeric())
        // A number up to 255 does not count: it is more likely the choice from
        // a list than a subject.
        .filter(|w| !w.is_empty() && w.parse::<u8>().is_err() && w.chars().count() > 1);
    let small: HashSet<&str> = HOLDS_TOGETHER
        .split_whitespace()
        .chain(PICKS.split_whitespace())
        .collect();
    words.any(|w| !small.contains(w))
}

/// Words that people meet each other with.
const GREETS: &str = "hey hi hiya hello howdy yo sup greetings morning afternoon evening night";

/// "Hey Paco", "good morning", "heyyy": a hello and nothing else. It is over
/// once it is said, and so is the answer to it.
pub fn is_a_hello(text: &str) -> bool {
    const MOST: usize = 6;
    // "Heyyy" and "hellooo".
    let once = |word: &str| {
        let mut letters: Vec<char> = word.chars().collect();
        letters.dedup();
        letters.into_iter().collect::<String>()
    };
    let greets: HashSet<String> = GREETS.split_whitespace().map(once).collect();
    let small: HashSet<&str> = HOLDS_TOGETHER
        .split_whitespace()
        .chain(["good", "paco", "talkos", "buddy", "friend", "man"])
        .collect();
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let greets = |word: &&str| greets.contains(&once(word));
    words.len() <= MOST
        && words.iter().any(greets)
        && words
            .iter()
            .all(|word| greets(word) || small.contains(word))
}

/// The words of a question that say what it is about, without their plural.
/// All of its words when it has no others.
pub fn telling(text: &str) -> Vec<String> {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1)
        .collect();
    let small: HashSet<&str> = HOLDS_TOGETHER.split_whitespace().collect();
    let about: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !small.contains(w))
        .collect();
    let kept = if about.is_empty() { words } else { about };
    kept.into_iter()
        .map(|w| match w.strip_suffix('s') {
            // Short words and those with "ss" keep their end, so "bus" and
            // "glass" stay whole.
            Some(one) if one.chars().count() > 3 && !one.ends_with('s') => one.to_string(),
            _ => w.to_string(),
        })
        .collect()
}

// ============================================================================
// Tokenizer
// ============================================================================

/// Cuts text into the words that search compares.
///
/// Steps:
///   1. Convert to lowercase
///   2. Split on non-alphanumeric characters
///   3. Filter out empty strings
///   4. Remove stopwords
///   5. Drop tokens that are only one byte long
///
/// # Arguments
/// * `text` - Input text to tokenize
///
/// # Returns
/// Vector of tokens (all lowercase, no stopwords)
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

    /// The words come back in order, without "the".
    #[test]
    fn test_tokenize_basic() {
        let tokens = tokenize("The quick brown fox");
        assert_eq!(tokens, vec!["quick", "brown", "fox"]);
    }

    /// Capitals become small letters.
    #[test]
    fn test_tokenize_lowercase() {
        let tokens = tokenize("HELLO WORLD");
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    /// Stopwords are removed wherever they stand.
    #[test]
    fn test_tokenize_removes_stopwords() {
        let tokens = tokenize("the quick and the lazy");
        assert_eq!(tokens, vec!["quick", "lazy"]);
    }

    /// Single letters are dropped.
    #[test]
    fn test_tokenize_drops_short_tokens() {
        let tokens = tokenize("a b c hello world");
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    /// Punctuation separates words and does not become part of them.
    #[test]
    fn test_tokenize_splits_on_punctuation() {
        let tokens = tokenize("hello, world! how are you?");
        // "how", "are", and "you" are stopwords, so they should be filtered
        assert_eq!(tokens, vec!["hello", "world"]);
    }

    /// The single digits of a version number are dropped.
    #[test]
    fn test_tokenize_handles_numbers() {
        let tokens = tokenize("version 1.2.3 release");
        // Single digits have length 1, so they should be filtered
        assert_eq!(tokens, vec!["version", "release"]);
    }

    /// An empty text has no tokens.
    #[test]
    fn test_tokenize_empty_string() {
        let tokens = tokenize("");
        assert_eq!(tokens, Vec::<String>::new());
    }

    /// A text of stopwords only has no tokens.
    #[test]
    fn test_tokenize_only_stopwords() {
        let tokens = tokenize("the a an of to");
        assert_eq!(tokens, Vec::<String>::new());
    }

    /// The same text gives the same tokens twice.
    #[test]
    fn test_tokenize_deterministic() {
        let text = "The quick brown fox jumps over the lazy dog";
        let tokens1 = tokenize(text);
        let tokens2 = tokenize(text);

        assert_eq!(tokens1, tokens2, "Tokenization should be deterministic");
    }

    /// On a question to a skill, the words that stay are the ones the skill
    /// matcher needs.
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

    /// Code is split at its brackets and signs.
    #[test]
    fn test_tokenize_code_like_text() {
        let tokens = tokenize("fn main() { println!(\"hello\"); }");
        assert_eq!(tokens, vec!["fn", "main", "println", "hello"]);
    }

    /// In spite of the name of the test: single letters are dropped, not kept.
    #[test]
    fn test_tokenize_preserves_meaningful_single_chars() {
        // Single characters should be dropped, even next to a longer word
        let tokens = tokenize("a b c hello");
        assert!(!tokens.contains(&"a".to_string()));
        assert!(!tokens.contains(&"b".to_string()));
        assert!(!tokens.contains(&"c".to_string()));
        assert!(tokens.contains(&"hello".to_string()));
    }

    /// The same text gives the same tokens in three runs.
    #[test]
    fn a_hello_is_told_from_a_question() {
        for hello in [
            "hey paco",
            "Heyyy",
            "helloo there",
            "good morning!",
            "hi, its me",
        ] {
            assert!(is_a_hello(hello), "{hello}");
        }
        for more in [
            "",
            "thanks",
            "hey open the mail",
            "what was my hello text",
            "paco",
        ] {
            assert!(!is_a_hello(more), "{more}");
        }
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

// END OF FILE
