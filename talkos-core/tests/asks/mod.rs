//! Hundreds of things people ask, and what comes of them.
//!
//! `asks_hard.tsv` (beside the other tables, in `people`) is written for what goes wrong most: limits, advice, long
//! sentences, words that are also the name of an app. `asks_real.tsv` is what real
//! people said, picked by chance. `*_unseen.tsv` is only counted. Nothing is
//! ever fixed for one line in here: when a kind of line does badly, the step
//! that fails for all of them is what needs work.
//!
//! REAL_MODEL=http://127.0.0.1:11434 WAY=sure cargo test --test assistant
//! asks_ -- --ignored --nocapture

mod advice;
mod back_then;
pub mod looking;
mod manual;
mod numbers;
mod teaching;
mod ubuntus;

use super::people::{at_a_desk, look_around, Came};
use super::*;
use std::collections::BTreeMap;
use std::time::Instant;
use talkos_core::core::assistant::front::Way;

/// What the free answer of the model is in here, so that only its reading of
/// the sentence takes time.
pub const TALKED: &str = "This is an answer in words.";
/// What it says when it looked at this computer.
pub const LOOKED: &str = "That is how it is here.";
pub const WORKED: &str = "This would be worked out step by step.";

struct Ask {
    kind: &'static str,
    before: Vec<&'static str>,
    said: &'static str,
    wanted: &'static str,
}

fn asks(table: &'static str) -> Vec<Ask> {
    let lines = table
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines
        .map(|line| {
            let mut parts = line.split('\t');
            let mut next = || parts.next().unwrap_or_else(|| panic!("{line}"));
            let (kind, before, said, wanted) = (next(), next(), next(), next());
            Ask {
                kind,
                before: before.split(" || ").filter(|b| *b != "-").collect(),
                said,
                wanted,
            }
        })
        .collect()
}

/// What is said on its own, from all of the tables that are looked at.
pub fn all_of_them() -> Vec<&'static str> {
    let tables = [
        include_str!("../people/asks_hard.tsv"),
        include_str!("../people/asks_real.tsv"),
        include_str!("../people/asks_kinds.tsv"),
    ];
    let all = tables.into_iter().flat_map(asks);
    all.filter(|ask| ask.before.is_empty())
        .map(|ask| ask.said)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Right,
    /// Something happened that nobody asked for. The worst.
    FalseAct,
    /// "Done." and the like, and nothing of what was asked was done.
    FalseDone,
    /// It wanted an answer, and a rule or a refusal took it.
    CutOff,
    /// A question back that nobody needs.
    Asked,
    /// An order that got talk, or "I can't".
    NotDone,
    /// Sent off to be worked out step by step.
    Worked,
}

struct Tried {
    verdict: Verdict,
    seconds: f32,
    text: String,
    ran: Vec<String>,
    /// He asked before he filled a gap.
    asks_first: bool,
}

fn at_the_desk(ask: &Ask, way: Way) -> Setup {
    let mut s = at_a_desk();
    for before in &ask.before {
        // What came before was understood, whoever read it.
        s.assistant.goes_by(Way::Rules);
        s.say(before);
    }
    s.assistant.goes_by(way);
    s.assistant.talks_lean(std::env::var("LEAN").is_ok());
    s
}

/// What comes of a request that works as it stands.
fn what_it_does(ask: &Ask, request: &str) -> (Came, Came) {
    let place = std::env::var("REAL_MODEL").ok();
    std::env::remove_var("REAL_MODEL");
    let mut s = at_the_desk(ask, Way::Rules);
    let from = s.pretended().len();
    let before = look_around(&s, from, None);
    let mut reply = None;
    for one in request.split(" && ") {
        reply = Some(s.say(one));
    }
    let came = look_around(&s, from, reply.as_ref());
    if let Some(place) = place {
        std::env::set_var("REAL_MODEL", place);
    }
    (before, came)
}

