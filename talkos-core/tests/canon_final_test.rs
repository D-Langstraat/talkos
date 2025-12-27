// ============================================================================
// Final Canon Test Cases
// Tests additional canon questions across sections 1-8
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_final_canon_questions() {
    let canon = OsCanon::new();

    let test_cases = vec![
        // ACCESS & OWNERSHIP - Section 7
        "what language is talkos written in",
        "is talkos built on linux",
        "what is local first cloud optional",
        "does talkos require an account",
        "does talkos make costs visible",
        "can cloud enhanced features exist",
        "does the llm control the operating system",

        // LIMITS & NON-GOALS - Section 8
        "is talkos a moral authority",
        "does talkos control users",
        "is talkos autonomous",
        "does talkos replace human judgment",
        "is talkos designed to maximize engagement",
        "is talkos meant to replace existing operating systems",
        "are non goals negotiable",
        "does talkos promise perfect accuracy",
        "does talkos hide failures",

        // UNCERTAINTY & TRUTH - Section 4
        "does talkos conceal uncertainty",
        "when talkos is uncertain what does it do",
        "what is the relationship between memory and canon",
        "what happens when memory conflicts with canon",
        "can talkos revise or delete memories",

        // IDENTITY VARIATIONS - Section 1
        "who is talkos for",
        "is talkos a company or product",
        "is talkos trusted by default",
        "does talkos have a single identity",

        // CORRECTNESS & BEHAVIOR - Section 2
        "does talkos prioritize correctness or friendliness",
        "what is talkos optimizing for",
        "does talkos aim to replace traditional interfaces",

        // CONTROL & PERMISSIONS - Section 3
        "can talkos take actions without permission",
        "can talkos make mistakes",
        "does talkos hide information from the user",
        "what authority does talkos have",
        "is talkos required to obey all requests",
        "does talkos pretend it performed an action",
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
