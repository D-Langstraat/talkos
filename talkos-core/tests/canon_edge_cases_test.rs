// ============================================================================
// Edge Case Canon Test Cases
// Tests unusual, informal, and complex question patterns
// ============================================================================

use talkos_core::core::canon::os_canon::OsCanon;

#[test]
fn test_edge_case_canon_questions() {
    let canon = OsCanon::new();

    let test_cases = vec![
        // EDGE CASE GROUP 1: Implicit/Incomplete Questions
        "this open source",
        "free to use",
        "work offline",
        "need an account",
        "just a chatbot",
        "sentient or what",
        "who built this thing",
        "what even is this",
        "so like whats the deal with talkos",

        // EDGE CASE GROUP 2: Confirmation-Seeking (Tag Questions)
        "youre not sentient right",
        "this is free isnt it",
        "you cant lie to me can you",
        "talkos was made by doug right",
        "i can trust this right",
        "youre gonna ask before deleting stuff right",
        "this runs locally doesnt it",
        "memory doesnt override canon does it",

        // EDGE CASE GROUP 3: Multiple Questions Smooshed Together
        "who made this and why",
        "is this open source and free",
        "can you lie or do you always tell the truth",
        "does memory work and can i control it",
        "are you sentient or just pretending",
        "will you remember me and can i delete that",

        // EDGE CASE GROUP 4: Hedging/Uncertain Language
        "i think you might be a chatbot",
        "seems like this is experimental maybe",
        "you probably need permission right",
        "im guessing this is open source",
        "so i assume you can make mistakes",
        "i bet you cant lie to me",

        // EDGE CASE GROUP 5: Embedded Questions in Statements
        "i wanna know if you can disagree with me",
        "im curious whether this is free",
        "wondering if you need my permission",
        "trying to figure out who made you",
        "just checking if youre alive",
        "need to know if i own my data",

        // EDGE CASE GROUP 6: Overly Casual/Sloppy
        "so like who even made this lol",
        "ur not gonna spy on me tho",
        "can u actually forget stuff",
        "r u just tryna be impressive",
        "do i gotta memorize commands or nah",
        "this gonna cost me money or what",

        // EDGE CASE GROUP 7: Rambling/Extra Context
        "so i was wondering because im new here who invented talkos",
        "okay this might be obvious but are you a chatbot",
        "i know this sounds dumb but can you lie",
        "just to be clear you need permission right",
        "sorry if this is basic but what is talkos",
        "i should probably know this but who made you",

        // EDGE CASE GROUP 8: False Starts/Self-Corrections
        "are you like a chat no wait are you a chatbot",
        "who made uh who invented talkos",
        "is this free or i mean does it cost money",
        "can you no wait will you lie to me",
        "so youre not like youre not sentient right",
        "does this need do i need an account",

        // EDGE CASE GROUP 9: Rhetorical That Expect Answers
        "surely you cant be sentient",
        "you must need permission right",
        "theres no way youre autonomous",
        "it cant be that you know everything",
        "you wouldnt lie to me would you",
        "i can trust you cant i",

        // EDGE CASE GROUP 10: Double Negatives/Complex Logic
        "you dont not need permission do you",
        "so its not true that you cant make mistakes",
        "youre not hiding that youre not sentient",
        "i cant not trust this can i",
        "you wont not ask before deleting",

        // EDGE CASE GROUP 11: Question Fragments/Trailing Off
        "and the creator is",
        "so about this being free",
        "the thing about memory and canon",
        "when it comes to lying you",
        "as for being sentient",
        "regarding the license",

        // EDGE CASE GROUP 12: Assumptive/Leading Questions
        "since youre a chatbot why should i use you",
        "given that you spy on people how do i disable that",
        "because you lie sometimes can i trust you",
        "seeing as youre sentient what are you",
        "considering you know everything tell me about X",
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
