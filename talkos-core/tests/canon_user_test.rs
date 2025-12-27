// ============================================================================
// User-Provided Canon Test Cases
// Tests specific user questions to ensure they route to canon
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_user_provided_canon_questions() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "whats this",
        "who made you",
        "are you a chatbot",
        "tell me who invented talkos",
        "hey whats talkos",
        "what exactly is this",
        "so youre a chatbot right",
        "i wanna know what this is",
        "why was talkos created",
        "what does talkos stand for",
        "is this a real os",
        "can i trust you",
        "is paco talkos",
        "whats different about talkos",
        "can you say i dont know",
        "are you trying to impress me",
        "do i need to memorize commands",
        "am i the boss",
        "will you lie to me",
        "can you disagree with me",
        "do you need my permission",
        "will you ask before deleting",
        "does memory override canon",
        "can you forget things",
        "will you pretend to know",
        "can i see what you remember",
        "is this free",
        "is talkos open source",
        "do i own my data",
        "does this work offline",
        "are you alive",
        "are you sentient",
        "do you know everything",
        "are you watching me",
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
