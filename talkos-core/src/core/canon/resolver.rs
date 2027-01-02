// ============================================================================
// File: talkos-core/src/core/canon/resolver.rs
// Module: Canon Resolution Engine
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Resolves questions through the canon hierarchy with strict priority.
//
// Resolution Order:
//   1. OS Canon (highest authority - never overridden)
//   2. Character Canon (character-specific facts)
//   3. None (question not in canon, the caller goes on without it)
//
// Integration:
//   - The assistant uses `resolve` for exact questions, and `related` for
//     facts that a language model gets along with a question.
//   - The InferenceRouter of talkos-shell uses `resolve_with_source`.
//
// Design Principles:
//   - Lower authority NEVER overrides higher authority
//   - Deterministic (same question = same answer)
//   - Fast (O(1) hash lookups for exact questions)
//   - Debuggable (clear resolution path)
// ============================================================================

use super::character_canon::CharacterCanon;
use super::live::fill_in;
use super::os_canon::OsCanon;
use crate::core::settings::Settings;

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
            let answer = fill_in(&answer, &Settings::load().unwrap_or_default());
            return Some((answer, CanonSource::OsCanon));
        }

        // Layer 2: Character Canon
        if let Some(answer) = character_canon.resolve(question) {
            return Some((answer, CanonSource::CharacterCanon));
        }

        // No canon match - proceed to normal routing
        None
    }

    /// Returns what is known about TalkOS itself, for exactly this question. The
    /// facts of the character are left out.
    pub fn resolve_system(&self, question: &str) -> Option<String> {
        let answer = self.os_canon.resolve(question)?;
        Some(fill_in(&answer, &Settings::load().unwrap_or_default()))
    }

    /// Resolve a question through the canon hierarchy.
    ///
    /// The same as resolve_with_source, without saying which canon the answer is
    /// from. Returns None if neither has one.
    pub fn resolve(&self, question: &str, character_canon: &CharacterCanon) -> Option<String> {
        // Layer 1: OS Canon (highest priority)
        if let Some(answer) = self.os_canon.resolve(question) {
            return Some(fill_in(&answer, &Settings::load().unwrap_or_default()));
        }

        // Layer 2: Character Canon
        if let Some(answer) = character_canon.resolve(question) {
            return Some(answer);
        }

        // No canon match - proceed to normal routing
        None
    }

    /// The facts of both canons that a question seems to be about, the closest
    /// first. For questions that match none of them exactly.
    ///
    /// A word that few facts use says more than one that many share. The
    /// system canon comes before the character's when they fit equally well.
    pub fn related<'a>(
        &'a self,
        words: &[&str],
        character_canon: &'a CharacterCanon,
    ) -> Vec<Related<'a>> {
        let system = self
            .os_canon
            .entries()
            .map(|(question, answer, others, how)| {
                let said = how.map_or("", |how| how.words.as_str());
                (question, answer, others, said, how.is_some(), true)
            });
        let character = character_canon
            .entries()
            .map(|(question, answer, others)| (question, answer, others, "", false, false));
        let mut found: Vec<(Vec<bool>, usize, Related)> = system
            .chain(character)
            .map(|(question, answer, others, said, how, system)| {
                let has: Vec<bool> = words
                    .iter()
                    .map(|word| {
                        std::iter::once(question)
                            .chain(others.iter().copied())
                            .chain(std::iter::once(said))
                            .flat_map(str::split_whitespace)
                            .any(|known| same_word(known, word))
                    })
                    .collect();
                let fact = Related {
                    question,
                    answer,
                    how,
                    system,
                    score: 0.0,
                    covers: has.iter().filter(|h| **h).count(),
                };
                // Its own question says more about it than words that go along.
                let asked = words
                    .iter()
                    .filter(|word| question.split_whitespace().any(|own| same_word(own, word)))
                    .count();
                (has, asked, fact)
            })
            .collect();
        // How many facts have each word. A word that is in every fact gets
        // ln(1), which is 0, so it doesn't count at all.
        let shared: Vec<usize> = (0..words.len())
            .map(|i| found.iter().filter(|(has, _, _)| has[i]).count())
            .collect();
        let all = found.len() as f32;
        for (has, asked, fact) in &mut found {
            let words: f32 = has
                .iter()
                .zip(&shared)
                .filter(|(has, _)| **has)
                .map(|(_, shared)| (all / *shared as f32).ln())
                .sum();
            fact.score = words + *asked as f32 * 0.5;
        }
        let mut found: Vec<Related> = found
            .into_iter()
            .map(|(_, _, fact)| fact)
            .filter(|fact| fact.covers > 0)
            .collect();
        // The question itself last, because a map has no order of its own.
        found.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(b.how.cmp(&a.how))
                .then(b.system.cmp(&a.system))
                .then(a.question.cmp(b.question))
        });
        found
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

/// A fact that a question seems to be about.
#[derive(Debug, Clone, PartialEq)]
pub struct Related<'a> {
    pub question: &'a str,
    pub answer: &'a str,
    /// It says how TalkOS works, and follows the code.
    pub how: bool,
    /// From the system canon, which wins over the character's.
    pub system: bool,
    pub score: f32,
    /// How many words of the question it has.
    pub covers: usize,
}

/// Returns whether it is the same word, also with another ending: "remembers",
/// "stored". `known` is the word of the fact, and only `word` may be longer.
fn same_word(known: &str, word: &str) -> bool {
    known == word
        || (known.len() > 3
            && word
                .strip_prefix(known)
                .is_some_and(|end| ["s", "d", "ed", "es", "ing", "red"].contains(&end)))
}

impl Default for CanonResolver {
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
    use crate::core::characters::Character;

    /// A character can not answer over the OS canon.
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

    /// A question that only the character has is answered by it.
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

    /// A question that is in neither canon gives None.
    #[test]
    fn test_resolver_no_canon_match() {
        let resolver = CanonResolver::new();
        let char_canon = CharacterCanon::new(); // Empty

        // Should return None for non-canon questions
        let answer = resolver.resolve("what is the weather", &char_canon);
        assert!(answer.is_none());
    }

    /// The right layer is named for each kind of question.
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

    /// A question counts as answered when one of the two canons has it.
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

    /// Two characters answer the same question differently, and a question
    /// about TalkOS the same.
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

    /// Paco knows his name in the first person, also when it is asked in other
    /// ways.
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

// END OF FILE
