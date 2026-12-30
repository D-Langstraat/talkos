//! The result: one plain file on the desktop, to read or to hand to someone
//! who judges it.

use super::kept::{Begun, Kept, Turn, Which, Who};
use super::models::in_dollars;
use super::questions::{self, Item, Verdict};
use crate::core::text::shorten;
use crate::t;
use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};

/// Of what would have run, so many are shown, and so many letters of each.
const COMMANDS: usize = 6;
const LETTERS: usize = 300;

/// A name that no file there has yet, so that a result from before stays.
pub(super) fn place_in(folder: &Path, which: Which, at: DateTime<Local>) -> PathBuf {
    let date = at.format("%Y-%m-%d").to_string();
    let name = match which {
        Which::Here => t!("self_test.file", date = date),
        Which::Cloud => t!("self_test.file_cloud", date = date),
        Which::WebHere => t!("self_test.file_web", date = date),
        Which::WebCloud => t!("self_test.file_web_cloud", date = date),
    };
    let numbered = |nth: usize| match nth {
        1 => folder.join([&name, ".txt"].concat()),
        nth => folder.join(format!("{name} ({nth}).txt")),
    };
    let free = (1..100).map(numbered).find(|path| !path.exists());
    free.unwrap_or_else(|| numbered(100))
}

/// Written beside it first, so that whoever has it open never sees half.
pub(super) fn write(kept: &Kept) -> Result<(), String> {
    let path = &kept.begun.report;
    let new = path.with_extension("new");
    let text = match kept.begun.which.is_web() {
        true => of_the_web(kept),
        false => written(kept, questions::all()),
    };
    std::fs::write(&new, text)
        .and_then(|()| std::fs::rename(&new, path))
        .map_err(|e| t!("self_test.cant_write", path = path.display(), e = e))
}

fn written(kept: &Kept, questions: &[Item]) -> String {
    let mut done: Vec<(&Item, &[Turn], &[Turn])> = Vec::new();
    for nth in questions::order(kept.begun.which) {
        let both = (kept.of(nth, Who::Bare), kept.of(nth, Who::Paco));
        if let (Some(item), (Some(bare), Some(paco))) = (questions.get(nth), both) {
            done.push((item, &bare.turns, &paco.turns));
        }
    }
    let mut parts = vec![top(kept, &done)];
    let count = done.len();
    for (nth, (item, bare, paco)) in done.iter().enumerate() {
        parts.push(t!("self_test.item", nth = nth + 1, count = count));
        for (at, said) in item.iter().enumerate() {
            parts.push(one_turn(said, bare.get(at), paco.get(at)));
        }
    }
    parts.join("\n\n") + "\n"
}

fn top(kept: &Kept, done: &[(&Item, &[Turn], &[Turn])]) -> String {
    let Begun {
        which,
        model,
        at,
        items,
        ..
    } = &kept.begun;
    let bare: Vec<&Turn> = done.iter().flat_map(|(_, bare, _)| *bare).collect();
    let paco: Vec<&Turn> = done.iter().flat_map(|(_, _, paco)| *paco).collect();
    let mut lines = vec![
        t!("self_test.title", date = at.format("%B %-d, %Y")),
        String::new(),
        t!(
            "self_test.what_it_is",
            count = done.len(),
            turns = paco.len(),
            model = model
        ),
    ];
    if done.len() < *items {
        lines.push(t!("self_test.only_a_part", done = done.len(), all = items));
    }
    if let Some(why) = &kept.ended {
        lines.push(t!("self_test.it_ended", why = why));
    }
    lines.push(t!(
        "self_test.times",
        bare = seconds(average(&bare)),
        paco = seconds(average(&paco))
    ));
    if which.is_cloud() {
        lines.push(t!("self_test.it_cost", dollars = in_dollars(kept.spent)));
    }
    let more = [
        String::new(),
        t!("self_test.not_graded").to_string(),
        t!("self_test.nothing_ran").to_string(),
        t!("self_test.nothing_personal").to_string(),
    ];
    lines.extend(more);
    lines.join("\n")
}

