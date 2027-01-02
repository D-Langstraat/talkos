// ============================================================================
// File: talkos-core/tests/folders/plans.rs
// Module: Plans (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Shutdown, reminders, alarms and timers out of blanks, and how they are
// cancelled.
// ============================================================================

use super::*;

fn plans(s: &mut Setup, say: &str, input: Value) -> (Reply, String) {
    with_tool(s, say, "plans", input)
}

fn says(reply: &Reply) -> Vec<&str> {
    reply.choices.iter().map(|one| one.say.as_str()).collect()
}

/// A shutdown in two hours goes in at once, with our line and a button, and
/// "cancel" by its number takes it off again. Undo brings it back.
#[test]
fn a_shutdown_is_planned_and_cancelled() {
    let mut s = setup(&[]);
    let input = json!({ "do": "new", "what": "shut down", "when": "in 2 hours" });
    let (reply, got) = plans(&mut s, "shut down my pc in 2 hours", input);
    assert!(
        got.contains("Planned as plan 1: shut down the computer, "),
        "{got}"
    );
    let line = reply.changed.clone().unwrap_or_default();
    assert!(line.starts_with("Shutdown: to"), "{reply:?}");
    assert_eq!(says(&reply), ["cancel plan 1"]);
    assert_eq!(reply.text, "There you go.");

    let (_, got) = plans(&mut s, "what is planned", json!({ "do": "show" }));
    assert!(got.contains("plan 1: shut down the computer, "), "{got}");
    assert!(got.contains("Cancel one only if they said which."), "{got}");

    let (_, got) = plans(&mut s, "cancel that", json!({ "do": "cancel" }));
    assert!(
        got.contains("Nothing was cancelled. This is scheduled: plan 1: "),
        "{got}"
    );
    let input = json!({ "do": "cancel", "number": 9 });
    let (_, got) = plans(&mut s, "cancel that", input);
    assert!(
        got.contains("Nothing was cancelled. There is no plan 9."),
        "{got}"
    );

    let input = json!({ "do": "cancel", "number": "plan 1" });
    let (reply, got) = plans(&mut s, "cancel that", input);
    assert!(
        got.contains("Cancelled: plan 1, shut down the computer, "),
        "{got}"
    );
    let line = reply.changed.clone().unwrap_or_default();
    assert!(line.starts_with("Cancelled: shutdown, to"), "{reply:?}");
    assert_eq!(says(&reply), ["undo that"]);
    let (_, got) = plans(&mut s, "what is planned", json!({ "do": "show" }));
    assert!(got.contains("Nothing is planned."), "{got}");
    let back = s.order("undo that");
    assert!(back.ok, "{back:?}");
    let (_, got) = plans(&mut s, "what is planned", json!({ "do": "show" }));
    assert!(got.contains("plan 1: shut down the computer, "), "{got}");
}

/// Without a number it goes by what it is. One that fits is cancelled, and when
/// none or several do, nothing is.
#[test]
fn it_is_cancelled_by_what_it_is() {
    let mut s = setup(&[]);
    let new = |what: &str, when: &str, about: &str| json!({ "do": "new", "what": what, "when": when, "about": about });
    for input in [
        new("shut down", "in 2 hours", ""),
        new("timer", "10 minutes", "rice"),
        new("timer", "4 minutes", "eggs"),
        new("remind", "in 3 hours", "water the ferns"),
        new("alarm", "in 5 hours", ""),
    ] {
        let (reply, got) = plans(&mut s, "set that for me please", input);
        assert!(reply.changed.is_some(), "{got}");
    }
    let mut cancel = |what: &str, about: &str| {
        let input = json!({ "do": "cancel", "what": what, "about": about });
        plans(&mut s, "cancel it", input).1
    };
    let got = cancel("timer", "");
    assert!(
        got.contains("These fit: ") && got.contains("timer 1: rice"),
        "{got}"
    );
    assert!(!got.contains("shut down"), "{got}");
    let got = cancel("timer", "soup");
    assert!(
        got.contains("\"soup\" isn't there. This is there: plan 1"),
        "{got}"
    );
    let got = cancel("restart", "");
    assert!(got.contains("\"restart\" isn't there."), "{got}");
    for (what, about, gone) in [
        ("timer", "the eggs", "eggs"),
        ("shut down", "", "shut down the computer"),
        ("alarm", "", "alarm"),
        // The name counts, also with the wrong kind.
        ("timer", "ferns", "water the ferns"),
        ("timer", "", "rice"),
    ] {
        let got = cancel(what, about);
        assert!(
            got.contains("Cancelled: ") && got.contains(gone),
            "{what}: {got}"
        );
    }
    assert!(cancel("shut down", "").contains("Nothing is planned."));
}

