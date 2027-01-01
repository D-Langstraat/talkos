// ============================================================================
// File: talkos-core/tests/asks/at_the_tools_here.rs
// Module: At the Tools, on This Computer (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The model on this computer goes the same way with the same tools as the
// one in the cloud, and reads nothing twice.
//
//   - Reading twice matters here: without a graphics card, every letter that
//     the model has to read again is a longer wait. It keeps what it has read
//     as long as the next request begins with the very same text. So some
//     tests compare the beginning of a request with the one before.
//   - The model is a pretend one with answers that are written down here.
// ============================================================================

use std::sync::atomic::Ordering::Relaxed;

use super::at_the_tools::{bash, call};
use super::*;
use serde_json::json;

// ============================================================================
// Internal Helpers
// ============================================================================

/// A test computer whose own model can use tools.
fn with_the_one_here() -> Setup {
    let s = setup(&[]);
    s.model.calls.store(true, Relaxed);
    s
}

/// They say something, and the model does and says these one after the other.
/// Returns what Paco says in the end.
fn does(s: &mut Setup, say: &str, all: &[String]) -> Reply {
    s.model.asked.lock().unwrap().clear();
    *s.model.answers.lock().unwrap() = all.to_vec();
    s.say(say)
}

/// Returns every request that the model got since the last `does`.
fn it_got(s: &Setup) -> Vec<String> {
    s.model.asked.lock().unwrap().clone()
}

// ============================================================================
// Testing: The Same Tools
// ============================================================================

/// It changes a setting, "undo that" brings it back, and the cloud got
/// nothing.
#[test]
fn it_does_what_they_say_and_nothing_goes_out() {
    const SPEED: &str = "org.gnome.desktop.peripherals.mouse speed";
    let mut s = with_the_one_here();
    s.setting(SPEED, "0.0");
    let slower = bash(&["gsettings set ", SPEED, " -0.4"].concat());
    let all = [slower, "It's slower now.".into()];
    let reply = does(&mut s, "make the mouse slower", &all);
    assert!(!reply.asks && reply.text == "It's slower now.", "{reply:?}");
    assert_eq!(s.now(SPEED), "-0.4");
    s.say("undo that");
    assert_eq!(s.now(SPEED), "0.0");
    assert!(s.cloud.got.lock().unwrap().is_empty());
}

/// On a processor alone, every letter that is read again is a longer wait.
#[test]
fn each_question_begins_with_all_that_was_read_before() {
    let mut s = with_the_one_here();
    s.write("Documents/boats.txt", "dinghy\nkayak");
    let keep = call(
        "do_it",
        json!({ "order": "remember that my sister is called Ines" }),
    );
    let all = [keep, "I'll keep that.".into()];
    does(&mut s, "my sister is called Ines", &all);
    does(&mut s, "new chat", &[]);
    let read = call("read_file", json!({ "path": "~/Documents/boats.txt" }));
    does(
        &mut s,
        "what boats do we have",
        &[read, "**Two** boats.".into()],
    );
    let mut before = it_got(&s).pop().unwrap();
    assert!(before.contains("dinghy\nkayak"), "{before}");
    assert!(before.contains("[For you only: It is "), "{before}");
    for next in ["which one is faster", "why is that", "how old is Ines"] {
        does(&mut s, next, &["The kayak.".into()]);
        let now = it_got(&s).pop().unwrap();
        assert!(now.starts_with(&before), "{before}\n----\n{now}");
        before = now;
    }
}

/// In a private chat it can read a file too, and the cloud gets nothing.
#[test]
fn a_private_chat_has_the_same_tools_here() {
    let mut s = with_the_one_here();
    s.write("Documents/boats.txt", "dinghy");
    s.say("private chat");
    let read = call("read_file", json!({ "path": "~/Documents/boats.txt" }));
    let reply = does(&mut s, "what boats do we have", &[read, "A dinghy.".into()]);
    assert_eq!(reply.text, "A dinghy.", "{reply:?}");
    assert!(s.cloud.got.lock().unwrap().is_empty());
}

