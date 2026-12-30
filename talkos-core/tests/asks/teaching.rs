// ============================================================================
// File: talkos-core/tests/asks/teaching.rs
// Module: Teaching (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// People who teach him words of theirs and go on about it. What was taught
// comes back without a model.
//
//   - To run only these:
//     cargo test --test assistant teaching
// ============================================================================

use super::*;

/// What is to be said is there already, so nobody has to think about it, and a
/// sentence that it was said is no answer.
#[test]
fn words_that_they_taught_him_come_back_word_for_word() {
    let mut s = setup(&[]);
    s.order("when I type 3, print good morning Ostrava");
    s.order("when I say tea time, answer with \"The kettle is on!\"");
    let before = s.questions_to_the_model();
    assert_eq!(s.say("3").text, "good morning Ostrava");
    assert_eq!(s.order("tea time").text, "The kettle is on!");
    assert_eq!(s.questions_to_the_model(), before);
    // While a question is open, a number is its answer.
    let asks = s.order("restart the computer");
    assert!(asks.asks && asks.choices.len() == 3, "{asks:?}");
    let reply = s.say("3");
    assert!(!reply.text.contains("Ostrava"), "{reply:?}");
    assert_eq!(s.say("3").text, "good morning Ostrava");
}

/// Two steps are told as they are at the end, and not one report after the
/// other.
#[test]
fn several_steps_are_told_in_a_line_each() {
    let mut s = setup(&[]);
    s.order("when I say story hour, make everything dark");
    s.order("when I say story hour, also change your look to ember");
    let reply = s.say("story hour");
    let lines: Vec<&str> = reply.text.lines().collect();
    assert_eq!(lines.len(), 2, "{reply:?}");
    let one_each = lines.iter().all(|line| line.matches(". ").count() == 0);
    assert!(one_each && lines[1].contains("Ember"), "{reply:?}");
}

// END OF FILE
