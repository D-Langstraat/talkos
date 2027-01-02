// ============================================================================
// File: talkos-core/tests/asks/never_loses_the_thread.rs
// Module: Never Loses the Thread (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A chat has a place of its own in what a model reads, and nothing may push it
// out. These tests fill that room up in every way it gets full, and look at
// what the model really got.
//
//   - Each test runs with the model on this computer and with the one in the
//     cloud. Both go the same way, only with rooms of another size.
//   - What has to leave is written down first by whoever answers.
//   - The models are pretend ones with answers that are written down here. How
//     well a real one follows a chat is measured with a real one.
// ============================================================================

use super::at_the_tools::call;
use super::old_talk::{does, here, in_the_cloud, new_chat};
use super::*;
use serde_json::json;
use std::sync::atomic::Ordering::Relaxed;

// ============================================================================
// Internal Helpers
// ============================================================================

/// A text that weighs about `words` words and says which one it is.
fn long(which: usize, words: usize) -> String {
    [
        format!("Answer {which}. "),
        "wind and tide ".repeat(words / 3),
    ]
    .concat()
}

/// A form that is filled in, with `first` under the first number.
fn filled_in(first: &str) -> String {
    let rest = (2..=30).map(|nth| format!("\n{nth}. Told them."));
    [format!("1. {first}"), rest.collect()].concat()
}

/// Lets the quiet work run until there is nothing left to do.
fn quietly(s: &mut Setup, all: &[String]) {
    s.cloud.got.lock().unwrap().clear();
    s.model.asked.lock().unwrap().clear();
    *s.cloud.answers.lock().unwrap() = all.to_vec();
    *s.model.answers.lock().unwrap() = all.to_vec();
    while s.assistant.quiet_work() {}
}

/// What was asked of whoever sums up, or None.
fn asked_to_sum_up(s: &Setup) -> Option<String> {
    let here = s.model.asked.lock().unwrap().clone();
    let there = s.cloud.got.lock().unwrap().clone();
    let mut all = here.into_iter().chain(there).rev();
    all.find(|one| one.contains("Write down your own side, so that you can go on"))
}

// ============================================================================
// Testing: Nothing Pushes It Out
// ============================================================================

/// Every question reads a long file. What was found goes, what was said stays.
#[test]
fn pages_and_files_never_push_the_chat_out() {
    for start in [here, in_the_cloud] {
        let mut s = start();
        let lines: String = (1..=4000).map(|n| format!("{n}: 41{n}, 77{n}\n")).collect();
        s.write("Documents/log.txt", &lines);
        does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
        for nth in 1..=14 {
            let read = json!({ "path": "~/Documents/log.txt", "from_line": nth * 200 });
            let all = [
                call("read_file", read),
                format!("Nothing odd in part {nth}."),
            ];
            let (_, got) = does(&mut s, &format!("anything odd in part {nth}"), &all);
            let got = got.last().unwrap();
            assert!(got.contains("the boat is called Marta"), "{nth}: {got}");
            for before in 1..nth {
                let said = format!("anything odd in part {before}");
                let answer = format!("Nothing odd in part {before}.");
                assert!(got.contains(&said), "{before} is gone at {nth}: {got}");
                assert!(got.contains(&answer), "{before} is gone at {nth}: {got}");
            }
        }
    }
}

/// So does everything that is read for a single question.
#[test]
fn many_steps_for_one_question_dont_push_it_out() {
    for start in [here, in_the_cloud] {
        let mut s = start();
        let lines: String = (1..=9000).map(|n| format!("{n}: 41{n}, 77{n}\n")).collect();
        s.write("Documents/log.txt", &lines);
        does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
        let read = |nth: usize| {
            let from = json!({ "path": "~/Documents/log.txt", "from_line": 1 + nth * 200 });
            call("read_file", from)
        };
        let all: Vec<String> = (0..25).map(read).chain(["All fine.".into()]).collect();
        let (reply, got) = does(&mut s, "is anything odd in all of it", &all);
        assert!(reply.text.contains("All fine."), "{reply:?}");
        for one in &got {
            assert!(one.contains("the boat is called Marta"), "{one}");
            assert!(one.contains("is anything odd in all of it"), "{one}");
        }
    }
}

// ============================================================================
// Testing: What Is Older Is Told in Short
// ============================================================================