/// Deleting for good waits. After the yes it goes on from the same request,
/// and knows that it was asked about.
#[test]
fn a_risky_step_waits_for_a_yes_and_then_it_goes_on() {
    let mut s = with_the_one_here();
    s.write("Documents/old.txt", "x");
    let gone = bash("rm ~/Documents/old.txt");
    let reply = does(&mut s, "delete old.txt for good", &[gone]);
    assert!(
        reply.asks && s.home.join("Documents/old.txt").exists(),
        "{reply:?}"
    );
    let before = it_got(&s).pop().unwrap();
    let reply = does(&mut s, "yes", &["It's gone.".into()]);
    assert_eq!(reply.text, "It's gone.", "{reply:?}");
    let now = it_got(&s).pop().unwrap();
    assert!(now.starts_with(&before), "{before}\n----\n{now}");
    assert!(
        now.contains("waits") || now.contains("before their yes"),
        "{now}"
    );
}

// ============================================================================
// Testing: Long Chats and Detours
// ============================================================================

/// After too many steps it gets no more tools and has to answer. The same step
/// twice is not done twice.
#[test]
fn one_that_goes_round_in_circles_comes_to_an_end() {
    let mut s = with_the_one_here();
    let look = |nth: usize| bash(&format!("ls ~/Documents # {nth}"));
    let mut all: Vec<String> = (0..40).map(look).collect();
    all.push("Nothing in there.".into());
    let reply = does(&mut s, "what is in my documents", &all);
    assert_eq!(reply.text, "Nothing in there.", "{reply:?}");
    let got = it_got(&s).pop().unwrap();
    assert!(got.contains("no more tools for this one"), "{got}");
    // The very same thing twice isn't run twice.
    let sum = call("calculate", json!({ "expressions": ["2 + 3"] }));
    does(
        &mut s,
        "add up two and three",
        &[sum.clone(), sum, "Five.".into()],
    );
    let got = it_got(&s).pop().unwrap();
    assert!(got.contains("You did that already"), "{got}");
    // And whoever keeps at it has to answer. What couldn't be worked out is no
    // step of the way.
    let sum = call(
        "calculate",
        json!({ "expressions": ["20 * 2 / 5", "3 bananas of 4"] }),
    );
    let all = [sum.clone(), sum.clone(), sum, "Eight.".into()];
    let reply = does(&mut s, "what is a fifth of twice twenty", &all);
    assert_eq!(reply.text, "Eight.", "{reply:?}");
    let got = it_got(&s).pop().unwrap();
    assert!(got.contains("no more tools for this one"), "{got}");
    assert!(got.contains("can't be read as a sum"), "{got}");
    assert_eq!(reply.details.as_deref(), Some("20 * 2 / 5 = 8"));
}

/// A small model tries one kind of counting after the other.
#[test]
fn one_that_finds_no_way_has_to_say_so() {
    let mut s = with_the_one_here();
    let tries = |kind: &str| call("statistics", json!({ "kind": kind, "with": "of: many" }));
    let kinds = ["binomial", "poisson", "normal", "choose", "t_curve"];
    let mut all: Vec<String> = kinds.iter().map(|kind| tries(kind)).collect();
    all.push("There is nothing here to count.".into());
    let reply = does(&mut s, "how spread out are they", &all);
    // Each time it hears why, and what it says then stands.
    assert_eq!(reply.text, "There is nothing here to count.", "{reply:?}");
    let got = it_got(&s).pop().unwrap();
    assert_eq!(got.matches("This didn't work").count(), 5, "{got}");
    // What it writes without braces is read all the same.
    let values = call(
        "statistics",
        json!({ "kind": "describe", "with": "values: [2, 4, 9]" }),
    );
    let reply = does(
        &mut s,
        "and what do 2 4 9 have in the middle",
        &[values, "It's 5.".into()],
    );
    assert_eq!(reply.text, "It's 5.", "{reply:?}");
    let got = it_got(&s).pop().unwrap();
    assert!(got.contains("mean = 5"), "{got}");
}

