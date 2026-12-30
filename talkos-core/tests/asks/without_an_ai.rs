//! Nobody is there who understands a sentence. Then only exact orders count,
//! and nothing that changes something happens before a yes.

use super::*;
use serde_json::json;

const DARK: &str = "org.gnome.desktop.interface color-scheme";
const MOVES: &str = "org.gnome.desktop.interface enable-animations";

#[test]
fn a_change_in_exact_words_waits_for_a_yes() {
    let mut s = setup(&[]);
    s.setting(MOVES, "true");
    let reply = s.say("turn off animations");
    assert!(reply.asks && reply.text.contains("Should I"), "{reply:?}");
    assert_eq!(s.now(MOVES), "true");
    s.say("no");
    assert_eq!(s.now(MOVES), "true");
    s.say("turn off animations");
    s.say("yes");
    assert_eq!(s.now(MOVES), "false");
}

#[test]
fn a_look_in_exact_words_is_shown() {
    let mut s = setup(&[]);
    s.order("add milk to my shopping list");
    let reply = s.say("what's on my shopping list");
    assert!(!reply.asks, "{reply:?}");
    assert!(format!("{reply:?}").contains("milk"), "{reply:?}");
}

#[test]
fn a_word_left_over_makes_it_no_order() {
    let mut s = setup(&[]);
    for said in [
        "turn on dark mode unless my sister is asleep",
        "the kids turned on dark mode in the museum",
        "delete the pelican letters if grandpa agrees",
    ] {
        let reply = s.say(said);
        assert!(!reply.asks && !reply.ok, "{said}: {reply:?}");
        assert!(s.pretended().is_empty(), "{said}: {:?}", s.pretended());
        assert!(reply.choices.len() <= 3, "{said}: {reply:?}");
        for choice in &reply.choices {
            assert!(s.assistant.knows_the_order(&choice.say), "{choice:?}");
        }
    }
}

#[test]
fn a_model_that_only_talks_talks_and_does_nothing() {
    let mut s = setup(&["Because of the angle of the light."]);
    let reply = s.say("why is the sky red in the evening");
    assert_eq!(reply.text, "Because of the angle of the light.");
    assert!(reply.used.is_empty() && s.pretended().is_empty());
    // One question, and nobody read it beforehand.
    assert_eq!(s.questions_to_the_model(), 1);
}

#[test]
fn what_it_says_it_did_is_not_said() {
    let claim = "I've deleted the old folder for you.";
    let mut s = setup(&[claim, "I can't do that from here."]);
    let reply = s.say("clean up the mess from yesterday");
    assert_eq!(reply.text, "I can't do that from here.", "{reply:?}");
    drop(s);
    let mut s = setup(&[claim, claim]);
    let reply = s.say("clean up the mess from yesterday");
    assert!(reply.text.contains("Nothing was done"), "{reply:?}");
}

#[test]
fn the_ai_gets_the_line_as_it_was_typed() {
    let mut s = setup(&[
        &json!({ "calls": [{ "name": "do_it", "input": { "order": "turn on dark mode" } }] })
            .to_string(),
        "It's dark now.",
    ]);
    s.has_tools();
    s.setting(DARK, "'default'");
    let reply = s.say("my eyes hurt, could you do something about this glare");
    assert_eq!(reply.text, "It's dark now.", "{reply:?}");
    assert_eq!(s.now(DARK), "'prefer-dark'");
}
