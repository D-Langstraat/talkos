// ============================================================================
// File: talkos-core/src/core/canon/os_canon.rs
// Module: OS Canon (Layer 1 - Highest Authority)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// OS-level canonical truths that are immutable and character-independent.
//
// Definition:
//   Facts that are true regardless of which character is active.
//
// Properties:
//   • Must never drift
//   • Must never be overridden by character cards
//   • Must never be editable via SQL or user input
//   • Must survive DB resets
//   • Must be versioned in Git
//
// Examples:
//   • "TalkOS was invented by Doug Langstraat."
//   • "TalkOS is an experimental, character-driven operating system."
//   • Core mission, authorship, foundational identity
//
// Storage:
//   • Rust only (hardcoded, source-controlled)
//   • This is constitutional-level truth
//
// Design Intent:
//   Certain questions must NEVER hit the LLM. They must return
//   exact, deterministic, authoritative answers.
// ============================================================================

use std::collections::HashMap;
use super::matcher::AliasMatcher;

// ----------------------------------------------------------------------------
// OsCanon Structure
// ----------------------------------------------------------------------------

/// OS-level canonical facts (highest authority).
///
/// These facts define TalkOS itself and cannot be overridden
/// by any other layer.
pub struct OsCanon {
    /// Direct fact mappings: question → answer
    facts: HashMap<String, String>,
    
    /// Alias resolver for OS canon questions
    aliases: AliasMatcher,
}

impl OsCanon {
    /// Create and populate OS canon with foundational truths
    pub fn new() -> Self {
        let mut canon = Self {
            facts: HashMap::new(),
            aliases: AliasMatcher::new(),
        };
        
        // Initialize all OS-level canon facts
        canon.initialize_facts();
        canon.initialize_aliases();
        
        canon
    }
    
    /// Initialize OS canon facts
    ///
    /// IMPORTANT: These are the source of truth for TalkOS identity.
    /// Modify with extreme care.
    fn initialize_facts(&mut self) {
        // ====================================================================
        // AUTHORSHIP & ORIGIN
        // ====================================================================
        
        self.add_fact(
            "who invented talkos",
            "TalkOS was invented by Doug Langstraat."
        );
        
        self.add_fact(
            "who created talkos",
            "TalkOS was created by Doug Langstraat."
        );
        
        self.add_fact(
            "who developed talkos",
            "TalkOS was developed by Doug Langstraat."
        );
        
        // ====================================================================
        // WHAT IS TALKOS
        // ====================================================================
        
        self.add_fact(
            "what is talkos",
            "TalkOS is an experimental, character-driven operating system with a voice. \
             It's designed as a voice-first OS where characters provide the interface \
             between the user and the system."
        );
        
        self.add_fact(
            "what does talkos do",
            "TalkOS provides a voice-first operating system experience with character-driven \
             interaction. It combines speech recognition, natural language understanding, \
             and text-to-speech to create a conversational OS interface."
        );
        
        // ====================================================================
        // TALKOS PHILOSOPHY
        // ====================================================================
        
        self.add_fact(
            "what is the philosophy of talkos",
            "TalkOS is built on the principle that an operating system should have a voice \
             and a personality. Characters are not chatbots—they are the OS speaking. \
             The philosophy emphasizes deterministic identity, stable character canon, \
             and truth over hallucination."
        );
        
        // ====================================================================
        // CHARACTER SYSTEM
        // ====================================================================
        
        self.add_fact(
            "what are characters in talkos",
            "Characters in TalkOS are distinct personalities that serve as the voice of \
             the operating system. Each character has unique traits, speaking styles, \
             and perspectives, but they all maintain the same core capabilities and \
             safety guardrails."
        );
        
        self.add_fact(
            "how do characters work in talkos",
            "Characters are implemented as Rust modules that provide layered system prompts. \
             They control tone and personality while maintaining core OS functionality. \
             Characters have deterministic canonical responses for identity-related questions."
        );
    }
    