/// A long file is cut, and it is told how to read on.
#[test]
fn what_is_long_is_cut_for_it() {
    let mut s = with_the_one_here();
    let long: String = (1..=2000).map(|n| format!("line {n}\n")).collect();
    s.write("Documents/log.txt", &long);
    let read = call("read_file", json!({ "path": "~/Documents/log.txt" }));
    does(&mut s, "anything odd in the log", &[read, "No.".into()]);
    let got = it_got(&s);
    let more = got[1].len() - got[0].len();
    assert!(more < 13_000, "{more}");
    assert!(got[1].contains(" of 2000]"), "{}", got[1]);
    assert!(got[1].contains("Go on with from_line"), "{}", got[1]);
}

/// Of a chat that doesn't fit any more half is told in short at once, and what
/// comes after is again only added to.
#[test]
fn a_long_chat_lets_go_of_a_half() {
    let mut s = with_the_one_here();
    let mut begins = 0;
    let mut before = String::new();
    for nth in 0..24 {
        let long = format!(
            "Answer {nth}. {}",
            "All about the sea and the wind. ".repeat(30)
        );
        let short = [SUMS_UP, "1. Told them about the sea."].concat();
        does(
            &mut s,
            &format!("tell me more, number {nth}"),
            &[long, short],
        );
        let now = it_got(&s).pop().unwrap();
        // Counts how often a request did not begin with the one before, which
        // is how often something was let go.
        begins += usize::from(!now.starts_with(&before));
        assert!(now.len() < 60_000, "{}", now.len());
        before = now;
    }
    assert!((1..=4).contains(&begins), "{begins}");
    let whole = |nth: usize| {
        format!(
            "Answer {nth}. {}",
            "All about the sea and the wind. ".repeat(9)
        )
    };
    assert!(before.contains(&whole(22)) && !before.contains(&whole(1)));
}

// ============================================================================
// Testing: What It Knows
// ============================================================================

/// A fact stands in its requests until they say "forget", and not in the next
/// one.
#[test]
fn what_they_want_forgotten_is_not_in_what_it_read() {
    let mut s = with_the_one_here();
    let order = "remember that my locker is number 4711";
    let keep = call("do_it", json!({ "order": order }));
    does(&mut s, order, &[keep, "I'll keep that.".into()]);
    does(&mut s, "new chat", &[]);
    does(&mut s, "why is the sky blue", &["It scatters.".into()]);
    assert!(it_got(&s).pop().unwrap().contains("4711"));
    let order = "forget that my locker is number 4711";
    let forget = call("do_it", json!({ "order": order }));
    does(&mut s, order, &[forget, "It's gone.".into()]);
    does(&mut s, "and the sea?", &["The same.".into()]);
    let got = it_got(&s).pop().unwrap();
    assert!(!got.contains("4711"), "{got}");
}

/// The model says nothing here, so Paco does what the exact words say, once he
/// got a yes.
#[test]
fn without_an_answer_an_exact_order_still_works_after_a_yes() {
    let mut s = with_the_one_here();
    let reply = does(&mut s, "set the volume to 30", &[]);
    assert!(reply.asks && s.pretended().is_empty(), "{reply:?}");
    let reply = s.say("yes");
    assert!(reply.ok, "{reply:?}");
    let ran = s.pretended();
    assert!(ran.iter().any(|one| one.contains("30%")), "{ran:?}");
}

/// A model that can not use tools does not get the note that comes with them.
#[test]
fn one_without_tools_gets_none() {
    let mut s = with_the_one_here();
    s.model.calls.store(false, Relaxed);
    does(&mut s, "why is the sky blue", &["It scatters.".into()]);
    assert!(!it_got(&s)
        .iter()
        .any(|got| got.contains("[For you only: It is ")));
}

