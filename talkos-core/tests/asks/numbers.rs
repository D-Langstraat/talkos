//! What people ask about numbers they have, most of them with no word of
//! statistics. The model only says what is wanted, our code does the rest.
//!
//! REAL_MODEL=http://127.0.0.1:11434 cargo test --test assistant numbers --
//! --ignored --nocapture

use super::*;
use crate::people::person_with;
use talkos_core::core::calc::{asked, stats::Like, steps};

fn says(call: &str) -> String {
    let ask = asked::read(call).unwrap().unwrap();
    steps::work(&ask, Like::Excel).unwrap().says
}

fn lines(table: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let only = std::env::var("ONLY").unwrap_or_default();
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    let lines = lines.filter(move |l| l.contains(&only));
    lines.map(|l| l.split_once('\t').unwrap())
}

fn right(table: &'static str, tell: bool) -> (usize, usize) {
    let (mut right, mut all) = (0, 0);
    for (ask, call) in lines(table) {
        let mut s = person_with(&["Calculator=Math", "LibreOffice Calc=Spreadsheet"]);
        s.assistant.goes_by(Way::Model);
        let started = std::time::Instant::now();
        let reply = s.say(ask).text;
        let good = call
            .split(" || ")
            .any(|call| match call.strip_prefix("= ") {
                Some(figure) => reply.contains(figure),
                None => reply == says(call),
            });
        all += 1;
        right += usize::from(good);
        if tell {
            let took = started.elapsed().as_millis();
            let sign = if good { "+" } else { "-" };
            println!("{sign} {took} ms {ask} => {}", reply.replace('\n', " / "));
        }
    }
    (right, all)
}

/// Each call in the lists is one that can be worked out.
#[test]
fn numbers_in_the_lists_can_be_worked_out() {
    let seen = lines(include_str!("../people/numbers_asked.tsv"));
    let unseen = lines(include_str!("../people/numbers_asked_unseen.tsv"));
    let more = lines(include_str!("../people/numbers_asked_more.tsv"));
    for (_, call) in seen.chain(more).chain(unseen) {
        for call in call.split(" || ") {
            assert!(call.starts_with("= ") || !says(call).is_empty(), "{call}");
        }
    }
}

/// The numbers of a file go to the calculator, and the model never gets one of
/// them to read.
#[test]
fn numbers_come_straight_from_a_file() {
    let mut s = person_with(&["Calculator=Math"]);
    s.write(
        "Documents/costs.csv",
        "Item,Shop,Price,Qty\npens,Kay,1200.50,3\npaper,Lou,12,4\nink,Kay,7.25,5\n",
    );
    s.reads(&["talk: calc average price"]);
    let reply = s.say("what's the average price in costs.csv?");
    assert_eq!(reply.text, "The average is 406.58.", "{reply:?}");
    let asked = s.model.asked.lock().unwrap().join("\n");
    assert!(asked.contains("Price (3 numbers)"), "{asked}");
    assert!(
        !asked.contains("1200") && !asked.contains("7.25"),
        "{asked}"
    );
    s.reads(&["talk: calc total qty"]);
    let reply = s.say("add up the qty in costs.csv");
    assert!(reply.text.contains("12"), "{reply:?}");
    // It names no column, so he asks which one.
    s.reads(&["talk:"]);
    let reply = s.say("what's the average in costs.csv?");
    assert!(reply.text.contains("Price, Qty"), "{reply:?}");
    // He stays out of a folder, and then out of its numbers as well.
    s.say("stay out of my documents folder");
    s.reads(&["talk: calc average price"]);
    let reply = s.say("what's the average price in costs.csv?");
    assert!(!reply.text.contains("406"), "{reply:?}");
}

/// "Excel says something else" is no mistake: he knows what others count in
/// another way, and what comes out then.
#[test]
fn he_knows_why_others_get_something_else() {
    let mut s = person_with(&["Calculator=Math"]);
    s.reads(&["talk: calc spread 5 7 7 9 12"]);
    let reply = s.say("how far apart are 5 7 7 9 12?");
    assert!(reply.text.contains("2.65"), "{reply:?}");
    // The number they name is what one of the other ways comes to.
    s.reads(&["talk:"]);
    let reply = s.say("my spreadsheet gets 2.37, why?");
    assert!(reply.text.contains("STDEV.P"), "{reply:?}");
    // No way comes to this one, so it is talked about.
    s.reads(&["talk:"]);
    let answer = "It may have been divided by n, and a number may differ.";
    s.model.answers.lock().unwrap().push(answer.into());
    let reply = s.say("my spreadsheet gets 3.91, why?");
    assert!(reply.text.contains("divided by n"), "{reply:?}");
    assert!(reply.details.unwrap().contains("2.3664"));
    let asked = s.model.asked.lock().unwrap().join("\n");
    assert!(
        asked.contains("STDEV.P in Excel): standard deviation 2.3664"),
        "{asked}"
    );
    // Asked about what came out, a model works out the same once more, or
    // takes what others get for a claim. It is a talk about the last one.
    s.reads(&["talk: calc differ 5 6 4 5 | 7 8 6 8"]);
    let first = s.say("hens on corn laid 5 6 4 5, on wheat 7 8 6 8, is wheat better?");
    assert!(first.text.contains("against"), "{first:?}");
    for (says, call, tells) in [
        (
            "my spreadsheet says p is 0.0061, why is yours different",
            "differ 7 8 6 8 | 5 6 4 5",
            "direction",
        ),
        (
            "and mine says 0.03, how come",
            "against 5 6 4 5 7 8 6 8 | 0.03",
            "looked at it",
        ),
    ] {
        s.reads(&[&format!("talk: calc {call}")]);
        let answer = "They may have looked at it in one direction.";
        s.model.answers.lock().unwrap().push(answer.into());
        let reply = s.say(says);
        assert!(reply.text.contains(tells), "{reply:?}");
    }
    // Their choice of how it's counted.
    let four = "calc quartiles 1 2 3 4";
    s.reads(&[&format!("talk: {four}")]);
    assert!(s
        .say("the quarters of 1 2 3 4")
        .text
        .contains("between 1.75 and 3.25"));
    s.say("count statistics like a textbook");
    s.reads(&[&format!("talk: {four}")]);
    assert!(s
        .say("the quarters of 1 2 3 4")
        .text
        .contains("between 1.25 and 3.75"));
}

#[test]
#[ignore = "with a real model"]
fn numbers_of_theirs_are_worked_out() {
    // TABLE=/tmp/more.tsv for a list of one's own.
    if let Ok(table) = std::env::var("TABLE") {
        let table = std::fs::read_to_string(table).unwrap();
        println!("{:?}", right(Box::leak(table.into_boxed_str()), true));
        return;
    }
    let seen = right(include_str!("../people/numbers_asked.tsv"), true);
    let unseen = right(include_str!("../people/numbers_asked_unseen.tsv"), false);
    println!(
        "NUMBERS {} of {}, never looked at {} of {}",
        seen.0, seen.1, unseen.0, unseen.1
    );
}

/// How the real one tells about math, to look at.
#[test]
#[ignore = "with a real model"]
fn math_is_told_in_words() {
    for ask in [
        "explain the standard error of the mean",
        "whats the difference between variance and standard deviation",
        "how do i work out compound interest",
        "what is a p-value",
    ] {
        let mut s = person_with(&["Calculator=Math"]);
        s.assistant.goes_by(Way::Model);
        let started = std::time::Instant::now();
        let reply = s.say(ask);
        println!(
            "==== {ask} ({} ms)\n{}\n",
            started.elapsed().as_millis(),
            reply.text
        );
    }
}