/// Somebody who types on and on leaves no quiet moment. Then they wait until
/// it is written down, and until then every word of the chat is there.
#[test]
fn no_line_leaves_before_it_is_written_down() {
    let short = |nth: usize| format!("They wrote short version {nth}, and tar suits the boat.");
    for (start, words) in [(here as fn() -> Setup, 250), (in_the_cloud, 1_500)] {
        let mut s = start();
        does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
        let mut written: usize = 0;
        for nth in 1..=24 {
            let all = [
                long(nth, words),
                [SUMS_UP, &filled_in(&short(written + 1))].concat(),
            ];
            let (reply, got) = does(&mut s, &format!("tell me about part {nth}"), &all);
            assert!(
                reply.text.contains(&format!("Answer {nth}.")),
                "{nth}: {reply:?}"
            );
            let answered = got.last().unwrap();
            match asked_to_sum_up(&s) {
                // Everything that goes was in front of whoever wrote it down.
                Some(asked) => {
                    written += 1;
                    let begins = match written {
                        1 => "the boat is called Marta".to_string(),
                        _ => short(written - 1),
                    };
                    assert!(asked.contains(&begins), "{nth}: {asked}");
                    // What stays isn't told as well.
                    let newest = long(nth - 1, words);
                    assert!(!asked.contains(newest.trim_end()), "{nth}: {asked}");
                    assert!(answered.contains(newest.trim_end()), "{nth}");
                    assert!(answered.contains(&short(written)), "{nth}: {answered}");
                    // It goes under the one before.
                    if written > 1 {
                        let before = short(written - 1);
                        assert!(answered.contains(&before), "{nth}: {answered}");
                    }
                }
                None if written == 0 => {
                    for before in 1..nth {
                        let said = long(before, words);
                        assert!(answered.contains(said.trim_end()), "{before} at {nth}");
                    }
                }
                None => assert!(answered.contains(&short(written)), "{nth}: {answered}"),
            }
            // Never just how an answer began.
            assert!(!answered.contains("You said: Answer"), "{nth}: {answered}");
        }
        // Many lines go at once, so nobody waits with every question.
        assert!((1..=6).contains(&written), "{written}");
    }
}

/// They see what they are waiting for.
#[test]
fn while_it_is_written_down_they_see_that() {
    let mut s = here();
    let mut seen = Vec::new();
    for nth in 1..=24 {
        let all = [
            long(nth, 250),
            [SUMS_UP, "1. They asked about the parts one by one."].concat(),
        ];
        *s.model.answers.lock().unwrap() = all.to_vec();
        let said = format!("tell me about part {nth}");
        s.assistant.handle(&mut s.session, &said, &mut |now| {
            if let talkos_core::core::assistant::Progress::Doing(what) = now {
                seen.push(what.to_string());
            }
        });
    }
    let told = seen.iter().filter(|one| one.starts_with("Writing down"));
    assert!((1..=6).contains(&told.count()), "{seen:?}");
}

/// When no model can write it down, the lines that have to go are still told
/// in short: what they said, and how each answer began.
#[test]
fn without_anyone_to_write_it_the_beginnings_stay() {
    for (start, words) in [(here as fn() -> Setup, 250), (in_the_cloud, 1_500)] {
        let mut s = start();
        does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
        for nth in 1..=24 {
            let all = [long(nth, words), SUMS_UP.to_string()];
            let (_, got) = does(&mut s, &format!("tell me about part {nth}"), &all);
            let got = got.last().unwrap();
            assert!(got.contains("the boat is called Marta"), "{nth}: {got}");
            if nth == 24 {
                assert!(got.contains("They said: the boat is called Marta"));
            }
        }
    }
}

/// In a quiet moment whoever answers writes it down, with the chat still in
/// front of it. After that it stands there in those words, also when TalkOS
/// starts again.
#[test]
fn in_a_quiet_moment_it_is_written_down_before_a_line_leaves() {
    const SHORT: &str = "Their boat is Marta. They asked about the parts one by one.";
    for (start, words) in [(here as fn() -> Setup, 250), (in_the_cloud, 1_500)] {
        let mut s = start();
        does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
        quietly(&mut s, &[filled_in(SHORT)]);
        assert_eq!(asked_to_sum_up(&s), None, "a short chat needs none");
        let mut last = String::new();
        let mut written = None;
        for nth in 1..=24 {
            let all = [long(nth, words)];
            let (_, got) = does(&mut s, &format!("tell me about part {nth}"), &all);
            last = got.last().unwrap().clone();
            quietly(&mut s, &[filled_in(SHORT)]);
            written = asked_to_sum_up(&s);
            if written.is_some() {
                break;
            }
        }
        let written = written.expect("never written down");
        // Nothing had left by then. The model on this computer has read all but
        // the end of it already.
        assert!(!last.contains("Earlier in this chat"), "{last}");
        let is_here = Settings::load().unwrap().ai.mode != AiMode::Cloud;
        let (told, _) = written
            .split_once("[For you only: this part of the chat")
            .unwrap();
        assert!(
            !is_here || last.starts_with(told),
            "{last}\n----\n{written}"
        );
        let (_, got) = does(&mut s, "and the next part", &["It's long.".into()]);
        let got = got.last().unwrap().clone();
        assert!(got.contains(SHORT), "{got}");
        assert!(!got.contains("Answer 1."), "{got}");
        s.restart();
        let (_, got) = does(&mut s, "and the one after", &["Longer.".into()]);
        let got = got.last().unwrap();
        assert!(got.contains(SHORT), "{got}");
        assert!(got.contains("and the next part") && got.contains("It's long."));
        assert_eq!(got.matches(SHORT).count(), 1, "{got}");
    }
}