/// A small model takes one tool for the other, and puts an order in words of
/// its own.
#[test]
fn a_question_about_his_timers_ends_at_his_timers() {
    let mut s = with_the_one_here();
    let sets = json!({ "do": "new", "what": "timer", "when": "in 20 minutes" });
    let sets = call("plans", sets);
    does(&mut s, "20 minute timer", &[sets, "It runs.".into()]);
    for asks in [
        call(
            "this_computer",
            json!({ "question": "what timers are running" }),
        ),
        call("do_it", json!({ "order": "list the active ones" })),
    ] {
        does(&mut s, "what timers are running", &[asks, "One.".into()]);
        let got = it_got(&s);
        let new = got[1].strip_prefix(&got[0]).unwrap();
        // The clock runs meanwhile.
        assert!(new.contains("20 min") || new.contains("19 min"), "{new}");
    }
}

/// One answer that rests on a lot was all of the chat that fit, and then none
/// of it was left.
#[test]
fn what_was_said_outlives_what_was_looked_up() {
    let mut s = with_the_one_here();
    let long: String = (1..=400).map(|n| format!("{n}: 41{n}, 77{n}\n")).collect();
    s.write("Documents/log.txt", &long);
    does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
    for from in [1, 100, 200, 300] {
        let read = json!({ "path": "~/Documents/log.txt", "from_line": from });
        let all = [call("read_file", read), format!("Nothing at {from}.")];
        does(&mut s, &format!("anything odd from line {from} on"), &all);
    }
    let got = it_got(&s).pop().unwrap();
    assert!(
        got.contains("called Marta") && got.contains("Nothing at 200."),
        "{got}"
    );
    assert!(got.len() < 60_000, "{}", got.len());
}

/// The first time takes a while on a slow computer. When they go on with
/// something else it was right, and the next time it is known.
#[test]
fn what_they_said_once_goes_at_once_the_next_time() {
    let mut s = with_the_one_here();
    let hush = call("do_it", json!({ "order": "mute the sound" }));
    let quiet = "It's quiet now.".to_string();
    does(&mut s, "hush the baby sleeps", &[hush, quiet]);
    let reply = does(&mut s, "hush the baby sleeps", &[]);
    assert!(reply.ok && it_got(&s).is_empty(), "{reply:?}");
    let ran = s.pretended();
    assert_eq!(
        ran.iter().filter(|one| one.contains("mute")).count(),
        2,
        "{ran:?}"
    );
}

/// Low or high, for good or for one question. Whoever answers hears of it with
/// each request, and nobody else has to know.
#[test]
fn how_long_he_thinks_is_theirs_to_say() {
    let mut s = with_the_one_here();
    let thought = |s: &mut Setup, say: &str, all: &[String]| -> Vec<bool> {
        s.model.thought.lock().unwrap().clear();
        let reply = does(s, say, all);
        assert!(reply.ok, "{reply:?}");
        s.model.thought.lock().unwrap().clone()
    };
    let says = "The second one.".to_string();
    assert_eq!(
        thought(&mut s, "which one is better", std::slice::from_ref(&says)),
        [false]
    );
    // For one question, and only from there on.
    let all = [call("think_longer", json!({})), says.clone()];
    assert_eq!(
        thought(&mut s, "think harder about this", &all),
        [false, true]
    );
    assert_eq!(
        thought(&mut s, "and the other", std::slice::from_ref(&says)),
        [false]
    );
    // For good, with a word that he understands himself.
    let reply = s.order("set thinking to high");
    assert!(reply.ok && reply.text.contains("High"), "{reply:?}");
    assert_eq!(
        thought(
            &mut s,
            "which one is better now",
            std::slice::from_ref(&says)
        ),
        [true]
    );
    s.restart();
    s.model.calls.store(true, Relaxed);
    assert_eq!(
        thought(&mut s, "which one was it", std::slice::from_ref(&says)),
        [true]
    );
    s.order("set thinking to low");
    assert_eq!(thought(&mut s, "which one was it again", &[says]), [false]);
}
