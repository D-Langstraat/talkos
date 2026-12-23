// ============================================================================
// File: talkos-core/src/core/canon/resolver.rs
// Module: Canon Resolution Engine
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Resolves questions through the canon hierarchy with strict priority.
//
// Resolution Order (Phase 1):
//   1. OS Canon (highest authority - never overridden)
//   2. Character Canon (character-specific facts)
//   3. None (question not in canon, continue to routing)
//
// Future Phases:
//   3. Explicit user corrections (session-scoped)
//   4. User-confirmed persistent (pinned) memory
//   5. Non-pinned memory
//   6. Recent conversational context (LLM handles)
//   7. Summarized historical context (LLM handles)
//
// Design Principles:
//   - Lower authority NEVER overrides higher authority
//   - Deterministic (same question = same answer)
//   - Fast (O(1) hash lookups)
//   - Debuggable (clear resolution path)
// ============================================================================

use super::character_canon::CharacterCanon;
use super::os_canon::OsCanon;

// ----------------------------------------------------------------------------
// CanonResolver
// ----------------------------------------------------------------------------

/// Central canon resolution engine.
///
/// Resolves questions through the canon hierarchy:
///   OS Canon -> Character Canon -> None
pub struct CanonResolver {
    /// OS-level canon (Layer 1 - highest authority)
    os_canon: OsCanon,
}

impl CanonResolver {
    /// Create a new canon resolver with OS canon initialized
    pub fn new() -> Self {
        Self {
            os_canon: OsCanon::new(),
        }
    }

    /// Resolve a question through the canon hierarchy with source tracking.
    ///
    /// Arguments:
    ///   question: The user's input text
    ///   character_canon: The active character's canon (from Character trait)
    ///
    /// Returns:
    ///   Some((answer, source)) if the question has a canonical response
    ///   None if the question should proceed to normal routing
    ///
    /// Resolution order:
    ///   1. Check OS canon (universal truths) -> OsCanon
    ///   2. Check character canon (personality facts) -> CharacterCanon
    ///   3. Return None (not in canon)
    pub fn resolve_with_source(
        &self,
        question: &str,
        character_canon: &CharacterCanon,
    ) -> Option<(String, crate::core::inference_router::CanonSource)> {
        use crate::core::inference_router::CanonSource;

        // Layer 1: OS Canon (highest priority)
        if let Some(answer) = self.os_canon.resolve(question) {
            return Some((answer, CanonSource::OsCanon));
        }

        // Layer 2: Character Canon
        if let Some(answer) = character_canon.resolve(question) {
            return Some((answer, CanonSource::CharacterCanon));
        }

        // No canon match - proceed to normal routing
        None
    }

    /// Resolve a question through the canon hierarchy (legacy method).
    ///
    /// This method is kept for backwards compatibility but resolve_with_source
    /// should be preferred for new code.
    pub fn resolve(&self, question: &str, character_canon: &CharacterCanon) -> Option<String> {
        // Layer 1: OS Canon (highest priority)
        if let Some(answer) = self.os_canon.resolve(question) {
            return Some(answer);
        }

        // Layer 2: Character Canon
        if let Some(answer) = character_canon.resolve(question) {
            return Some(answer);
        }

        // No canon match - proceed to normal routing
        None
    }

    /// Check if a question has any canonical answer
    ///
    /// This is useful for diagnostics and testing.
    pub fn has_canon_answer(&self, question: &str, character_canon: &CharacterCanon) -> bool {
        self.os_canon.contains(question) || character_canon.contains(question)
    }

    /// Get the canon layer that would answer this question
    ///
    /// Returns:
    ///   Some("os") if OS canon would answer
    ///   Some("character") if character canon would answer
    ///   None if no canon layer would answer
    pub fn identify_layer(
        &self,
        question: &str,
        character_canon: &CharacterCanon,
    ) -> Option<&'static str> {
        if self.os_canon.contains(question) {
            Some("os")
        } else if character_canon.contains(question) {
            Some("character")
        } else {
            None
        }
    }

    /// Get reference to OS canon (for diagnostics)
    pub fn os_canon(&self) -> &OsCanon {
        &self.os_canon
    }
}

impl Default for CanonResolver {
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
    use crate::core::characters::Character;

    #[test]
    fn test_resolver_os_canon_priority() {
        let resolver = CanonResolver::new();
        let mut char_canon = CharacterCanon::new();

        // Character tries to override OS canon (should fail)
        char_canon.add_fact(
            "who invented talkos",
            "I invented it!", // Wrong!
        );

        // OS canon should win
        let answer = resolver
            .resolve("who invented talkos", &char_canon)
            .unwrap();
        assert!(answer.contains("Doug Langstraat"));
        assert!(!answer.contains("I invented it"));
    }

