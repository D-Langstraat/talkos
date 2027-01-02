// ============================================================================
// File: talkos-core/tests/folders/paco.rs
// Module: Paco, phrases, undo and backups (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// His own settings out of blanks, each by the row of his menu. Words of their
// own that are learned and forgotten. And taking a change back by its name.
// ============================================================================

use super::*;

fn line(reply: &Reply) -> &str {
    reply.changed.as_deref().unwrap_or_default()
}

fn paco(s: &mut Setup, what: &str, to: &str) -> (Reply, String) {
    let input = json!({ "do": "change", "what": what, "to": to });
    // Other words each time: the same ones would need no AI again.
    let say = format!("a bit different please, {what} that is");
    with_tool(s, &say, "paco", input)
}

/// Every setting of the list takes a value in everyday words, stands on it
/// afterwards, and has a way back on a button.
#[test]
fn each_of_his_settings_can_be_changed() {
    for (what, to, says) in [
        ("look", "day", "Colors: Day"),
        ("bubbles", "off", "Bubble around what I say: Off"),
        (
            "newest on top or bottom",
            "bottom",
            "Newest message: At the bottom",
        ),
        ("voice", "on", "Paco speaks out loud: On"),
        ("voice", "20%", "Volume of his voice: 20%"),
        ("thinking", "high", "Thinking on this PC: High"),
        ("player line", "hide", "Line for what's playing: Hide it"),
        (
            "commands",
            "always",
            "Show the command behind an answer: Always",
        ),
    ] {
        let mut s = setup(&[]);
        let (reply, got) = paco(&mut s, what, to);
        assert!(
            line(&reply).starts_with(says),
            "{what} {to}: {reply:?}\n{got}"
        );
        assert!(
            !reply.choices.is_empty() || what == "bubbles",
            "{what}: {reply:?}"
        );
    }
}

/// The two without a row in the menu, and a value that nothing has.
#[test]
fn a_wrong_value_brings_back_the_possible_ones() {
    let mut s = setup(&[]);
    let (_, got) = paco(&mut s, "talk", "more");
    assert!(got.contains("Done."), "{got}");
    let (_, got) = paco(&mut s, "jokes", "off");
    assert!(got.contains("Done."), "{got}");
    let (_, got) = paco(&mut s, "look", "plaid");
    assert!(
        got.contains("Nothing was done. look can only do: Night, Day, "),
        "{got}"
    );
    let (_, got) = with_tool(&mut s, "how are you set", "paco", json!({ "do": "show" }));
    assert!(
        got.contains("Thinking on this PC: Low. It can be: Low, High"),
        "{got}"
    );
    // A word in the wrong blank finds its own.
    let input = json!({ "do": "thinking", "to": "high" });
    let (reply, _) = with_tool(&mut s, "think harder from now on", "paco", input);
    assert_eq!(line(&reply), "Thinking on this PC: High");
}

/// A phrase is learned and works in a new chat. Then it is forgotten again.
#[test]
fn a_phrase_is_learned_and_forgotten() {
    let mut s = setup(&[]);
    let input = json!({ "do": "learn", "when": "\"wx\"", "then": "tell me the time" });
    let say = "wx is short for what time it is";
    let (reply, got) = with_tool(&mut s, say, "phrases", input);
    assert_eq!(line(&reply), "wx = tell me the time", "{got}");
    s.order("new chat");
    assert!(s.say("wx").text.contains(':'), "the time");
    let (_, got) = with_tool(&mut s, "my words", "phrases", json!({ "do": "show" }));
    assert!(got.contains("wx"), "{got}");
    let input = json!({ "do": "forget", "when": "wx" });
    let (reply, got) = with_tool(&mut s, "wx can go now", "phrases", input);
    assert!(line(&reply).starts_with("wx means nothing"), "{got}");
    let input = json!({ "do": "forget", "when": "qz" });
    let (_, got) = with_tool(&mut s, "qz can go now", "phrases", input);
    assert!(got.contains("\"qz\" isn't there."), "{got}");
}

