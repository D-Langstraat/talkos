// ============================================================================
// File: talkos-core/tests/asks/full_history.rs
// Module: Full History (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The chat keeps all of what happened in it: every question, answer, pick,
// command and error, in order, right away as well as after a restart and when
// an older chat is opened. And nothing of one answer stands under another.
// ============================================================================

use super::*;
use crate::people::person_with;
use talkos_core::core::assistant::said_at::Said;

/// Has a chat with a bit of everything, and returns what was said with the
/// answer that came.
fn a_long_afternoon(s: &mut Setup) -> Vec<(String, Reply)> {
    std::fs::create_dir_all(s.home.join("Documents")).unwrap();
    s.write("Documents/ferry.txt", "The ferry leaves at noon.\n");
    let mut all = Vec::new();
    for said in [
        "what is 12 times 30",
        "printf 'one\\ntwo\\n'",
        "ls /no/such/place",
        "open the terminal of the lighthouse",
        "make everything dark",
        "undo that",
    ] {
        let reply = s.does(said);
        all.push((said.to_string(), reply));
    }
    all
}

/// Checks that `so_far`, what the chat kept, is the same as `all`, what really
/// came: the words, what stood under them, and how many buttons there were.
fn holds(so_far: &[Said], all: &[(String, Reply)]) {
    let asked: Vec<&str> = so_far.iter().map(|one| one.asked.as_str()).collect();
    let said: Vec<&str> = all.iter().map(|(asked, _)| asked.as_str()).collect();
    assert_eq!(asked, said);
    for (one, (asked, reply)) in so_far.iter().zip(all) {
        assert!(
            one.answer.starts_with(reply.text.trim()),
            "{asked}: {one:?}"
        );
        let (shown, whole) = one.things.shown();
        let details = reply.all_details.as_ref().or(reply.details.as_ref());
        assert_eq!(whole.as_ref().or(shown.as_ref()), details, "{asked}");
        let kept = one.things.choices.iter().map(|choice| &choice.label);
        let labels: Vec<&String> = one.things.offered.iter().chain(kept).collect();
        assert_eq!(labels.len(), reply.choices.len(), "{asked}: {labels:?}");
    }
}

/// The chat is the same right away, after a restart, and opened again from the
/// list of older chats.
#[test]
fn nothing_goes_from_the_chat() {
    let mut s = setup(&[]);
    let all = a_long_afternoon(&mut s);
    assert!(all.iter().any(|(_, reply)| reply.details.is_some()));
    holds(&s.assistant.so_far(100), &all);
    s.restart();
    holds(&s.assistant.so_far(100), &all);
    // Opened again as an older chat it is the same.
    s.say("new chat");
    let list = s.order("show my chats");
    let id = list
        .chats
        .iter()
        .find(|one| !one.open)
        .map(|one| one.id)
        .unwrap();
    let opened = s.order(&format!("open chat {id}"));
    let talk = opened.talk.expect("the chat");
    holds(&talk, &all);
}

/// Which button they took is kept with the answer it stood under, also after a
/// restart.
#[test]
fn what_they_took_is_known_later_too() {
    let mut s = person_with(&["Calculator=Math"]);
    let sum = s.say("how far apart are 5 7 7 9 12?");
    let label = sum.choices[0].label.clone();
    let steps = s.say("1");
    assert_eq!(steps.took.as_ref(), Some(&label));
    let taken = |s: &Setup| s.assistant.so_far(10)[0].things.picked.clone();
    assert_eq!(taken(&s).as_ref(), Some(&label));
    s.restart();
    assert_eq!(taken(&s).as_ref(), Some(&label));
    assert_eq!(s.assistant.so_far(10)[0].answer, sum.text);
    assert_eq!(s.assistant.so_far(10)[1].answer, steps.text);
}

/// Three questions about something else right after a sum: none of the answers
/// gets anything of it under it, and the steps stay with their own.
#[test]
fn a_sum_stays_with_its_own_answer() {
    let mut s = person_with(&["Calculator=Math"]);
    let ride = "by bus it took 12 14 11 13 minutes, by bike 17 15 18 16. is the bus faster?";
    let test = serde_json::json!({
        "kind": "two_means",
        "values": [12, 14, 11, 13],
        "values2": [17, 15, 18, 16],
    });
    let works = crate::asks::at_the_tools::call("statistics", test);
    let sum = s.by_tools(ride, &[works, "Yes, by 4 minutes against the bike.".into()]);
    assert!(sum.text.contains("against"), "{sum:?}");
    let steps = sum.details.clone().unwrap_or_default();
    for says in ["12", "16.5"] {
        assert!(steps.contains(says), "{says}: {steps}");
    }
    assert!(sum.folded, "{sum:?}");
    for (asks, says) in [
        (
            "a shelf label has the 5 digits 20417. what kind of data is that?",
            "A name for a thing.",
        ),
        (
            "why is bread softer on the inside",
            "The crust dries out first.",
        ),
        (
            "which of these is a mammal: A. trout B. bat C. wren",
            "B. A bat.",
        ),
    ] {
        let reply = s.by_tools(asks, &[says.into()]);
        assert_eq!(reply.text, says, "{asks}");
        assert_eq!(reply.details, None, "{asks}");
    }
    s.restart();
    let so_far = s.assistant.so_far(4);
    assert!(so_far[0].things.shown() != (None, None), "{:?}", so_far[0]);
    for one in &so_far[1..] {
        assert_eq!(one.things.shown(), (None, None), "{one:?}");
    }
}

/// How many rows a table has is one number, whatever words stand around it.
#[test]
fn no_word_in_a_question_makes_a_list_of_it() {
    let mut s = setup(&[]);
    s.say("use the cloud");
    let asks = "A museum writes down the Name, Age and Ticket Number of all its visitors. 34 \
                people came on Sunday. How many rows does the list for Sunday have?";
    *s.cloud.answers.lock().unwrap() = vec!["34, one for each visitor.".into()];
    let reply = s.say(asks);
    assert_eq!(reply.text, "34, one for each visitor.");
    let sent = s.cloud.got.lock().unwrap().last().unwrap().clone();
    let put = sent.split("[Only for you").last().unwrap();
    for word in ["real list", "34 of them", "numbered", "bullet"] {
        assert!(!put.contains(word), "{word}: {put}");
    }
}

// END OF FILE
