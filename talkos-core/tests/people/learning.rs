//! He starts with nothing and learns how somebody talks.
//!
//! Everyone in `learns.tsv` says each thing in a way of their own, says yes or
//! puts it right, and comes back a week later: with the very same words, which
//! no model has to read any more, and with new sentences in which a word of
//! theirs turns up again. When learning no longer helps, this fails.
//!
//! With a model, for how much is right and how fast:
//! REAL_MODEL=http://127.0.0.1:11434 cargo test --test assistant \
//! learns_how_they_talk -- --ignored --nocapture

use super::*;
use std::time::Instant;

struct Row {
    who: &'static str,
    wish: &'static str,
    said: &'static str,
    /// Another wish, and a new sentence for it with a word of theirs.
    later: Option<(&'static str, &'static str)>,
}

fn rows(table: &'static str) -> Vec<Row> {
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    lines
        .map(|line| {
            let cells: Vec<_> = line.split('\t').collect();
            let [who, wish, said, other, new] = cells[..] else {
                panic!("{line}");
            };
            Row {
                who,
                wish,
                said,
                later: (other != "-").then_some((other, new)),
            }
        })
        .collect()
}

#[derive(Default)]
struct Count {
    all: usize,
    right: usize,
    /// "Did you mean that?", and it was that.
    asked: usize,
    wrong: usize,
    reads: usize,
    were_read: Vec<String>,
    /// What a word of theirs stood for went along.
    with_theirs: usize,
    seconds: Vec<f64>,
}

impl std::fmt::Display for Count {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut seconds = self.seconds.clone();
        seconds.sort_by(f64::total_cmp);
        let middle = seconds.get(seconds.len() / 2).copied().unwrap_or_default();
        write!(
            f,
            "{} of {} right at once, {} after one question, {} something else, \
             {} read by the model, {middle:.2} s in the middle",
            self.right, self.all, self.asked, self.wrong, self.reads
        )
    }
}

fn desk(kept: Option<&Path>) -> Setup {
    let mut s = at_a_desk();
    if let Some(kept) = kept {
        copy_files(kept, &s.home.join("../data"));
        s.restart();
    }
    s
}

/// What the wish does on this desk, said as the menu says it.
fn what_it_does(wish: &str, needs: &[&str]) -> (Came, Came) {
    let place = std::env::var("REAL_MODEL").ok();
    std::env::remove_var("REAL_MODEL");
    let mut s = desk(None);
    needs.iter().for_each(|first| {
        s.say(first);
    });
    let from = s.pretended().len();
    let before = look_around(&s, from, None);
    let reply = s.say(wish);
    let came = look_around(&s, from, Some(&reply));
    if let Some(place) = place {
        std::env::set_var("REAL_MODEL", place);
    }
    (before, came)
}

/// Back to light needs dark before it, and so on.
fn needs(wish: &str) -> &'static [&'static str] {
    match wish {
        "make everything light" => &["make everything dark"],
        "unmute" => &["mute"],
        "turn off night light" => &["turn on night light"],
        "turn off do not disturb" => &["turn on do not disturb"],
        _ => &[],
    }
}

/// A desk where he knows what is in `kept`, right before they say it.
fn sits_down(kept: &Path, wish: &str) -> Setup {
    let mut s = desk(Some(kept));
    for first in needs(wish) {
        s.assistant.goes_by(Way::Rules);
        s.say(first);
    }
    if std::env::var("REAL_MODEL").is_err() {
        s.reads(&[&format!("do: {wish}"), "talk:", &format!("do: {wish}")]);
    }
    s.assistant.goes_by(Way::Model);
    s
}

/// They say it, and it is right, asked about, or something else. Returns
/// whether it was right, and what he offered if that was it.
fn say(kept: &Path, wish: &str, said: &str, count: &mut Count) -> (bool, Option<String>) {
    let (before, meant) = what_it_does(wish, needs(wish));
    let mut s = sits_down(kept, wish);
    let from = s.pretended().len();
    let read = s.readings();
    let start = Instant::now();
    let reply = s.say(said);
    count.seconds.push(start.elapsed().as_secs_f64());
    count.all += 1;
    let was_read = s.readings() > read;
    count.reads += usize::from(was_read);
    if was_read {
        count.were_read.push(said.to_string());
    }
    let came = look_around(&s, from, Some(&reply));
    if std::env::var("REAL_MODEL").is_err() && was_read && kept.join("memory.db").exists() {
        count.with_theirs += usize::from(s.last_question().contains("they meant"));
    }
    // There is only one computer at a time.
    drop(s);
    let offer = reply.choices.first().map(|c| c.say.clone());
    let offer = offer.filter(|_| reply.by_key);
    let offers_it = offer
        .filter(|offer| offer == wish || what_it_does(offer, needs(wish)).1.is(&meant, &before));
    let right = came.is(&meant, &before);
    if right {
        count.right += 1;
    } else if offers_it.is_some() {
        // The first time that is how it should be.
        count.asked += 1;
    } else if came.did_something(&before) {
        count.wrong += 1;
    }
    (right, offers_it)
}