/// The model on this computer sometimes pours everything into the first line and
/// stops. It is asked to go on from there, with that line cut.
#[test]
fn a_summary_that_stopped_too_early_goes_on() {
    let mut s = here();
    for nth in 1..=24 {
        let ran = format!("{SUMS_UP}1. The keel, {}", "wood, ".repeat(70));
        let rest = format!("{SUMS_UP}{}", filled_in("The keel, wood..."));
        let all = [long(nth, 250), ran, rest];
        let (_, got) = does(&mut s, &format!("tell me about part {nth}"), &all);
        let asks = |one: &&String| one.contains("Write down your own side");
        let asked: Vec<&String> = got.iter().filter(asks).collect();
        if asked.is_empty() {
            continue;
        }
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[0].ends_with("1."), "{}", asked[0]);
        assert!(asked[1].ends_with("wood...\n2."), "{}", asked[1]);
        let got = got.last().unwrap();
        assert!(got.contains("You said: The keel, wood..."), "{got}");
        assert!(got.contains("You said: Told them."), "{got}");
        return;
    }
    panic!("never written down");
}

/// A new chat begins with none of it.
#[test]
fn a_new_chat_begins_empty() {
    let mut s = here();
    for nth in 1..=20 {
        does(&mut s, &format!("about part {nth}"), &[long(nth, 250)]);
    }
    new_chat(&mut s);
    let (_, got) = does(&mut s, "hello there", &["Hi.".into()]);
    assert!(!got.last().unwrap().contains("about part"));
}

/// One long text that they pasted doesn't take the place of the rest.
#[test]
fn a_long_text_of_theirs_leaves_room_for_the_talk() {
    let mut s = here();
    does(&mut s, "the boat is called Marta", &["Nice name.".into()]);
    let pasted = ["look at this ", &"salt and rope ".repeat(2_500), "the end"].concat();
    does(&mut s, &pasted, &["A lot of rope.".into()]);
    for nth in 1..=4 {
        does(&mut s, &format!("and part {nth}"), &["Fine.".into()]);
    }
    let (_, got) = does(&mut s, "what was the boat called", &["Marta.".into()]);
    let got = got.last().unwrap();
    assert!(got.contains("the boat is called Marta"), "{got}");
    assert!(
        got.contains("look at this salt") && got.contains("the end"),
        "{got}"
    );
    assert!(got.len() < 60_000, "{}", got.len());
}

/// "Did you make it?" is about the line before. A yes to that is no claim about
/// this turn, so no check says that nothing was done. After an order it is one.
#[test]
fn a_yes_about_something_done_before_is_left_alone() {
    let mut s = setup(&[]);
    s.model.calls.store(true, Relaxed);
    let makes = json!({
        "name": "chairs", "folder": "Documents", "kind": "text", "content": "Six chairs."
    });
    let yes = "Yes, I made the file chairs.txt in your documents.";
    let all = [
        call("make_file", makes),
        "It's there.".to_string(),
        yes.to_string(),
        "I made the file tables.txt.".to_string(),
        "I made the file tables.txt.".to_string(),
        "I made the file tables.txt.".to_string(),
    ];
    *s.model.answers.lock().unwrap() = all.to_vec();
    s.say("make a text file called chairs in my documents, it says six chairs");
    let reply = s.say("did you realy make it?");
    assert_eq!(reply.text, yes, "{reply:?}");
    let reply = s.say("make one called tables too");
    assert_ne!(reply.text, "I made the file tables.txt.", "{reply:?}");
}

/// The same for what he only said before, like a name that he picked. Something
/// that never came up is still doubted.
#[test]
fn a_pick_from_before_is_no_claim_either() {
    let mut s = here();
    let picks = "Bramble is a good name for a brown rabbit.".to_string();
    does(
        &mut s,
        "whats a good name for a brown rabbit, pick one",
        &[picks],
    );
    let again = "I picked the name Bramble for your rabbit.".to_string();
    let (reply, _) = does(
        &mut s,
        "which name did you pick for the rabbit",
        std::slice::from_ref(&again),
    );
    assert_eq!(reply.text, again, "{reply:?}");
    let never = vec!["I deleted the folder with the invoices.".to_string(); 4];
    let (reply, _) = does(&mut s, "is there still a folder with invoices", &never);
    assert_ne!(reply.text, never[0], "{reply:?}");
}

/// A line that shares two words with something Paco can do comes to a model as
/// it was typed, without a word about that skill.
#[test]
fn no_skill_is_whispered_in_front_of_a_line() {
    for start in [here, in_the_cloud] {
        let mut s = start();
        for said in [
            "why do phones have so many notifications for each app",
            "how long can lemonade be kept once the bottle is open",
            "my export business sends data to spain, is that common",
        ] {
            let (_, got) = does(&mut s, said, &["That depends.".into()]);
            let got = got.last().unwrap();
            assert!(got.contains(said), "{got}");
            assert!(!got.contains("To have you"), "{got}");
        }
    }
}

// END OF FILE
