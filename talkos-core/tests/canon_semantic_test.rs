// ============================================================================
// Semantic Variations Canon Test
// Tests semantic variations, pronoun forms, shortened forms, etc.
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_semantic_variations() {
    let canon = OsCanon::new();

    let test_cases = vec![
        // SEMANTIC VARIATIONS - Verb Synonyms
        "who created talkos",
        "who built talkos",
        "who designed talkos",
        "who developed talkos",
        "describe talkos",
        "explain talkos",

        // PRONOUN VARIATIONS - Different Forms
        "what are you",
        "who are you",
        "is this a bot",
        "are you just a chatbot",
        "your creator",
        "the creator",

        // SHORTENED/IMPLIED FORMS
        "is memory always right",
        "can memory be wrong",
        "must i use paco",
        "is paco required",
        "what kernel",
        "what language is this",
        "whats the license",

        // WORD ORDER VARIATIONS
        "what talkos is",
        "if you are sentient",
        "memory vs canon",
        "does character affect capabilities",

        // SEMANTIC EQUIVALENTS - Different Phrasing
        "does talkos replace traditional interfaces",
        "will talkos replace guis",
        "can talkos replace my os",
        "will talkos replace windows",

        // QUESTION TYPE VARIATIONS
        "is talkos for productivity",
        "is talkos experimental",
        "is talkos stable",
        "is talkos mature",
        "does talkos use ai",
        "does talkos use llms",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 1, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}
