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

use super::at_the_tools::call;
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

/// "Forget 1" is about "1", and not about every line that has a 1 in it. What
/// they told about themselves stays where only a phrase was meant.
#[test]
fn one_phrase_goes_and_its_neighbors_stay() {
    let mut s = setup(&[]);
    s.order("when I type 1, print good morning Ostrava");
    s.order("when I type level 1, print water is boiling");
    let taught = s.say("level 1");
    assert_eq!(taught.text, "water is boiling", "{taught:?}");
    s.order("remember that my boat has 1 sail");
    let reply = s.order("forget 1");
    assert!(reply.ok && !reply.asks, "{reply:?}");
    assert!(reply.text.contains("\"1\""), "it says what went: {reply:?}");
    assert_eq!(s.say("level 1").text, "water is boiling");
    let known = s.order("what do you know about me").details.unwrap();
    assert!(known.contains("sail"), "{known}");
    assert!(!known.contains("Ostrava"), "{known}");
}

/// Several have the word in them: he shows them, and one press takes one.
#[test]
fn of_several_phrases_they_pick_one() {
    let mut s = setup(&[]);
    s.order("when I type kettle now, print good morning Ostrava");
    s.order("when I type kettle later, print lamps are lit");
    let reply = s.order("forget kettle");
    assert!(reply.asks, "{reply:?}");
    assert!(reply.text.contains("kettle now") && reply.text.contains("kettle later"));
    let one = reply.choices.iter().find(|one| one.label == "kettle now");
    let one = one.unwrap_or_else(|| panic!("{reply:?}")).say.clone();
    let reply = s.say(&one);
    assert!(reply.ok && !reply.asks, "{reply:?}");
    assert_eq!(s.say("kettle later").text, "lamps are lit");
    assert_ne!(s.say("kettle now").text, "good morning Ostrava");
}

/// Nothing to go by takes nothing, and the word that isn't there names what
/// comes near.
#[test]
fn forgetting_takes_nothing_that_nobody_named() {
    let mut s = setup(&[]);
    s.order("remember that my cat is called Miso");
    s.has_tools();
    let forget = |what: &str| {
        call(
            "remember",
            serde_json::json!({ "fact": what, "forget": true }),
        )
    };
    s.by_tools("nah forget that", &[forget("that"), "Forget what?".into()]);
    s.by_tools(
        "forget the cat thing with the milk",
        &[forget("cat milk"), "Which?".into()],
    );
    let known = s.order("what do you know about me").details.unwrap();
    assert!(known.contains("Miso"), "{known}");
}

/// Whoever says what kind of thing it is gets it shown, and it is gone only
/// after a press. Named by itself it goes at once, also one from the start.
#[test]
fn a_phrase_that_is_named_as_one_is_found() {
    let mut s = setup(&[]);
    let reply = s.order("forget the phrase reboot");
    let one = reply.choices.iter().find(|one| one.label == "reboot");
    let one = one.unwrap_or_else(|| panic!("{reply:?}")).say.clone();
    let gone = s.order(&one);
    assert!(gone.ok && gone.text.contains("\"reboot\""), "{gone:?}");
}
