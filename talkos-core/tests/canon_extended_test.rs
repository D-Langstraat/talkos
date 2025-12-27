// ============================================================================
// Extended Canon Test Cases
// Tests additional canon questions across sections 2-6 and 9
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_extended_canon_questions() {
    let canon = OsCanon::new();

    let test_cases = vec![
        // FUTURE INTENT - Section 9
        "will talkos support multiple characters",
        "will there be multiple conversations",
        "will canon expand",
        "will matching get better",
        "can i use talkos daily",
        "is daily use a goal",

        // CHARACTER QUESTIONS - Section 5
        "what are characters",
        "can characters change facts",
        "do characters contradict",
        "can i create a character",
        "does changing characters change how talkos works",

        // SAFETY & CONSENT - Section 6
        "does talkos ask before deleting",
        "can i undo actions",
        "can i export memory",
        "can i disable memory",
        "is memory transparent",
        "can i control memory",

        // AUTHORITY VARIATIONS - Section 3
        "when can talkos refuse",
        "how does talkos refuse",
        "can talkos ask for clarification",
        "is refusal an error",
        "does talkos separate suggesting from doing",

        // MEMORY SPECIFICS - Section 4
        "what is pinned memory",
        "how is pinned memory created",
        "can pinned memory be changed",
        "does talkos infer facts about users",
        "does talkos fabricate evidence",

        // PHILOSOPHY & DESIGN - Section 2
        "what does voice first mean",
        "what does character driven mean",
        "is helpful more important than impressive",
        "does talkos value user time",
        "does talkos prefer deterministic or creative behavior",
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
