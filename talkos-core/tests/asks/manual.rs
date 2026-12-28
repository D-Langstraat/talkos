//! What stands in Ubuntu's own help: whether the right page is found, and
//! whether the answer comes from it.
//!
//! SHARE=/usr/share REAL_MODEL=http://127.0.0.1:11434 WAY=model TALKS=1 cargo
//! test --test assistant asks_that_the_help -- --ignored --nocapture

use super::*;
use talkos_core::core::manual::{self, Shelf};

#[test]
#[ignore = "with a real model and the real pages"]
fn asks_that_the_help_answers() {
    let share = std::path::PathBuf::from(std::env::var("SHARE").unwrap());
    // Another file, to see what comes of lines that no page is about.
    let other = std::env::var("TABLE").ok();
    let other = other.map(|file| std::fs::read_to_string(file).unwrap());
    let table = other.unwrap_or(include_str!("../people/asks_manual.tsv").to_string());
    let embedder = crate::people::embedder();
    let index = std::env::temp_dir().join("talkos-help.db");
    let folders = manual::folders(&share, std::path::Path::new("/nowhere"));
    let mut shelf = Shelf::open(&index).unwrap();
    shelf.update(&folders, &|| true).unwrap();
    if let Some(model) = embedder
        .as_deref()
        .filter(|_| std::env::var("LEARN").is_ok())
    {
        while shelf.learn(model, 32).unwrap() > 0 {}
    }
    let (mut first, mut among, mut said, mut all) = (0, 0, 0, 0);
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let (ask, pages) = line.split_once('\t').unwrap();
        let wanted: Vec<&str> = pages.split(' ').collect();
        let found: Vec<(String, bool)> = shelf
            .ask(ask, embedder.as_deref(), 3)
            .iter()
            .map(|f| (f.path.file_stem().unwrap().to_string_lossy().into(), f.fits))
            .collect();
        let right = |(name, fits): &(String, bool)| *fits && wanted.contains(&name.as_str());
        all += 1;
        first += usize::from(found.first().is_some_and(right));
        among += usize::from(found.iter().any(right));
        let mut answer = shelf
            .ask(ask, embedder.as_deref(), 1)
            .first()
            .map_or(String::new(), |f| format!("{:.2}", f.alike));
        if std::env::var("ANSWERS").is_ok() {
            let mut s = at_a_desk();
            s.assistant.goes_by(way());
            let reply = s.say(ask);
            let opened = reply.choices.iter().find(|c| c.say.contains("help:"));
            let from = opened.map(|c| c.say.rsplit('/').next().unwrap().to_string());
            let good = from.as_deref().is_some_and(|from| wanted.contains(&from));
            said += usize::from(good);
            let text = reply.text.replace('\n', " / ");
            let text: String = text.chars().take(150).collect();
            answer = format!("{good}\t{}\t{text}", from.unwrap_or("-".into()));
        }
        println!("PAGE\t{ask}\t{found:?}\t{answer}");
    }
    println!("COUNTS first {first}, among {among}, answered {said}, of {all}");
}