/// A list to look through: what was asked, what each of them said, where it is
/// from, how long it took, and whether it's right.
fn of_the_web(kept: &Kept) -> String {
    let which = kept.begun.which;
    let mut lines = Vec::new();
    // Right, wrong, and to look up, for each of them.
    let mut count = [[0usize; 3]; 2];
    let mut turns: [Vec<&Turn>; 2] = [Vec::new(), Vec::new()];
    let mut done = 0;
    for nth in questions::order(which) {
        let Some((item, known)) = questions::of_the_web().get(nth) else {
            continue;
        };
        let both = [Who::Bare, Who::Paco].map(|who| kept.of(nth, who)?.turns.first());
        let [Some(bare), Some(paco)] = both else {
            continue;
        };
        done += 1;
        lines.push(format!("{done}. \"{}\"", item[0]));
        for (side, turn) in [bare, paco].into_iter().enumerate() {
            let verdict = known.judge(&turn.answer, kept.begun.at.date_naive());
            count[side][verdict as usize] += 1;
            turns[side].push(turn);
            let verdict = match verdict {
                Verdict::Right => t!("self_test.right"),
                Verdict::Wrong => t!("self_test.wrong"),
                Verdict::LookYourself => t!("self_test.look_yourself"),
            };
            let says = turn.answer.split_whitespace().collect::<Vec<_>>().join(" ");
            let from = match turn.from.is_empty() {
                true => t!("self_test.from_nowhere").to_string(),
                false => turn.from.join(", "),
            };
            lines.push(t!(
                "self_test.web_line",
                who = match side {
                    0 => t!("self_test.bare_one"),
                    _ => "Paco",
                },
                verdict = verdict,
                time = seconds(turn.ms),
                says = shorten(&says, 400),
                from = from
            ));
        }
        let source = known.source;
        lines.push(t!(
            "self_test.should_say",
            says = known.in_words(),
            source = source
        ));
        lines.push(String::new());
    }
    let mut top = vec![
        t!(
            "self_test.web_title",
            date = kept.begun.at.format("%B %-d, %Y")
        ),
        String::new(),
        t!(
            "self_test.web_what_it_is",
            count = done,
            model = kept.begun.model
        ),
    ];
    for (side, name) in [t!("self_test.bare_one"), "Paco"].into_iter().enumerate() {
        let [right, wrong, look] = count[side];
        let time = seconds(average(&turns[side]));
        top.push(t!(
            "self_test.web_score",
            name = name,
            right = right,
            wrong = wrong,
            look = look,
            time = time
        ));
    }
    if done < kept.begun.items {
        top.push(t!(
            "self_test.only_a_part",
            done = done,
            all = kept.begun.items
        ));
    }
    if let Some(why) = &kept.ended {
        top.push(t!("self_test.it_ended", why = why));
    }
    if which.is_cloud() {
        top.push(t!("self_test.it_cost", dollars = in_dollars(kept.spent)));
    }
    top.push(t!("self_test.judged_by_words").to_string());
    top.push(String::new());
    top.extend(lines);
    top.join("\n") + "\n"
}

fn one_turn(said: &str, bare: Option<&Turn>, paco: Option<&Turn>) -> String {
    let mut parts = vec![[t!("self_test.asked"), "\n", said].concat()];
    if let Some(bare) = bare {
        let head = t!("self_test.bare", time = seconds(bare.ms));
        parts.push([&head, "\n", &bare.answer].concat());
    }
    if let Some(paco) = paco {
        let head = t!("self_test.paco", time = seconds(paco.ms));
        parts.push([&head, "\n", &paco.answer].concat());
        parts.push(behind(paco));
    }
    parts.join("\n\n")
}

/// What stood behind an answer of Paco's, a line for each thing.
fn behind(paco: &Turn) -> String {
    let mut lines = Vec::new();
    if !paco.buttons.is_empty() {
        lines.push(t!("self_test.buttons", all = paco.buttons.join(" | ")));
    }
    match paco.sent.is_empty() {
        true => lines.push(t!("self_test.no_model").to_string()),
        false => lines.extend(paco.sent.iter().enumerate().map(|(nth, sent)| {
            t!(
                "self_test.sent",
                nth = nth + 1,
                letters = sent.system,
                messages = sent.messages,
                tools = sent.tools
            )
        })),
    }
    if !paco.ran.is_empty() {
        lines.push(t!("self_test.would_run", all = commands(&paco.ran)));
    }
    if !paco.looked.is_empty() {
        lines.push(t!("self_test.would_look", all = commands(&paco.looked)));
    }
    lines.join("\n")
}

