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
//   - Must never drift
//   - Must never be overridden by character cards
//   - Must never be editable via SQL or user input
//   - Must survive DB resets
//   - Must be versioned in Git
//
// Examples:
//   - "TalkOS was invented by Doug Langstraat."
//   - "TalkOS is an experimental, character-driven operating system."
//   - Core mission, authorship, foundational identity
//
// Storage:
//   - lang/en/system.toml, built into the program and source-controlled
//   - This is constitutional-level truth
//
// Design Intent:
//   Certain questions must NEVER hit the LLM. They must return
//   exact, deterministic, authoritative answers. A question that comes
//   close goes to the LLM together with the facts it is about.
// ============================================================================

use super::matcher::{normalize, AliasMatcher};
use crate::core::lang;
use std::collections::{BTreeMap, HashMap};

// ----------------------------------------------------------------------------
// OsCanon Structure
// ----------------------------------------------------------------------------

/// OS-level canonical facts (highest authority).
///
/// These facts define TalkOS itself and cannot be overridden
/// by any other layer.
#[derive(Clone)]
pub struct OsCanon {
    /// Direct fact mappings: question -> answer
    facts: HashMap<String, String>,

    /// Alias resolver for OS canon questions
    aliases: AliasMatcher,

    /// What finds and checks the facts about how TalkOS works
    how: HashMap<String, How>,
}

/// What comes with a fact that follows the code. Such a fact says how TalkOS
/// works, so a test holds it to the code.
#[derive(Clone)]
pub struct How {
    /// Words that questions about it use.
    pub words: String,
    /// A file, and a text that has to be in it.
    pub checks: Vec<(String, String)>,
}

impl OsCanon {
    /// Returns the canon in the language that is spoken now. It is made once for
    /// each language and copied after that.
    pub fn new() -> Self {
        static MADE: lang::Made<OsCanon> = lang::Made::new(BTreeMap::new());
        lang::made_once(&MADE, Self::of_the_facts)
    }

    /// Makes the canon from the facts in the language files. The first question
    /// of a fact is the one it is kept under, and the others become aliases. A
    /// fact without a question is left out.
    fn of_the_facts() -> Self {
        let mut canon = Self {
            facts: HashMap::new(),
            aliases: AliasMatcher::new(),
            how: HashMap::new(),
        };
        for fact in lang::about_the_system() {
            let Some((question, others)) = fact.asks.split_first() else {
                continue;
            };
            let name = normalize(question);
            canon.facts.insert(name.clone(), fact.says);
            for other in others {
                canon.aliases.add_alias(other, question);
            }
            if !fact.checks.is_empty() {
                let (words, checks) = (fact.words, fact.checks);
                canon.how.insert(name, How { words, checks });
            }
        }
        canon
    }

    /// Returns every fact as (question, answer, other ways to ask it, what
    /// checks it), in no particular order.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str, Vec<&str>, Option<&How>)> {
        self.facts.iter().map(|(question, answer)| {
            (
                question.as_str(),
                answer.as_str(),
                self.aliases.leading_to(question),
                self.how.get(question),
            )
        })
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
    ///
    /// Returns true if there is one. The answer itself comes from `resolve`.
    pub fn contains(&self, question: &str) -> bool {
        let canonical_question = self.aliases.resolve(question);
        self.facts.contains_key(&canonical_question)
    }

    /// Get all canonical questions the OS can answer
    ///
    /// They are normalized and sorted by the alphabet.
    pub fn list_questions(&self) -> Vec<String> {
        let mut questions: Vec<String> = self.facts.keys().cloned().collect();
        questions.sort();
        questions
    }
}

impl Default for OsCanon {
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

    /// Different ways to ask who made TalkOS lead to its author.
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

    /// Capitals make no difference.
    #[test]
    fn test_os_canon_case_insensitive() {
        let canon = OsCanon::new();

        // Various casings should all work
        assert!(canon.resolve("Who invented TalkOS?").is_some());
        assert!(canon.resolve("WHO INVENTED TALKOS").is_some());
        assert!(canon.resolve("who invented talkos").is_some());
    }

    /// The most basic question has its answer.
    #[test]
    fn test_os_canon_what_is_talkos() {
        let canon = OsCanon::new();

        let answer = canon.resolve("what is talkos");
        assert!(answer.is_some());
        assert!(answer.unwrap().contains("operating system"));
    }

    /// Questions about anything else are not answered from the canon.
    #[test]
    fn test_os_canon_unknown_question() {
        let canon = OsCanon::new();

        // Should return None for non-canon questions
        assert!(canon.resolve("what is the weather").is_none());
        assert!(canon.resolve("how much do you like tacos").is_none());
    }

    /// The same question always gets the same answer, however it is asked.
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

