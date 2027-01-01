// ============================================================================
// File: talkos-core/tests/folders/lists.rs
// Module: Lists (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Things go on a list and off it again out of blanks, and every change has its
// way back.
// ============================================================================

use super::*;

fn lists(s: &mut Setup, say: &str, input: Value) -> (Reply, String) {
    with_tool(s, say, "lists", input)
}

fn line(reply: &Reply) -> &str {
    reply.changed.as_deref().unwrap_or_default()
}

/// Two things go on, one is ticked off without naming the list, and undo brings
/// it back.
#[test]
fn things_go_on_a_list_and_off_again() {
    let mut s = setup(&[]);
    let input = json!({ "do": "add", "list": "my Shopping list", "items": "milk and eggs" });
    let (reply, got) = lists(&mut s, "we need milk and eggs for the week", input);
    assert!(got.contains("milk and eggs"), "{got}");
    assert_eq!(line(&reply), "Shopping list: milk and eggs added");
    assert_eq!(reply.choices[0].say, "undo that");

    let input = json!({ "do": "tick off", "items": "the milk" });
    let (reply, got) = lists(&mut s, "so i got the milk by now", input);
    assert!(got.contains("Milk is done."), "{got}");
    assert_eq!(line(&reply), "Shopping list: milk ticked off");
    let (_, got) = lists(&mut s, "what is left there", json!({ "do": "show" }));
    assert!(got.contains("shopping: eggs"), "{got}");
    s.order("undo that");
    let input = json!({ "do": "show", "list": "shopping" });
    let (_, got) = lists(&mut s, "what is left there", input);
    assert!(got.contains("milk") && got.contains("eggs"), "{got}");
}

/// What isn't clear does nothing, and the AI hears what there is.
#[test]
fn what_isnt_clear_does_nothing() {
    let mut s = setup(&[]);
    for list in ["shopping", "garden"] {
        let input = json!({ "do": "new list", "list": list, "items": ["twine"] });
        let (reply, _) = lists(&mut s, "start one for me please", input);
        assert!(line(&reply).ends_with("twine added"), "{reply:?}");
    }
    let input = json!({ "do": "add", "items": "soap" });
    let (_, got) = lists(&mut s, "soap goes on the list too", input);
    assert!(
        got.contains("Nothing was done yet. These fit: shopping, garden."),
        "{got}"
    );
    let input = json!({ "do": "take off", "list": "garden", "items": "seeds" });
    let (_, got) = lists(&mut s, "the seeds can go", input);
    assert!(
        got.contains("\"seeds\" isn't there. This is there: twine."),
        "{got}"
    );
    let (_, got) = lists(
        &mut s,
        "put it there",
        json!({ "do": "add", "list": "garden" }),
    );
    assert!(got.contains("Nothing was done. items is missing."), "{got}");
    let input = json!({ "do": "show", "list": "boats" });
    let (_, got) = lists(&mut s, "what about the boats", input);
    assert!(got.contains("This is there: shopping, garden."), "{got}");
}

/// do_it sends these on, and keeps what has no blank.
#[test]
fn do_it_points_to_lists() {
    let mut s = setup(&[]);
    let mut to = |order: &str| {
        let input = json!({ "order": order });
        with_tool(&mut s, "do the thing", "do_it", input).1
    };
    for order in [
        "add milk to my shopping list",
        "what do I have to do today?",
    ] {
        let got = to(order);
        assert!(
            got.contains("Use the tool lists for that."),
            "{order}: {got}"
        );
    }
    assert!(!to("what are you working on?").contains("Use the tool"));
}

// END OF FILE