/// A plan to go off that came out of the blanks really does it: a minute before
/// it says so, and then the computer goes off.
#[test]
fn a_planned_shutdown_goes_off_when_it_is_time() {
    let mut s = setup(&[]);
    let input = json!({ "do": "new", "what": "shut down", "when": "in 10 minutes" });
    plans(&mut s, "turn the pc off in 10 minutes", input);
    let off = |s: &Setup| {
        let ran = s.runner.pretended.lock().unwrap();
        ran.iter().any(|one| one.contains("poweroff"))
    };
    let now = chrono::Local::now();
    let minutes = chrono::Duration::minutes;
    s.assistant.do_what_is_due(now + minutes(9));
    assert!(!off(&s));
    s.assistant.do_what_is_due(now + minutes(11));
    assert!(!off(&s), "it says so a minute before");
    s.assistant.do_what_is_due(now + minutes(13));
    assert!(off(&s));
}

/// Right now asks first, and only a yes turns it off.
#[test]
fn going_off_right_now_asks_first() {
    let mut s = setup(&[]);
    let input = json!({ "do": "new", "what": "shut down", "when": "now" });
    let (reply, _) = plans(&mut s, "turn it off", input);
    assert!(reply.asks, "{reply:?}");
    let off = |s: &Setup| {
        let ran = s.runner.pretended.lock().unwrap();
        ran.iter().any(|one| one.contains("poweroff"))
    };
    assert!(!off(&s));
    s.say("yes");
    assert!(off(&s));
}

/// A question plans nothing.
#[test]
fn a_question_plans_nothing() {
    let mut s = setup(&[]);
    let input = json!({ "do": "new", "what": "shut down", "when": "in 1 hour" });
    let (_, got) = plans(&mut s, "is it bad to shut down the pc every night?", input);
    assert!(got.contains("this line reads like a question"), "{got}");
    let (_, got) = plans(&mut s, "what is planned", json!({ "do": "show" }));
    assert!(got.contains("Nothing is planned."), "{got}");
}

/// A reminder, an alarm and a program at a time, each read back with its time.
#[test]
fn reminders_alarms_and_programs_have_their_time() {
    let mut s = setup(&[]);
    let input = json!({
        "do": "new", "what": "remind", "when": "tomorrow at 9", "about": "call the plumber"
    });
    let (reply, got) = plans(&mut s, "remind me tomorrow at 9 to call the plumber", input);
    assert!(
        got.contains("remind you: call the plumber, tomorrow at 9:00 AM."),
        "{got}"
    );
    assert_eq!(
        reply.changed.as_deref(),
        Some("Reminder: tomorrow at 9:00 AM")
    );
    let input = json!({ "do": "new", "what": "alarm", "when": "every weekday at 7:55" });
    let (reply, got) = plans(&mut s, "wake me every weekday at 7:55", input);
    assert!(got.contains("alarm, Monday to Friday at 7:55 AM."), "{got}");
    assert_eq!(
        reply.changed.as_deref(),
        Some("Alarm: Monday to Friday at 7:55 AM")
    );
    let input = json!({
        "do": "new", "what": "open", "when": "tomorrow at 8 am", "about": "firefox"
    });
    let (reply, got) = plans(&mut s, "open firefox tomorrow at 8 am", input);
    assert!(
        got.contains("open firefox, tomorrow at 8:00 AM."),
        "{got} {reply:?}"
    );
    let input = json!({
        "do": "new", "what": "open", "when": "tomorrow at 8 am", "about": "blorpwriter"
    });
    let (reply, got) = plans(&mut s, "open blorpwriter tomorrow at 8 am", input);
    assert!(got.contains("blorpwriter"), "{got}");
    assert_eq!(reply.changed, None);
}

