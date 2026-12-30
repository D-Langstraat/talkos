// ============================================================================
// File: talkos-core/tests/asks/numbers.rs
// Module: Numbers (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What people ask about numbers they have, most of them with no word of
// statistics. The model only says what is wanted, our code does the rest.
//
//   - The first test only takes the calls in the tables and needs no model.
//   - The second one asks a real model:
//     REAL_MODEL=http://127.0.0.1:11434 cargo test --test assistant \
//       numbers -- --ignored --nocapture
//   - With ONLY=(some text), only lines with that text in them count.
// ============================================================================

use crate::people::person_with;
use talkos_core::core::calc::{asked, stats::Like, steps};

/// Works out one call, like "median 2 4 9", and returns the result in words. It
/// panics when the call makes no sense.
fn says(call: &str) -> String {
    let ask = asked::read(call).unwrap().unwrap();
    steps::work(&ask, Like::Excel).unwrap().says
}

/// Returns the lines of a table, each as the question and the calls that
/// answer it.
fn lines(table: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let only = std::env::var("ONLY").unwrap_or_default();
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    let lines = lines.filter(move |l| l.contains(&only));
    lines.map(|l| l.split_once('\t').unwrap())
}

/// Each call in the lists is one that can be worked out.
#[test]
fn numbers_in_the_lists_can_be_worked_out() {
    let seen = lines(include_str!("../people/numbers_asked.tsv"));
    let unseen = lines(include_str!("../people/numbers_asked_unseen.tsv"));
    let more = lines(include_str!("../people/numbers_asked_more.tsv"));
    for (_, call) in seen.chain(more).chain(unseen) {
        for call in call.split(" || ") {
            // A call that begins with "= " is a plain sum and is not for this
            // part of the code.
            assert!(call.starts_with("= ") || !says(call).is_empty(), "{call}");
        }
    }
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
        let started = std::time::Instant::now();
        let reply = s.say(ask);
        println!(
            "==== {ask} ({} ms)\n{}\n",
            started.elapsed().as_millis(),
            reply.text
        );
    }
}

// END OF FILE
