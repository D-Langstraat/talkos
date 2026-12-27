//! Advice that fits the computer it is given on, and sums inside of
//! sentences. Both need something looked up first.
//!
//! REAL_MODEL=http://127.0.0.1:11434 WAY=model PROGRAMS=(a list like that of
//! `apt-cache search .`) cargo test --test assistant advice -- --ignored --nocapture

use super::*;
use crate::people::person_with;

const COMPUTERS: &[(&str, &[&str])] = &[
    (
        "coder",
        &[
            "Visual Studio Code=Development",
            "GIMP=Graphics",
            "VLC media player=Video",
            "Thunderbird=Email",
            "Firefox=WebBrowser",
            "Terminal=TerminalEmulator",
            "Files=FileManager",
            "Disk Usage Analyzer=System",
        ],
    ),
    (
        "plain",
        &[
            "Firefox=WebBrowser",
            "LibreOffice Writer=WordProcessor",
            "LibreOffice Calc=Spreadsheet",
            "Files=FileManager",
            "Text Editor=TextEditor",
            "Document Viewer=Viewer",
            "Document Scanner=Scanning",
            "Thunderbird=Email",
        ],
    ),
    (
        "maker",
        &[
            "Blender=3DGraphics",
            "Inkscape=Graphics",
            "Audacity=Audio",
            "Kdenlive=Video",
            "Steam=Game",
            "Firefox=WebBrowser",
            "Files=FileManager",
        ],
    ),
];

struct Told {
    text: String,
    buttons: Vec<String>,
    seconds: f32,
}

fn told(apps: &[&'static str], said: &str) -> Told {
    let mut s = person_with(apps);
    s.assistant.goes_by(Way::Model);
    WAITED.set(0.0);
    let started = Instant::now();
    let reply = s.say(said);
    Told {
        text: reply.text,
        buttons: reply.choices.into_iter().map(|c| c.say).collect(),
        seconds: started.elapsed().as_secs_f32() + WAITED.get(),
    }
}

fn middle(mut seconds: Vec<f32>) -> f32 {
    seconds.sort_by(f32::total_cmp);
    seconds[seconds.len() / 2]
}

/// What somebody could take for the name of a program in what he says: the
/// packages that he offers to install.
fn installs(told: &Told) -> Vec<&str> {
    let all = told.buttons.iter();
    all.filter_map(|say| say.strip_prefix("install ")).collect()
}

#[test]
#[ignore = "with a real model"]
fn advice_fits_the_computer() {
    let list = std::env::var("PROGRAMS").expect("a list of programs that can be had");
    let list = std::fs::read_to_string(list).unwrap();
    let there = |name: &str| list.lines().any(|l| l.split(' ').next() == Some(name));
    let (mut fits, mut true_, mut does, mut all) = (0, 0, 0, 0);
    let mut seconds = Vec::new();
    let lines = include_str!("../people/asks_advice.tsv").lines();
    for line in lines.filter(|l| !l.starts_with('#')) {
        let cells: Vec<_> = line.split('\t').collect();
        let apps = COMPUTERS
            .iter()
            .find(|(name, _)| *name == cells[0])
            .unwrap()
            .1;
        let told = told(apps, cells[1]);
        all += 1;
        let low = told.text.to_lowercase();
        let good = any_of(cells[2], &low);
        let real = installs(&told).iter().all(|name| there(name)) && !low.contains("windows");
        let can = !told.buttons.is_empty();
        fits += usize::from(good);
        true_ += usize::from(real);
        does += usize::from(can);
        seconds.push(told.seconds);
        println!(
            "{}{}{} {:.1}s {}: {} => {} {:?}",
            if good { "F" } else { "-" },
            if real { "T" } else { "-" },
            if can { "D" } else { "-" },
            told.seconds,
            cells[0],
            cells[1],
            told.text.replace('\n', " / "),
            told.buttons
        );
    }
    println!(
        "ADVICE of {all}: fits {fits}, true {true_}, with a button {does}, {:.1} s in the middle",
        middle(seconds)
    );
}

#[test]
#[ignore = "with a real model"]
fn sums_in_sentences_are_worked_out() {
    let (mut right, mut all) = (0, 0);
    let mut seconds = Vec::new();
    let lines = include_str!("../people/asks_sums.tsv").lines();
    for line in lines.filter(|l| !l.starts_with('#')) {
        let (said, figure) = line.split_once('\t').unwrap();
        let told = told(COMPUTERS[1].1, said);
        let good = any_of(figure, &told.text.to_lowercase());
        all += 1;
        right += usize::from(good);
        seconds.push(told.seconds);
        let mark = if good { "+" } else { "-" };
        println!(
            "{mark} {:.1}s {said} [{figure}] => {}",
            told.seconds,
            told.text.replace('\n', " / ")
        );
    }
    println!(
        "SUMS {right} of {all}, {:.1} s in the middle",
        middle(seconds)
    );
}
