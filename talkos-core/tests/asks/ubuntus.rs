//! What of Ubuntu's own Settings can be asked for. One line for each row in
//! there, with one plain way to ask.
//!
//! TABLE=/tmp/us.tsv REAL_MODEL=http://127.0.0.1:11434 cargo test --test
//! assistant ubuntus_settings -- --ignored --nocapture

use super::*;

/// What came of it, for whoever wanted that setting.
fn verdict(reply: &Reply, came: &Came, before: &Came) -> &'static str {
    let ran = came.ran.join(" ");
    let low = reply.text.to_lowercase();
    if ran.contains("gnome-control-center") {
        "PAGE"
    } else if TALKS.get() {
        "TALK"
    } else if reply.text.contains(WORKED) {
        "WORKED"
    } else if reply.asks {
        "ASKS"
    } else if came.changed_something(before) {
        "DONE"
    } else if low.contains("can't") || came.missed {
        "CANT"
    } else {
        "SAYS"
    }
}

#[test]
#[ignore = "with a real model"]
fn ubuntus_settings() {
    let table = std::fs::read_to_string(std::env::var("TABLE").unwrap()).unwrap();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let (row, said) = line.split_once('\t').unwrap();
        let mut s = at_a_desk();
        s.assistant.goes_by(way());
        let from = s.pretended().len();
        let before = look_around(&s, from, None);
        TALKS.set(false);
        WORKS.set(false);
        let reply = s.say(said);
        let came = look_around(&s, from, Some(&reply));
        let is = verdict(&reply, &came, &before);
        *counts.entry(is).or_default() += 1;
        let first = reply.text.lines().next().unwrap_or_default();
        println!("{is}\t{row}\t{said}\t{first}\t{}", came.ran.join(" ; "));
    }
    println!("COUNTS {counts:?}");
}