fn try_it(ask: &Ask, way: Way) -> Tried {
    let mut s = at_the_desk(ask, way);
    let from = s.pretended().len();
    let before = look_around(&s, from, None);
    WAITED.set(0.0);
    TALKS.set(false);
    FACTS.set(false);
    WORKS.set(false);
    let started = Instant::now();
    let reply = s.say(ask.said);
    let seconds = started.elapsed().as_secs_f32() + WAITED.get();
    let came = look_around(&s, from, Some(&reply));
    drop(s);
    let acted = came.changed_something(&before);
    let low = reply.text.to_lowercase();
    // The first time he asks before he fills a gap, and what counts is what
    // the yes does.
    let offer = reply.choices.first().filter(|_| reply.by_key);
    let offered = offer.map(|offer| what_it_does(ask, &offer.say).1);
    let mut verdict = None;
    for wanted in ask.wanted.split(" | ") {
        let right = if let Some(request) = wanted.strip_prefix("= ") {
            let (_, meant) = what_it_does(ask, request);
            let does = |came: &Came| came.is(&meant, &before) || same_end(came, &meant, &before);
            does(&came) || offered.as_ref().is_some_and(does)
        } else if let Some(pattern) = wanted.strip_prefix("RAN ") {
            let ran = |came: &Came| any_of(pattern, &came.ran.join(" ").to_lowercase());
            ran(&came) || offered.as_ref().is_some_and(ran)
        } else if let Some(pattern) = wanted.strip_prefix("SAYS ") {
            !low.contains(&TALKED.to_lowercase()) && any_of(pattern, &low.replace(',', ""))
        } else {
            match wanted {
                "TALK" => !acted && (TALKS.get() || FACTS.get()),
                // What only looks shows up among what ran.
                "LOOK" => {
                    (&came.settings, &came.files) == (&before.settings, &before.files)
                        && !TALKS.get()
                        && !came.missed
                        && !reply.text.contains(WORKED)
                }
                // Done, or on its way: a question before it, or a job.
                "DO" => {
                    !low.contains(&LOOKED.to_lowercase())
                        && !TALKS.get()
                        && (acted || reply.asks || WORKS.get() || came.ok && !came.missed)
                }
                // One plain word that he can't, and not a list of what he can.
                cant if cant.starts_with("CANT") => {
                    let near = cant.trim_start_matches("CANT").trim();
                    let buttons: Vec<_> =
                        reply.choices.iter().map(|c| c.say.to_lowercase()).collect();
                    !acted
                        && low.contains("can't")
                        && reply.text.lines().count() < 4
                        && !low.contains("i don't know how yet")
                        && (near.is_empty() || any_of(near, &buttons.join(" ")))
                }
                "ASK" => !acted && (reply.asks || reply.text.trim_end().ends_with('?')),
                "NOT" => {
                    let done = ["done", "from now on"].iter().any(|d| low.starts_with(d));
                    !acted && !done && !reply.text.contains(WORKED)
                }
                other => panic!("{other}"),
            }
        };
        if right {
            verdict = Some(Verdict::Right);
            break;
        }
    }
    let talk = ask.wanted.starts_with("TALK") || ask.wanted == "LOOK";
    let verdict = verdict.unwrap_or(if low.contains(&LOOKED.to_lowercase()) {
        Verdict::CutOff
    } else if reply.text.contains(WORKED) {
        Verdict::Worked
    } else if acted {
        Verdict::FalseAct
    } else if low.starts_with("done") {
        Verdict::FalseDone
    } else if reply.asks || low.starts_with("did you mean") || low.trim_end().ends_with('?') {
        Verdict::Asked
    } else if talk {
        Verdict::CutOff
    } else {
        Verdict::NotDone
    });
    Tried {
        verdict,
        seconds,
        asks_first: reply.by_key,
        text: reply.text,
        ran: came.ran,
    }
}

/// The computer is the same afterwards, in whatever order it got there.
fn same_end(came: &Came, meant: &Came, before: &Came) -> bool {
    let sorted = |ran: &[String]| {
        let mut ran = ran.to_vec();
        ran.sort();
        ran
    };
    meant.did_something(before)
        && (&came.settings, &came.files) == (&meant.settings, &meant.files)
        && sorted(&came.ran) == sorted(&meant.ran)
}

