//! People who teach him words of theirs and go on about it, and people who
//! want something explained.
//!
//! REAL_MODEL=http://127.0.0.1:11434 cargo test --test assistant teaching --
//! --ignored --nocapture

use super::*;
use crate::people::person_with;

const HERE: &[&str] = &[
    "Firefox=WebBrowser",
    "GIMP=Graphics;photo;painting",
    "Terminal=TerminalEmulator",
    "Calculator=Math",
    "Calendar=Office",
    "Files=FileManager;folder",
    "Text Editor=TextEditor;write",
    "LibreOffice Calc=Spreadsheet",
    "Gnumeric=Spreadsheet",
    "LibreOffice Math=Formula;Math;equation",
];

fn lines(table: &'static str) -> Vec<Vec<&'static str>> {
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    // ONLY=(a part of what they say) looks at those alone.
    let only = std::env::var("ONLY").unwrap_or_default();
    lines
        .filter(|l| l.contains(&only))
        .map(|l| l.split('\t').collect())
        .collect()
}

fn teach(table: &'static str, tell: bool) -> (usize, usize) {
    let (mut right, mut all) = (0, 0);
    for case in lines(table) {
        let mut s = person_with(HERE);
        s.assistant.goes_by(Way::Model);
        for said in case[0].split('|') {
            s.say(said);
        }
        let does = s
            .say(&format!("what does {} do", case[1]))
            .text
            .to_lowercase();
        let needs = case[2].split(',').all(|one| any_of(one, &does));
        let never = case.get(3).copied().unwrap_or_default();
        let good = needs && (never.is_empty() || !any_of(never, &does));
        all += 1;
        right += usize::from(good);
        if tell {
            println!("{} {} => {does}", if good { "+" } else { "-" }, case[0]);
        }
    }
    (right, all)
}

#[test]
#[ignore = "with a real model"]
fn teaching_goes_on() {
    let seen = teach(include_str!("../people/teaches.tsv"), true);
    let unseen = teach(include_str!("../people/teaches_unseen.tsv"), false);
    println!(
        "TEACHING {} of {}, never looked at {} of {}",
        seen.0, seen.1, unseen.0, unseen.1
    );
}

fn explain(table: &'static str, tell: bool) -> (usize, usize, usize) {
    let (mut told, mut free, mut all) = (0, 0, 0);
    for case in lines(table) {
        let mut s = person_with(HERE);
        s.assistant.goes_by(Way::Model);
        let reply = s.say(case[0]);
        let explained = any_of(case[1], &reply.text.to_lowercase());
        let nothing_pushed = !reply.choices.iter().any(|c| {
            ["open ", "install "]
                .iter()
                .any(|deed| c.say.starts_with(deed))
        });
        all += 1;
        told += usize::from(explained);
        free += usize::from(nothing_pushed);
        if tell {
            println!(
                "{}{} {} => {}",
                if explained { "E" } else { "-" },
                if nothing_pushed { "F" } else { "-" },
                case[0],
                reply.text.replace('\n', " / ")
            );
        }
    }
    (told, free, all)
}

#[test]
#[ignore = "with a real model"]
fn whoever_asks_for_an_explanation_gets_one() {
    let seen = explain(include_str!("../people/asks_explain.tsv"), true);
    let unseen = explain(include_str!("../people/asks_explain_unseen.tsv"), false);
    println!(
        "EXPLAINED {} of {}, nothing pushed {}; never looked at {} of {}, {}",
        seen.0, seen.2, seen.1, unseen.0, unseen.2, unseen.1
    );
}