    /// Initialize aliases for OS canon questions
    ///
    /// These map alternative phrasings to canonical question forms.
    fn initialize_aliases(&mut self) {
        // ====================================================================
        // AUTHORSHIP ALIASES
        // ====================================================================
        
        // Verb variations (talkos - no space)
        self.add_alias("who made talkos", "who invented talkos");
        self.add_alias("who built talkos", "who invented talkos");
        self.add_alias("who is the creator of talkos", "who invented talkos");
        self.add_alias("who is the inventor of talkos", "who invented talkos");
        self.add_alias("who is behind talkos", "who invented talkos");
        
        // CRITICAL: "talk os" with space variations
        self.add_alias("who invented talk os", "who invented talkos");
        self.add_alias("who made talk os", "who invented talkos");
        self.add_alias("who created talk os", "who invented talkos");
        self.add_alias("who developed talk os", "who invented talkos");
        self.add_alias("who built talk os", "who invented talkos");
        self.add_alias("who is the creator of talk os", "who invented talkos");
        self.add_alias("who is the inventor of talk os", "who invented talkos");
        self.add_alias("who is behind talk os", "who invented talkos");
        
        // ====================================================================
        // WHAT IS TALKOS ALIASES
        // ====================================================================
        
        // TalkOS variations (no space)
        self.add_alias("tell me about talkos", "what is talkos");
        self.add_alias("what is this system", "what is talkos");
        self.add_alias("what is this os", "what is talkos");
        self.add_alias("explain talkos", "what is talkos");
        
        // "talk os" with space variations
        self.add_alias("what is talk os", "what is talkos");
        self.add_alias("what does talk os do", "what does talkos do");
        self.add_alias("tell me about talk os", "what is talkos");
        self.add_alias("explain talk os", "what is talkos");
        
        // ====================================================================
        // PHILOSOPHY ALIASES
        // ====================================================================
        
        self.add_alias("what is talkos philosophy", "what is the philosophy of talkos");
        self.add_alias("what are the principles of talkos", "what is the philosophy of talkos");
        self.add_alias("what is the design philosophy", "what is the philosophy of talkos");
        
        // With space
        self.add_alias("what is talk os philosophy", "what is the philosophy of talkos");
        self.add_alias("what are the principles of talk os", "what is the philosophy of talkos");
        
        // ====================================================================
        // CHARACTER SYSTEM ALIASES
        // ====================================================================
        
        // "talk os" variations
        self.add_alias("what are characters in talk os", "what are characters in talkos");
        self.add_alias("how do characters work in talk os", "how do characters work in talkos");
    }
    
    /// Add a canonical fact
    fn add_fact(&mut self, question: &str, answer: &str) {
        let normalized = super::matcher::normalize(question);
        self.facts.insert(normalized, answer.to_string());
    }
    
    /// Add an alias mapping
    fn add_alias(&mut self, alias: &str, canonical: &str) {
        self.aliases.add_alias(alias, canonical);
    }
    
    /// Resolve a question to an OS canon answer
    ///
    /// Returns Some(answer) if this is an OS-level canon question,
    /// None if the question should be handled by lower authority layers.
    pub fn resolve(&self, question: &str) -> Option<String> {
        // Resolve aliases first
        let canonical_question = self.aliases.resolve(question);
        
        // Look up the fact
        self.facts.get(&canonical_question).cloned()
    }
    
    /// Check if a question has an OS canon answer
    pub fn contains(&self, question: &str) -> bool {
        let canonical_question = self.aliases.resolve(question);
        self.facts.contains_key(&canonical_question)
    }
    
    /// Get all canonical questions the OS can answer
    pub fn list_questions(&self) -> Vec<String> {
        let mut questions: Vec<String> = self.facts.keys().cloned().collect();
        questions.sort();
        questions
    }
}

impl Default for OsCanon {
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
    fn test_os_canon_authorship() {
        let canon = OsCanon::new();
        
        // Direct question
        let answer = canon.resolve("who invented talkos");
        assert!(answer.is_some());
        assert!(answer.unwrap().contains("Doug Langstraat"));
        
        // Alias variations
        assert!(canon.resolve("who made talkos").is_some());
        assert!(canon.resolve("who created talkos").is_some());
        assert!(canon.resolve("who built talkos").is_some());
    }
    
    #[test]
    fn test_os_canon_case_insensitive() {
        let canon = OsCanon::new();
        
        // Various casings should all work
        assert!(canon.resolve("Who invented TalkOS?").is_some());
        assert!(canon.resolve("WHO INVENTED TALKOS").is_some());
        assert!(canon.resolve("who invented talkos").is_some());
    }
    
    #[test]
    fn test_os_canon_what_is_talkos() {
        let canon = OsCanon::new();
        
        let answer = canon.resolve("what is talkos");
        assert!(answer.is_some());
        assert!(answer.unwrap().contains("operating system"));
    }
    
    #[test]
    fn test_os_canon_unknown_question() {
        let canon = OsCanon::new();
        
        // Should return None for non-canon questions
        assert!(canon.resolve("what is the weather").is_none());
        assert!(canon.resolve("how much do you like tacos").is_none());
    }
    
    #[test]
    fn test_os_canon_deterministic() {
        let canon = OsCanon::new();
        
        // Same question should always return same answer
        let answer1 = canon.resolve("who invented talkos").unwrap();
        let answer2 = canon.resolve("who invented talkos").unwrap();
        let answer3 = canon.resolve("Who made TalkOS?").unwrap();
        
        assert_eq!(answer1, answer2);
        assert_eq!(answer2, answer3);
    }
    
    #[test]
    fn test_os_canon_space_variations() {
        let canon = OsCanon::new();
        
        // CRITICAL: "talk os" (with space) should work
        let answer_space = canon.resolve("who invented talk os");
        assert!(answer_space.is_some());
        assert!(answer_space.unwrap().contains("Doug Langstraat"));
        
        // All space variations should work
        assert!(canon.resolve("who made talk os").is_some());
        assert!(canon.resolve("who created talk os").is_some());
        assert!(canon.resolve("what is talk os").is_some());
        
        // Space and no-space should return same answer
        let answer_nospace = canon.resolve("who invented talkos").unwrap();
        let answer_withspace = canon.resolve("who invented talk os").unwrap();
        assert_eq!(answer_nospace, answer_withspace);
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
