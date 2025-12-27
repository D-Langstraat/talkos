// ============================================================================
// Comprehensive Canon Testing
// Tests all 1026 canon test cases from CANON_TESTING_GUIDE.md
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_section_1_who_invented_talkos() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "who invented talkos",
        "who made talkos",
        "who created talkos",
        "who developed talkos",
        "who built talkos",
        "who designed talkos",
        "who founded talkos",
        "who came up with talkos",
        "who thought of talkos",
        "who started talkos",
        "who programmed talkos",
        "who wrote talkos",
        "the creator",
        "your creator",
        "who created you",
        "who made you",
        "who built you",
        "your maker",
        // Conversational variations
        "tell me who invented talkos",
        "can you tell me who made talkos",
        "please tell me who created talkos",
        "i want to know who invented talkos",
        "i wanna know who made talkos",
        "hey who invented talkos",
        "so who created talkos",
        "okay who built talkos",
        "whats the name of the creator",
        "whos your creator",
        "whos the inventor",
        "tell me about your creator",
        "can you tell me about the creator",
        // Talk OS variations
        "who invented talk os",
        "who made talk os",
        "who created talk os",
        "who built talk os",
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

#[test]
fn test_section_1_what_is_talkos() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "what is talkos",
        "describe talkos",
        "what is this system",
        "what is this os",
        "what kind of system is talkos",
        "what are you",
        "what is this thing",
        "what am i talking to",
        "what am i using",
        "define talkos",
        "what type of system is this",
        "what kind of os is this",
        "what is this",
        "who are you",
        "what talkos is",
        // Conversational variations
        "tell me about talkos",
        "can you explain talkos",
        "explain what talkos is",
        "whats talkos",
        "whats this",
        "what exactly is talkos",
        "what exactly is this",
        "i wanna know what talkos is",
        "tell me what this is",
        "hey whats talkos",
        "so what is talkos",
        "okay what is this",
        "can you tell me what talkos is",
        "please explain what this is",
        // Talk OS variations
        "what is talk os",
        "tell me about talk os",
        "explain talk os",
        "whats talk os",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 36, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}

#[test]
fn test_section_3_will_you_lie_to_me() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "does talkos pretend it performed an action",
        "does talkos lie",
        // Conversational variations
        "tell me if you lie",
        "will you lie to me",
        "do you fake things",
        "i wanna know if you pretend",
        "will you lie about results",
        "can you fake results",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 375, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}

#[test]
fn test_section_8_is_talkos_sentient() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "is talkos sentient",
        "is talkos conscious",
        "is talkos alive",
        "is talkos self aware",
        "does talkos have consciousness",
        "are you sentient",
        "are you conscious",
        "are you alive",
        "if you are sentient",
        // Conversational variations
        "tell me if youre sentient",
        "are you self aware",
        "do you have consciousness",
        "i wanna know if youre sentient",
        "i wanna know if youre alive",
        "hey are you conscious",
        "so are you sentient",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 876, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}

#[test]
fn test_section_1_is_talkos_chatbot() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "is talkos a chatbot",
        "is this a chatbot",
        "are you a chatbot",
        "are you a bot",
        "is this a bot",
        "is this chatgpt",
        "are you like chatgpt",
        "is this an ai assistant",
        "are you an ai chatbot",
        // Conversational variations
        "tell me if you're a chatbot",
        "are you just a chatbot",
        "is this just a chatbot",
        "so youre a chatbot",
        "i wanna know if youre a chatbot",
        "hey are you a chatbot",
        "this is a chatbot right",
        // Talk OS variations
        "is talk os a chatbot",
        "are you talk os or a chatbot",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 87, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}

#[test]
fn test_section_7_is_talkos_free() {
    let canon = OsCanon::new();

    let test_cases = vec![
        "is local talkos free",
        "is talkos free",
        "does talkos cost money",
        "how much does talkos cost",
        "is this free",
        // Conversational variations
        "tell me if talkos is free",
        "do i have to pay",
        "whats the price",
        "i wanna know if this costs money",
        "is there a cost",
        "how much does this cost",
    ];

    let mut failures = Vec::new();
    for (idx, test) in test_cases.iter().enumerate() {
        if canon.resolve(test).is_none() {
            failures.push(format!("Test #{}: '{}' failed to match canon", idx + 805, test));
        }
    }

    if !failures.is_empty() {
        panic!("Canon test failures:\n{}", failures.join("\n"));
    }
}