    #[test]
    fn test_resolver_character_canon() {
        let resolver = CanonResolver::new();
        let mut char_canon = CharacterCanon::new();

        char_canon.add_fact("how much do you like tacos", "I love tacos!");

        // Should resolve from character canon
        let answer = resolver.resolve("how much do you like tacos", &char_canon);
        assert!(answer.is_some());
        assert_eq!(answer.unwrap(), "I love tacos!");
    }

    #[test]
    fn test_resolver_no_canon_match() {
        let resolver = CanonResolver::new();
        let char_canon = CharacterCanon::new(); // Empty

        // Should return None for non-canon questions
        let answer = resolver.resolve("what is the weather", &char_canon);
        assert!(answer.is_none());
    }

    #[test]
    fn test_identify_layer() {
        let resolver = CanonResolver::new();
        let mut char_canon = CharacterCanon::new();

        char_canon.add_fact("how much do you like tacos", "I love them!");

        // OS question
        assert_eq!(
            resolver.identify_layer("who invented talkos", &char_canon),
            Some("os")
        );

        // Character question
        assert_eq!(
            resolver.identify_layer("how much do you like tacos", &char_canon),
            Some("character")
        );

        // No canon
        assert_eq!(
            resolver.identify_layer("what is the weather", &char_canon),
            None
        );
    }

    #[test]
    fn test_has_canon_answer() {
        let resolver = CanonResolver::new();
        let mut char_canon = CharacterCanon::new();

        char_canon.add_fact("do you like tacos", "Yes!");

        // Has canon (OS)
        assert!(resolver.has_canon_answer("who invented talkos", &char_canon));

        // Has canon (character)
        assert!(resolver.has_canon_answer("do you like tacos", &char_canon));

        // No canon
        assert!(!resolver.has_canon_answer("random question", &char_canon));
    }

    #[test]
    fn test_different_characters_different_answers() {
        let resolver = CanonResolver::new();

        // Paco loves tacos
        let mut paco_canon = CharacterCanon::new();
        paco_canon.add_fact("how much do you like tacos", "I love tacos!");

        // Maria doesn't
        let mut maria_canon = CharacterCanon::new();
        maria_canon.add_fact("how much do you like tacos", "Not my favorite.");

        // Same question, different character = different answer
        let paco_answer = resolver
            .resolve("how much do you like tacos", &paco_canon)
            .unwrap();
        let maria_answer = resolver
            .resolve("how much do you like tacos", &maria_canon)
            .unwrap();

        assert_ne!(paco_answer, maria_answer);

        // But OS canon is always the same
        let paco_os = resolver
            .resolve("who invented talkos", &paco_canon)
            .unwrap();
        let maria_os = resolver
            .resolve("who invented talkos", &maria_canon)
            .unwrap();

        assert_eq!(paco_os, maria_os);
    }

    #[test]
    fn test_paco_name_question() {
        use crate::core::characters::paco::PacoCharacter;

        let resolver = CanonResolver::new();
        let paco = PacoCharacter::new();
        let paco_canon = paco.character_canon();

        // Test the new "what is your name" question
        let answer = resolver.resolve("what is your name", paco_canon);
        assert!(
            answer.is_some(),
            "Paco should have a canon answer for 'what is your name'"
        );
        let answer_text = answer.unwrap();
        assert!(answer_text.contains("Paco"), "Answer should mention Paco");
        // Answer is "My name is Paco." - first person using "My"
        assert!(
            answer_text.contains("My") || answer_text.contains("I'm"),
            "Answer should be in first person"
        );

        // Test aliases
        // Note: "introduce yourself" maps to "who is paco" which has a different answer
        let alias_answer1 = resolver.resolve("introduce yourself", paco_canon);
        assert!(
            alias_answer1.is_some(),
            "Alias 'introduce yourself' should work"
        );
        assert!(
            alias_answer1.unwrap().contains("Paco"),
            "Alias answer should mention Paco"
        );

        let alias_answer2 = resolver.resolve("whats your name", paco_canon);
        assert!(
            alias_answer2.is_some(),
            "Alias 'whats your name' should work"
        );
        assert_eq!(
            alias_answer2.unwrap(),
            answer_text,
            "Alias 'whats your name' should return same answer as 'what is your name'"
        );

        // Verify it's character canon, not OS canon
        let (_, source) = resolver
            .resolve_with_source("what is your name", paco_canon)
            .unwrap();
        assert_eq!(
            source,
            crate::core::inference_router::CanonSource::CharacterCanon
        );
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
