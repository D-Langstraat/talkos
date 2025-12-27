// ============================================================================
// File: talkos-core/src/core/canon/matcher.rs
// Module: Canon Text Matching
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Provides deterministic text normalization and matching for canon resolution.
//
// This module handles:
//   • Text normalization (lowercase, trim, punctuation removal)
//   • Exact matching
//   • Alias matching (multiple phrasings for same question)
//
// Design principles:
//   • Deterministic (same input always produces same match)
//   • Debuggable (no embeddings, no ML)
//   • Fast (simple string operations)
//
// Examples:
//   "Who invented TalkOS?" → "who invented talkos"
//   "Who made TalkOS?"     → "who invented talkos" (via alias)
// ============================================================================

use std::collections::HashMap;

// ----------------------------------------------------------------------------
// Text Normalization
// ----------------------------------------------------------------------------

/// Normalize text for canon matching.
///
/// Steps:
///   1. Convert to lowercase
///   2. Trim whitespace
///   3. Remove common punctuation
///   4. Collapse multiple spaces to single space
///
/// This creates a canonical form for matching.
pub fn normalize(text: &str) -> String {
    // Convert to lowercase
    let mut normalized = text.to_lowercase();
    
    // Remove common punctuation (but keep spaces and letters)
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
    
    // Collapse multiple spaces and trim
    let words: Vec<&str> = normalized.split_whitespace().collect();
    words.join(" ")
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
///   "who made talkos" → "who invented talkos"
///   "who created talkos" → "who invented talkos"
#[derive(Clone)]
pub struct AliasMatcher {
    /// Maps alias → canonical form
    aliases: HashMap<String, String>,
}

impl AliasMatcher {
    /// Create a new alias matcher with no aliases
    pub fn new() -> Self {
        Self {
            aliases: HashMap::new(),
        }
    }
    
    /// Add an alias mapping
    ///
    /// Both alias and canonical are normalized before storage.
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
}

impl Default for AliasMatcher {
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
    
    #[test]
    fn test_normalize_basic() {
        assert_eq!(normalize("Hello World"), "hello world");
        assert_eq!(normalize("  extra   spaces  "), "extra spaces");
    }
    
    #[test]
    fn test_normalize_punctuation() {
        assert_eq!(normalize("Who invented TalkOS?"), "who invented talkos");
        assert_eq!(normalize("What's TalkOS?"), "what s talkos");
        assert_eq!(normalize("Hello, world!"), "hello world");
    }
    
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
        assert_eq!(
            matcher.resolve("who made talkos"),
            "who invented talkos"
        );
        
        assert_eq!(
            matcher.resolve("who created talkos"),
            "who invented talkos"
        );
        
        // Unknown text (normalized but not aliased)
        assert_eq!(
            matcher.resolve("something else"),
            "something else"
        );
    }
    
    #[test]
    fn test_alias_with_punctuation() {
        let mut matcher = AliasMatcher::new();
        matcher.add_alias("Who made TalkOS?", "who invented talkos");
        
        // Should match despite punctuation
        assert_eq!(
            matcher.resolve("Who made TalkOS?"),
            "who invented talkos"
        );
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