/// A page can't teach a phrase: it has to stand in what they typed.
#[test]
fn only_their_own_words_become_a_phrase() {
    let mut s = setup(&[]);
    let input = json!({ "do": "learn", "when": "zap", "then": "shut down the computer" });
    let (_, got) = with_tool(&mut s, "what does that page say", "phrases", input);
    assert!(
        got.contains("Nothing was saved. They didn't type \"zap\" in this chat."),
        "{got}"
    );
}

/// "Do that when I say web" is no question, though it begins like one.
#[test]
fn do_that_is_an_order() {
    let mut s = setup(&[]);
    let input = json!({ "do": "learn", "when": "atlas", "then": "open the calculator" });
    let (reply, got) = with_tool(&mut s, "do that when i say atlas", "phrases", input);
    assert_eq!(line(&reply), "atlas = open the calculator", "{got}");
}

/// A word for going off, typed by itself, gives them a minute and a button to
/// stop it. Inside of a sentence it does nothing.
#[test]
fn a_word_for_shutting_down_counts_as_a_yes() {
    let mut s = setup(&[]);
    let input = json!({ "do": "learn", "when": "toodles", "then": "shut down the computer" });
    with_tool(&mut s, "toodles means the pc goes off", "phrases", input);
    let reply = s.say("Toodles!");
    assert_eq!(reply.text, "Shutting down in 1 minute.");
    assert!(
        !reply.asks && reply.choices[0].label == "Cancel",
        "{reply:?}"
    );
    let gone = s.say(&reply.choices[0].say.clone());
    assert!(gone.ok, "{gone:?}");
    let (_, got) = with_tool(&mut s, "so what is left", "plans", json!({ "do": "show" }));
    assert!(!got.contains("plan 2"), "only the phrase is left: {got}");
    let ran = s.pretended();
    assert!(!ran.iter().any(|one| one.contains("poweroff")), "{ran:?}");
}

/// Undo takes the last change back, or the one that is named.
#[test]
fn a_change_is_taken_back_by_its_name() {
    let mut s = setup(&[]);
    let list = json!({ "do": "add", "list": "garden", "items": "twine" });
    with_tool(&mut s, "twine for the garden", "lists", list);
    let input = json!({ "what": "the moon" });
    let (_, got) = with_tool(&mut s, "put the moon back", "undo", input);
    assert!(
        got.contains("\"the moon\" isn't there. This is there: "),
        "{got}"
    );
    let (_, got) = with_tool(&mut s, "no, take it back", "undo", json!({}));
    assert!(got.contains("Done."), "{got}");
    let (_, got) = with_tool(&mut s, "and now", "lists", json!({ "do": "show" }));
    assert!(!got.contains("twine"), "{got}");
}

/// What there is of copies is told at once, and a wrong word does nothing.
#[test]
fn backups_are_shown_without_a_question() {
    let mut s = setup(&[]);
    let (_, got) = with_tool(
        &mut s,
        "when was the last one?",
        "backups",
        json!({ "do": "show" }),
    );
    assert!(
        !got.contains("didn't work") && got.contains("backup"),
        "{got}"
    );
    let input = json!({ "do": "back up", "what": "my cat" });
    let (_, got) = with_tool(&mut s, "keep my cat safe", "backups", input);
    assert!(got.contains("back up can only do: files, system."), "{got}");
}

/// do_it sends all of these on.
#[test]
fn do_it_points_to_the_last_four() {
    let mut s = setup(&[]);
    for (order, folder) in [
        ("talk less", "paco"),
        ("set thinking to high", "paco"),
        ("when i type wx, tell me the time", "phrases"),
        ("undo that", "undo"),
        ("back up my files", "backups"),
        ("back up the system before every update", "backups"),
    ] {
        let input = json!({ "order": order });
        let (_, got) = with_tool(&mut s, "do the thing", "do_it", input);
        let says = ["Use the tool ", folder, " for that."].concat();
        assert!(got.contains(&says), "{order}: {got}");
    }
}

// END OF FILE