    /// "Talk os" in two words is found like "talkos".
    #[test]
    fn test_os_canon_space_variations() {
        let canon = OsCanon::new();

        // "talk os" (with space) should work via normalize()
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

    /// One question from each of several subjects has an answer.
    #[test]
    fn test_comprehensive_coverage() {
        let canon = OsCanon::new();

        // Test samples from each section
        assert!(canon.resolve("is talkos a chatbot").is_some());
        assert!(canon.resolve("what makes talkos different").is_some());
        assert!(canon.resolve("who is in control of talkos").is_some());
        assert!(canon.resolve("what is memory in talkos").is_some());
        assert!(canon.resolve("what are characters in talkos").is_some());
        assert!(canon
            .resolve("is consent required for actions that change user data")
            .is_some());
        assert!(canon.resolve("is talkos open source").is_some());
        assert!(canon.resolve("is talkos sentient").is_some());
        assert!(canon
            .resolve("will talkos support multiple characters")
            .is_some());
    }

    /// Questions the way people speak them are found, with polite words and
    /// contractions.
    #[test]
    fn test_conversational_patterns_via_normalize() {
        let canon = OsCanon::new();

        // These should all work via normalize() stripping conversational filler
        assert!(canon.resolve("tell me who invented talkos").is_some());
        assert!(canon.resolve("can you tell me what talkos is").is_some());
        assert!(canon.resolve("whats this").is_some()); // what's -> what is, this maps to talkos
        assert!(canon.resolve("hey are you a chatbot").is_some());
        assert!(canon.resolve("i wanna know if you're sentient").is_some());
        assert!(canon.resolve("will you lie to me").is_some()); // will you -> stripped, lie to me -> does talkos pretend
        assert!(canon.resolve("whats different about talk os").is_some()); // whats -> what is, talk os -> talkos
        assert!(canon.resolve("will you ask before deleting").is_some()); // will you -> stripped, ask before deleting
    }

    /// Questions about access, control, data and ads have an answer.
    #[test]
    fn test_new_expansion_questions() {
        let canon = OsCanon::new();

        // One group for each section of the facts.
        // Section 1: Version identity
        assert!(canon.resolve("what version is talkos").is_some());
        assert!(canon.resolve("what version is this").is_some());

        // Section 3: Access & Permissions
        assert!(canon.resolve("what can you access").is_some());
        assert!(canon.resolve("can you read my files").is_some());
        assert!(canon.resolve("can you see my screen").is_some());
        assert!(canon
            .resolve("can you run commands automatically")
            .is_some());

        // Section 4: Canon Hierarchy
        assert!(canon.resolve("what is os canon").is_some());
        assert!(canon.resolve("what is the order of truth").is_some());
        assert!(canon
            .resolve("what happens if you contradict yourself")
            .is_some());

        // Section 5: Character Identity
        assert!(canon.resolve("who am i talking to").is_some());
        assert!(canon.resolve("what character is active").is_some());
        assert!(canon.resolve("is paco an ai").is_some());
        assert!(canon.resolve("is paco real").is_some());

        // Section 6: Control & Configuration
        assert!(canon.resolve("how do i change characters").is_some());
        assert!(canon.resolve("how do i turn off cloud").is_some());
        assert!(canon.resolve("how do i delete my memory").is_some());

        // Section 7: Data, Cloud, Training, Sharing
        assert!(canon.resolve("do you send my data to the cloud").is_some());
        assert!(canon.resolve("do you train on my data").is_some());
        assert!(canon.resolve("do you share my data").is_some());
        assert!(canon.resolve("where is my data stored").is_some());

        // Section 8: Ads, Manipulation, Engagement
        assert!(canon.resolve("do you run ads").is_some());
        assert!(canon.resolve("do you manipulate users").is_some());
        assert!(canon.resolve("are you trying to keep me engaged").is_some());
    }

    /// When this fails, the code that a fact describes has changed. Read the
    /// fact, make it true again, and only then change its check.
    #[test]
    fn how_it_works_matches_the_code() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let canon = OsCanon::new();
        assert!(canon.how.len() > 20);
        for (question, how) in &canon.how {
            assert!(
                !how.words.is_empty() && !how.checks.is_empty(),
                "{question}"
            );
            for (file, text) in &how.checks {
                let code = std::fs::read_to_string(root.join(file)).unwrap_or_default();
                // What is said is in the language file.
                assert!(
                    code.contains(text) || crate::core::lang::ENGLISH.contains(text),
                    "{question}: {file} no longer has {text}"
                );
            }
            let shown = super::super::live::fill_in(
                &canon.facts[question],
                &crate::core::settings::Settings::default(),
            );
            assert!(!shown.contains(['{', '}']), "{question}: {shown}");
        }
    }

    /// What the canon tells people to say has to mean something.
    #[test]
    fn what_the_canon_says_to_say_is_understood() {
        use crate::core::assistant::engine::is_built_in;
        let canon = OsCanon::new();
        for question in canon.how.keys() {
            for said in canon.facts[question].split('"').skip(1).step_by(2) {
                assert!(
                    said == "forget" || is_built_in(said),
                    "{question}: \"{said}\" means nothing"
                );
            }
        }
    }
}

// END OF FILE