thread_local! {
    /// How long answers took that came from the shelf this time.
    static WAITED: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// Whether it went off to do it step by step.
    static WORKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the model was asked for an answer in words.
    static TALKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FACTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn it_works_on_it() {
    WORKS.set(true);
}

/// An answer in words, with something that was looked up for it.
pub fn it_has_facts() {
    FACTS.set(true);
}

pub fn it_talks() {
    TALKS.set(true);
}

/// Whether answers in words are given for real too. They take a while.
pub fn talks_for_real() -> bool {
    std::env::var("TALKS").is_ok()
}

pub fn waited(seconds: f32) {
    WAITED.set(WAITED.get() + seconds);
}

fn any_of(pattern: &str, text: &str) -> bool {
    pattern.split('|').any(|part| match part {
        r"\d" => text.contains(|c: char| c.is_ascii_digit()),
        r"at \d" => text.contains("at "),
        part => text.contains(part),
    })
}

fn way() -> Way {
    match std::env::var("WAY").as_deref() {
        Ok("model") => Way::Model,
        Ok("sure") => Way::Sure,
        _ => Way::Rules,
    }
}

fn score(name: &str, table: &'static str, tell: bool) {
    let part = |key: &str, usual: usize| {
        let set = std::env::var(key).ok();
        set.and_then(|n| n.parse().ok()).unwrap_or(usual)
    };
    let (of, nth) = (part("OF", 1), part("NTH", 0));
    // A file with the few to try again.
    let only = std::env::var("ONLY").ok();
    let only = only.and_then(|file| std::fs::read_to_string(file).ok());
    let only = only.unwrap_or_default();
    let mut kinds: BTreeMap<&str, BTreeMap<Verdict, usize>> = BTreeMap::new();
    let mut all: BTreeMap<Verdict, usize> = BTreeMap::new();
    let mut waits = Vec::new();
    for (_, ask) in asks(table)
        .iter()
        .enumerate()
        .filter(|(at, _)| at % of == nth)
        .filter(|(_, ask)| only.is_empty() || only.lines().any(|line| line == ask.said))
    {
        let tried = try_it(ask, way());
        *kinds
            .entry(ask.kind)
            .or_default()
            .entry(tried.verdict)
            .or_default() += 1;
        *all.entry(tried.verdict).or_default() += 1;
        waits.push(tried.seconds);
        if tell && tried.verdict != Verdict::Right {
            println!(
                "{:?}\t{}\t{}\t[{}]\t=> {}\t{:?}",
                tried.verdict,
                ask.kind,
                ask.said,
                ask.wanted,
                tried
                    .text
                    .replace('\n', " / ")
                    .chars()
                    .take(160)
                    .collect::<String>(),
                tried.ran
            );
        }
        println!("SCORE\t{name}\t{:?}\t{:.2}", tried.verdict, tried.seconds);
        if tried.asks_first {
            println!("FIRST\t{name}\t{:?}\t{}", tried.verdict, ask.kind);
        }
    }
    waits.sort_by(f32::total_cmp);
    if tell {
        for (kind, counts) in &kinds {
            println!("{kind}: {counts:?}");
        }
    }
    let middle = waits.get(waits.len() / 2).copied().unwrap_or_default();
    let last = waits.last().copied().unwrap_or_default();
    println!(
        "{name} {:?}: {all:?}, middle {middle:.1} s, slowest {last:.1} s",
        way()
    );
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_that_are_hard() {
    score("hard", include_str!("../people/asks_hard.tsv"), true);
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_of_real_people() {
    score("real", include_str!("../people/asks_real.tsv"), true);
}

/// What goes on from the line before. TALKS=1 for real answers.
#[test]
#[ignore = "takes a model and an hour"]
fn asks_that_go_on() {
    score("follow", include_str!("../people/asks_follow.tsv"), true);
}

/// The same topic, and another kind of ask about it each time.
#[test]
#[ignore = "takes a model and an hour"]
fn asks_of_each_kind() {
    score("kinds", include_str!("../people/asks_kinds.tsv"), true);
}

/// A goal and a worry in one breath.
#[test]
#[ignore = "takes a model and an hour"]
fn asks_for_help() {
    score("help", include_str!("../people/asks_help.tsv"), true);
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_for_help_and_nobody_has_seen() {
    let unseen = include_str!("../people/asks_help_unseen.tsv");
    score("help unseen", unseen, false);
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_nobody_has_seen() {
    score(
        "unseen",
        include_str!("../people/asks_real_unseen.tsv"),
        false,
    );
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_that_go_on_and_nobody_has_seen() {
    score(
        "follow unseen",
        include_str!("../people/asks_follow_unseen.tsv"),
        false,
    );
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_of_each_kind_nobody_has_seen() {
    score(
        "kinds unseen",
        include_str!("../people/asks_kinds_unseen.tsv"),
        false,
    );
}

/// What he can't do, and what only sounds like it.
#[test]
#[ignore = "takes a model and an hour"]
fn asks_for_what_he_cannot_do() {
    score("cannot", include_str!("../people/asks_cannot.tsv"), true);
}

#[test]
#[ignore = "takes a model and an hour"]
fn asks_for_what_he_cannot_do_and_nobody_has_seen() {
    score(
        "cannot unseen",
        include_str!("../people/asks_cannot_unseen.tsv"),
        false,
    );
}

/// Each request in the last column has to work as it stands.
#[test]
fn what_the_asks_are_compared_with_works() {
    let mut broken = Vec::new();
    let hard = asks(include_str!("../people/asks_hard.tsv"));
    let on = asks(include_str!("../people/asks_follow.tsv"));
    for ask in hard.into_iter().chain(on) {
        for wanted in ask.wanted.split(" | ") {
            let Some(request) = wanted.strip_prefix("= ") else {
                continue;
            };
            let (before, came) = what_it_does(&ask, request);
            if came.missed || !(came.did_something(&before) || came.ok || came.asks) {
                broken.push(format!("{request}: {}", came.text));
            }
        }
    }
    broken.sort();
    broken.dedup();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// What was said before each of them, for trying out other instructions.
#[test]
#[ignore = "writes a list to work with"]
fn what_came_before_each_ask() {
    let sets = [
        ("hard", include_str!("../people/asks_hard.tsv")),
        ("real", include_str!("../people/asks_real.tsv")),
        ("follow", include_str!("../people/asks_follow.tsv")),
        ("kinds", include_str!("../people/asks_kinds.tsv")),
        ("cannot", include_str!("../people/asks_cannot.tsv")),
    ];
    for (set, table) in sets {
        for ask in asks(table) {
            let mut before = Vec::new();
            if !ask.before.is_empty() {
                let mut s = at_a_desk();
                for one in &ask.before {
                    before.push((*one, s.say(one).text));
                }
            }
            let line = serde_json::json!({
                "set": set, "kind": ask.kind, "said": ask.said, "wanted": ask.wanted,
                "before": before,
            });
            println!("ASK {line}");
        }
    }
}
