// ============================================================================
// File: talkos-core/tests/folders/chats.rs
// Module: Chats (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A private chat and back, deleting with a question, and the page with the
// boxes.
// ============================================================================

use super::*;

fn private(s: &Setup) -> bool {
    let menu = s.assistant.menu();
    let rows = menu.tabs.iter().flat_map(|tab| &tab.sections);
    let mut rows = rows.flat_map(|section| &section.rows);
    rows.any(|row| {
        row.choices
            .iter()
            .any(|one| one.say == "end the private chat")
    })
}

fn chats(s: &mut Setup, say: &str, input: Value) -> (Reply, String) {
    with_tool(s, say, "chats", input)
}

/// Into a private chat and out of it again. The words of the code are the
/// answer, because whoever was asked sits in the other chat.
#[test]
fn a_private_chat_begins_and_ends() {
    let mut s = setup(&[]);
    let (reply, _) = chats(
        &mut s,
        "nobody should see this one",
        json!({ "do": "private" }),
    );
    assert!(reply.text.contains("private") && !reply.asks, "{reply:?}");
    assert!(private(&s), "{reply:?}");
    let (reply, _) = chats(&mut s, "ok go back to normal", json!({ "do": "new" }));
    assert!(reply.text.contains("gone"), "{reply:?}");
    assert!(!private(&s), "{reply:?}");
}

/// One that isn't there isn't deleted, and one that is there only after a yes.
#[test]
fn a_chat_is_deleted_after_a_yes() {
    let mut s = setup(&[]);
    s.say("my kite is green");
    let input = json!({ "do": "delete", "which": "violins" });
    let (_, got) = chats(&mut s, "the one on violins can go", input);
    assert!(got.contains("\"violins\" isn't there."), "{got}");
    let input = json!({ "do": "delete", "which": "this" });
    let (reply, _) = chats(&mut s, "and so can this one", input);
    assert!(
        reply.asks && reply.text.contains("Delete this chat"),
        "{reply:?}"
    );
    s.say("no");
    let (reply, _) = chats(
        &mut s,
        "all of my data should go",
        json!({ "do": "delete data" }),
    );
    assert_eq!(reply.menu.as_deref(), Some("delete-your-data"), "{reply:?}");
}

/// do_it sends these on, and keeps what has no blank.
#[test]
fn do_it_points_to_chats() {
    let mut s = setup(&[]);
    let mut to = |order: &str| {
        let input = json!({ "order": order });
        with_tool(&mut s, "do the thing", "do_it", input).1
    };
    for order in [
        "show my chats",
        "private chat",
        "delete my data",
        "new chat",
    ] {
        let got = to(order);
        assert!(
            got.contains("Use the tool chats for that."),
            "{order}: {got}"
        );
    }
}

// END OF FILE
