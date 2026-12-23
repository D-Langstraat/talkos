// ============================================================================
// File: talkos-core/src/core/canon/character_canon.rs
// Module: Character Canon (Layer 2)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Character-specific canonical facts that differentiate characters.
//
// Definition:
//   Facts that define who a character IS, not what TalkOS is.
//
// Examples:
//   - "How much do you like tacos?"
//     -> Paco: enthusiastic
//     -> Maria: dismissive
//     -> Cortex: irrelevant
//
//   - "What's your favorite color?"
//     -> Different per character
//
// Storage:
//   - Phase 1 (now): Rust-defined, hardcoded
//   - Phase 2 (future): SQL-backed overrides for custom characters
//
// Design:
//   - Character canon NEVER contradicts OS canon
//   - Personality-specific stable facts
//   - Deterministic responses (same question = same answer)
// ============================================================================

use super::matcher::AliasMatcher;
use std::collections::HashMap;

// ----------------------------------------------------------------------------
// CharacterCanon Structure
// ----------------------------------------------------------------------------

/// Character-specific canonical responses.
///
/// Each character has their own CharacterCanon instance with facts
/// that reflect their unique personality and preferences.
#[derive(Clone)]
pub struct CharacterCanon {
    /// Direct fact mappings: question -> answer
    facts: HashMap<String, String>,

    /// Alias resolver for this character's canon
    aliases: AliasMatcher,
}

impl CharacterCanon {
    /// Create an empty character canon
    pub fn new() -> Self {
        Self {
            facts: HashMap::new(),
            aliases: AliasMatcher::new(),
        }
    }

    /// Add a canonical fact for this character
    ///
    /// The question is normalized before storage.
    pub fn add_fact(&mut self, question: &str, answer: &str) {
        let normalized = super::matcher::normalize(question);
        self.facts.insert(normalized, answer.to_string());
    }

    /// Add an alias mapping for character-specific questions
    pub fn add_alias(&mut self, alias: &str, canonical: &str) {
        self.aliases.add_alias(alias, canonical);
    }

    /// Resolve a question to a canonical answer
    ///
    /// Returns Some(answer) if this character has a canon response,
    /// None if the question isn't in this character's canon.
    pub fn resolve(&self, question: &str) -> Option<String> {
        // Resolve aliases first
        let canonical_question = self.aliases.resolve(question);

        // Look up the fact
        self.facts.get(&canonical_question).cloned()
    }

    /// Check if this character has a canon response for a question
    pub fn contains(&self, question: &str) -> bool {
        let canonical_question = self.aliases.resolve(question);
        self.facts.contains_key(&canonical_question)
    }

    /// Every fact with the questions that lead to it.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, Vec<&str>)> {
        self.facts.iter().map(|(question, answer)| {
            (
                question.as_str(),
                answer.as_str(),
                self.aliases.leading_to(question),
            )
        })
    }

    /// Get all canonical questions this character can answer
    pub fn list_questions(&self) -> Vec<String> {
        let mut questions: Vec<String> = self.facts.keys().cloned().collect();
        questions.sort();
        questions
    }
}

impl Default for CharacterCanon {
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
    fn test_character_canon_basic() {
        let mut canon = CharacterCanon::new();

        canon.add_fact(
            "how much do you like tacos",
            "I love tacos! They're one of my favorite foods.",
        );

        // Exact match
        assert!(canon.resolve("how much do you like tacos").is_some());

        // Case insensitive
        assert!(canon.resolve("How much do you like tacos?").is_some());

        // Unknown question
        assert!(canon.resolve("what is your favorite color").is_none());
    }

    #[test]
    fn test_character_canon_aliases() {
        let mut canon = CharacterCanon::new();

        canon.add_fact("how much do you like tacos", "I love tacos!");

        canon.add_alias("do you like tacos", "how much do you like tacos");
        canon.add_alias("are you a fan of tacos", "how much do you like tacos");

        // All variations should work
        assert!(canon.resolve("how much do you like tacos").is_some());
        assert!(canon.resolve("do you like tacos").is_some());
        assert!(canon.resolve("are you a fan of tacos").is_some());

        // They should all return the same answer
        let answer1 = canon.resolve("how much do you like tacos").unwrap();
        let answer2 = canon.resolve("do you like tacos").unwrap();
        let answer3 = canon.resolve("are you a fan of tacos").unwrap();

        assert_eq!(answer1, answer2);
        assert_eq!(answer2, answer3);
    }

    #[test]
    fn test_different_characters_different_answers() {
        // Paco loves tacos
        let mut paco_canon = CharacterCanon::new();
        paco_canon.add_fact(
            "how much do you like tacos",
            "I love tacos! They remind me of home.",
        );

        // Maria doesn't like tacos
        let mut maria_canon = CharacterCanon::new();
        maria_canon.add_fact(
            "how much do you like tacos",
            "Not particularly. I prefer sushi.",
        );

        let paco_answer = paco_canon.resolve("how much do you like tacos").unwrap();
        let maria_answer = maria_canon.resolve("how much do you like tacos").unwrap();

        assert_ne!(paco_answer, maria_answer);
        assert!(paco_answer.contains("love"));
        assert!(maria_answer.contains("Not particularly"));
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