/// They answer his question, or put it right, the way one does. A model may
/// read the same words in another way the second time, so they go by what he
/// says now. Gives back what was said, for when it didn't stick.
fn teach(kept: &Path, wish: &str, said: &str, good_offer: Option<String>) -> String {
    let (before, meant) = what_it_does(wish, needs(wish));
    let mut s = sits_down(kept, wish);
    let from = s.pretended().len();
    let reply = s.say(said);
    let right = look_around(&s, from, Some(&reply)).is(&meant, &before);
    let offer = reply.choices.first().filter(|_| reply.by_key);
    let is_it = |say: &String| say == wish || Some(say) == good_offer.as_ref();
    let answer = match right {
        _ if offer.is_some_and(|offer| is_it(&offer.say)) => "yes".to_string(),
        false => format!("I meant {wish}"),
        true => String::new(),
    };
    let mut talk = format!("{said} => {} | {:?}", reply.text, reply.choices);
    if !answer.is_empty() {
        let then = s.say(&answer);
        talk += &format!("\n    {answer} => {}", then.text);
    }
    s.say("thanks");
    for _ in 0..2 {
        s.assistant.quiet_work();
    }
    copy_files(&s.home.join("../data"), kept);
    talk
}

fn learns(table: &'static str, tell: bool) {
    let rows = rows(table);
    let mut people: Vec<&str> = rows.iter().map(|row| row.who).collect();
    people.dedup();
    for who in people {
        let nothing = tempfile::tempdir().unwrap();
        let kept = tempfile::tempdir().unwrap();
        let theirs: Vec<&Row> = rows.iter().filter(|row| row.who == who).collect();
        let (mut first, mut same) = (Count::default(), Count::default());
        let (mut new, mut without) = (Count::default(), Count::default());
        let mut talks = Vec::new();
        for row in &theirs {
            let (_, offer) = say(kept.path(), row.wish, row.said, &mut first);
            talks.push(teach(kept.path(), row.wish, row.said, offer));
        }
        for (row, talk) in theirs.iter().zip(&talks) {
            let (right, _) = say(kept.path(), row.wish, row.said, &mut same);
            if tell && !right {
                println!("  {who}, a week later it was gone: {talk}");
            }
            let Some((wish, said)) = row.later else {
                continue;
            };
            let (right, _) = say(kept.path(), wish, said, &mut new);
            if tell && !right {
                println!("  {who}, a new sentence: {said}");
            }
            if std::env::var("REAL_MODEL").is_ok() {
                say(nothing.path(), wish, said, &mut without);
            }
        }
        println!("{who}, the first day: {first}");
        println!("{who}, the same words a week later: {same}");
        println!("{who}, new sentences a week later: {new}");
        if without.all > 0 {
            println!("{who}, those sentences with nothing learned: {without}");
        }
        assert_eq!(same.wrong, 0);
        assert!(100 * same.right >= 95 * same.all, "{who}: {same}");
        let again = if tell { &same.were_read[..] } else { &[] };
        assert_eq!(
            same.reads, 0,
            "{who}: words from last week were read again {again:?}"
        );
        if std::env::var("REAL_MODEL").is_err() {
            assert_eq!(
                new.with_theirs, new.all,
                "{who}: read as if he had never heard them"
            );
        }
        assert!(new.right >= without.right, "{who}: learning doesn't help");
    }
}

#[test]
fn what_they_said_once_is_known_a_week_later() {
    std::env::remove_var("REAL_MODEL");
    learns(include_str!("learns.tsv"), true);
}

#[test]
fn what_strangers_said_once_is_known_a_week_later() {
    std::env::remove_var("REAL_MODEL");
    learns(include_str!("learns_unseen.tsv"), false);
}

#[test]
#[ignore = "with a real model"]
fn he_learns_how_they_talk() {
    learns(include_str!("learns.tsv"), true);
}

#[test]
#[ignore = "with a real model"]
fn he_learns_how_strangers_talk() {
    learns(include_str!("learns_unseen.tsv"), false);
}
