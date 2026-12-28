//! `talkos delete chats web-lookups`: boxes of what is kept go for good.
//!
//! It is a command, so that everybody can see what happens, and it does the
//! deleting itself, as the person and never as root. Before that it asks for
//! their password, every time: what sudo remembers doesn't count, and neither
//! does a yes that was given once. Paco can write the line down and open the
//! page, and that is as far as he gets.

use std::io::Write;
use std::process::{Command, Stdio};
use talkos_core::core::assistant::your_boxes::EVERYTHING;
use talkos_core::core::boxes::{self, Kind};
use talkos_core::core::keys;
use talkos_core::t;


/// "talkos delete notes.txt" is something to say to Paco, and this isn't.
pub fn means_the_boxes(words: &[&str]) -> bool {
    !words.is_empty()
        && words
            .iter()
            .all(|word| *word == EVERYTHING || boxes::called(word).is_some())
}

pub(crate) fn picked(words: &[&str]) -> Vec<Kind> {
    let all = boxes::ALL.iter();
    all.filter(|bin| words.contains(&EVERYTHING) || words.contains(&bin.word))
        .map(|bin| bin.kind)
        .collect()
}

pub fn run(words: &[&str]) -> Result<(), String> {
    let kinds = picked(words);
    let before: Vec<(Kind, boxes::Inside)> = kinds
        .iter()
        .map(|kind| boxes::inside(*kind).map(|inside| (*kind, inside)))
        .collect::<Result<_, _>>()?;
    let names: Vec<&str> = kinds.iter().map(|kind| boxes::of(*kind).name()).collect();
    println!(
        "{}",
        t!(
            "deleting.these_go",
            count = kinds.len(),
            names = names.join(", ")
        )
    );
    println!("{}", t!("deleting.no_undo"));
    if !it_is_them() {
        return Err(t!("deleting.nothing_gone").into());
    }
    let gone = boxes::empty(&kinds);
    // The service holds them in mind, and starts over when it sees this.
    boxes::say_that_they_went(&kinds);
    // Looked at, and not taken for granted.
    println!("{}", t!("deleting.gone"));
    let mut left = Vec::new();
    for (kind, was) in &before {
        let name = boxes::of(*kind).name();
        let now = boxes::inside(*kind)?;
        match now.is_empty() {
            true if was.is_empty() => println!("  {}", t!("deleting.was_empty", name = name)),
            true => println!("  {}", t!("deleting.is_gone", name = name)),
            false => {
                left.push(name);
                println!("  {}", t!("deleting.still_there", name = name));
            }
        }
    }
    // One that somebody set for their whole session isn't ours to take.
    if kinds.contains(&Kind::CloudKey) && keys::cloud_key().is_some() {
        println!("{}", t!("engine.the_key_is_set_outside"));
    }
    let others = boxes::ALL.len() - kinds.len();
    if others > 0 {
        println!("{}", t!("deleting.others", count = others));
    }
    gone.map_err(|why| t!("deleting.not_all", why = why))?;
    match left.is_empty() {
        true => Ok(()),
        false => Err(t!("deleting.not_all", why = left.join(", "))),
    }
}

/// Whether whoever sits here types their password right now.
pub fn it_is_them() -> bool {
    let _ = std::io::stdout().flush();
    // By their full names, and with nothing that whoever started this set: a
    // "sudo" of somebody's own would say yes to everything.
    let known = |program: &str, words: &[&str]| {
        let mut command = Command::new(program);
        command.args(words).env_clear();
        command.env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
        for name in ["TERM", "LANG", "LC_ALL"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
    };
    let sudo = |words: &[&str]| known("/usr/bin/sudo", words);
    // With "-k" what was typed before doesn't count for this one.
    let asks_nobody = sudo(&["-k", "-n", "-v"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    let asks = asks_nobody.is_ok_and(|out| {
        !out.status.success() && !String::from_utf8_lossy(&out.stderr).contains("may not run")
    });
    let prompt = t!("deleting.password");
    let asked = match asks {
        true => sudo(&["-k", "-v", "-p", prompt]).status(),
        // Where sudo wants no password, or isn't for them, their own does.
        false => {
            println!("{prompt}");
            let me = known("/usr/bin/id", &["-un"]).output().ok();
            let me = me.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
            let me = me.unwrap_or_default();
            known("/usr/bin/su", &[&me, "-c", "true"]).status()
        }
    };
    asked.is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_boxes_are_meant() {
        assert!(means_the_boxes(&["chats"]));
        assert!(means_the_boxes(&["chats", "web-lookups"]));
        assert!(means_the_boxes(&[EVERYTHING]));
        assert!(!means_the_boxes(&[]));
        assert!(!means_the_boxes(&["notes.txt"]));
        assert!(!means_the_boxes(&["chats", "with", "sam"]));
        assert_eq!(picked(&[EVERYTHING]).len(), 10);
        assert_eq!(
            picked(&["cloud-key", "chats"]),
            [Kind::Chats, Kind::CloudKey]
        );
    }
}