/// Timers and the stopwatch start and stop, and the list has both kinds.
#[test]
fn timers_run_and_stop() {
    let mut s = setup(&[]);
    let input = json!({
        "do": "new", "what": "timer", "when": "in 10 minutes", "about": "pasta"
    });
    let (reply, got) = plans(&mut s, "pasta timer 10 min", input);
    assert!(
        got.contains("Runs as timer 1: pasta, 10 minutes."),
        "{got} {reply:?}"
    );
    assert_eq!(
        reply.changed.as_deref(),
        Some("Timer for pasta: 10 minutes")
    );
    let input = json!({ "do": "new", "what": "stopwatch" });
    let (_, got) = plans(&mut s, "start the stopwatch", input);
    assert!(got.contains("Runs as timer 2: stopwatch."), "{got}");
    let input = json!({ "do": "cancel", "number": "timer 1" });
    let (reply, got) = plans(&mut s, "stop the pasta one", input);
    assert!(got.contains("Cancelled: timer 1, pasta, "), "{got}");
    assert!(reply.changed.is_some());
    let (_, got) = plans(&mut s, "what runs", json!({ "do": "show" }));
    assert!(
        got.contains("timer 2: stopwatch") && !got.contains("timer 1: "),
        "{got}"
    );
}

/// What is missing or not clear does nothing, and the AI hears what it is.
#[test]
fn what_is_missing_is_asked_for() {
    let mut s = setup(&[]);
    let ask = "Ask them. Put your best guess on a button with offer_a_button, and say they can \
               type what they mean.";
    for (input, says) in [
        (
            json!({ "do": "new", "what": "shut down" }),
            format!("Nothing was planned. The time is missing. {ask}"),
        ),
        (
            json!({ "do": "new", "what": "remind", "when": "soonish", "about": "tea" }),
            format!("Nothing was planned. \"soonish\" isn't clear as a time. {ask}"),
        ),
        (
            json!({ "do": "new", "what": "remind", "when": "in 2 hours" }),
            format!(
                "Nothing was planned. What to open, or what to remind them of, is missing. {ask}"
            ),
        ),
        (
            json!({ "do": "new", "what": "explode", "when": "in 2 hours" }),
            "Nothing was done. plans can only do: shut down, restart, open, remind, alarm, timer, \
             stopwatch."
                .to_string(),
        ),
        (
            json!({ "do": "new", "what": "open", "when": "now", "about": "firefox" }),
            "Nothing was done yet. Use the tool open for that.".to_string(),
        ),
    ] {
        let (_, got) = plans(&mut s, "do that thing please", input);
        assert!(got.contains(&says), "{says}\n{got}");
        assert!(!got.contains("This didn't work"), "{got}");
    }
}

/// An order for one of these comes back from do_it with the right tool in it.
/// Music at a time has no blank, so it stays.
#[test]
fn do_it_points_to_plans() {
    let mut s = setup(&[]);
    let says = "Nothing was done yet. Use the tool plans for that.";
    for order in [
        "shut down in 2 hours",
        "restart the computer",
        "remind me to call Ana at 6 pm",
        "wake me at 7 am",
        "set a timer for 5 minutes",
        "start the stopwatch",
        "open firefox every day at 8 am",
    ] {
        let input = json!({ "order": order });
        let (_, got) = with_tool(&mut s, "please do that", "do_it", input);
        assert!(got.contains(says), "{order}: {got}");
    }
    let input = json!({ "order": "turn on dark mode every day at 8 pm" });
    let (_, got) = with_tool(&mut s, "dark at 8 please", "do_it", input);
    assert!(!got.contains(says), "{got}");
}

// END OF FILE