fn commands(all: &[String]) -> String {
    let mut each: Vec<String> = Vec::new();
    for command in all {
        let one = command.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = ["\n  ", &shorten(&one, LETTERS)].concat();
        if !each.contains(&line) {
            each.push(line);
        }
    }
    let more = each.len().saturating_sub(COMMANDS);
    each.truncate(COMMANDS);
    if more > 0 {
        each.push(["\n  ", &t!("self_test.and_more", more = more)].concat());
    }
    each.concat()
}

fn average(turns: &[&Turn]) -> u64 {
    let all: u64 = turns.iter().map(|turn| turn.ms).sum();
    all.checked_div(turns.len() as u64).unwrap_or(0)
}

fn seconds(ms: u64) -> String {
    format!("{:.1}", ms as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::super::kept::tests::{begun, half};
    use super::super::kept::{Half, Line, Place, Sent};
    use super::*;

    #[test]
    fn it_has_both_answers_and_what_stood_behind_them() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place(dir.path().into());
        let mut kept = place.begin(begun(3)).unwrap();
        let order = questions::order(Which::Here);
        kept.note(half(order[0], Who::Bare, "from the bare one"))
            .unwrap();
        let turn = Turn {
            answer: "from him".into(),
            ms: 4_000,
            buttons: vec!["Yes".into(), "No".into()],
            sent: vec![Sent {
                system: 1234,
                messages: 1,
                tools: 0,
            }],
            ran: vec!["ls\n  -la".into(), "ls -la".into()],
            looked: (0..9).map(|n| format!("look {n}")).collect(),
            from: Vec::new(),
        };
        kept.note(Line::Half(Half {
            nth: order[0],
            who: Who::Paco,
            turns: vec![turn],
        }))
        .unwrap();
        // One without the other can't be compared.
        kept.note(half(order[1], Who::Bare, "alone")).unwrap();
        let text = written(&kept, questions::all());
        println!("{text}");
        for part in [
            questions::all()[order[0]][0],
            "from the bare one",
            "from him",
            "Yes | No",
            "1234",
            "ls -la",
            "2.0",
            "4.0",
            "1 of 3",
        ] {
            assert!(text.contains(part), "{part} isn't in:\n{text}");
        }
        assert_eq!(text.matches("ls -la").count(), 1);
        assert!(!text.contains("alone\n") && !text.contains("look 7"));
    }

    #[test]
    fn a_test_of_the_web_is_a_list_with_a_score() {
        let dir = tempfile::tempdir().unwrap();
        let place = Place(dir.path().into());
        let count = questions::of_the_web().len();
        let mut kept = place
            .begin(Begun {
                which: Which::WebHere,
                ..begun(count)
            })
            .unwrap();
        let says = |answer: &str, from: &[&str]| Turn {
            answer: answer.into(),
            ms: 2_000,
            from: from.iter().map(ToString::to_string).collect(),
            ..Turn::default()
        };
        // The first is the one about beer, which doesn't change for a while.
        for (who, turn) in [
            (Who::Bare, says("California does.", &[])),
            (Who::Paco, says("Colorado,\nin 2024.", &["example.org"])),
        ] {
            let turns = vec![turn];
            kept.note(Line::Half(Half { nth: 0, who, turns })).unwrap();
        }
        kept.begun.at = "2026-12-30T12:00:00Z"
            .parse::<DateTime<chrono::Utc>>()
            .unwrap()
            .into();
        let text = of_the_web(&kept);
        println!("{text}");
        for part in [
            "WRONG | 2.0 s | California does. | no source",
            "right | 2.0 s | Colorado, in 2024. | example.org",
            "Paco: 1 right, 0 wrong",
            &format!("1 of {count}"),
        ] {
            assert!(text.contains(part), "{part} isn't in:\n{text}");
        }
    }

    #[test]
    fn a_result_from_before_stays() {
        let dir = tempfile::tempdir().unwrap();
        let first = place_in(dir.path(), Which::Here, Local::now());
        std::fs::write(&first, "").unwrap();
        let second = place_in(dir.path(), Which::Here, Local::now());
        assert_ne!(first, second);
        assert_ne!(first, place_in(dir.path(), Which::Cloud, Local::now()));
    }
}
