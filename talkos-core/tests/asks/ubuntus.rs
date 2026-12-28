//! What of Ubuntu's own Settings can be asked for. One line for each row in
//! there, with one plain way to ask.
//!
//! TABLE=/tmp/us.tsv REAL_MODEL=http://127.0.0.1:11434 cargo test --test
//! assistant ubuntus_settings -- --ignored --nocapture

use super::*;
use talkos_core::core::desktop::preferences;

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

/// Each setting as it is on a new Ubuntu 26.04, read from its own files.
fn usual() -> BTreeMap<String, String> {
    let table = include_str!("../people/settings_usual.tsv");
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    lines
        .map(|line| {
            let (key, value) = line.rsplit_once('\t').unwrap();
            (key.replace('\t', " "), value.to_string())
        })
        .collect()
}

fn as_on_a_new_ubuntu(s: &Setup) {
    let mut there = s.runner.settings.lock().unwrap();
    for (key, value) in usual() {
        there.entry(key).or_insert(value);
    }
}

/// A place that Ubuntu doesn't have can't be changed.
#[test]
fn every_setting_is_there_on_ubuntu() {
    let usual = usual();
    for (schema, key, _) in preferences::every_place() {
        let place = format!("{schema} {key}");
        let mine = schema.starts_with("org.talkos.");
        assert!(mine || usual.contains_key(&place), "{place}");
    }
}

/// What is picked from the list goes on as a sentence, and no other rule may
/// take that for something of its own.
#[test]
fn every_choice_does_what_it_says() {
    let mut wrong = Vec::new();
    let mut s = at_a_desk();
    as_on_a_new_ubuntu(&s);
    let names: Vec<&str> = preferences::tellings().map(|(name, _)| name).collect();
    let mut last = "";
    for name in names {
        if std::mem::replace(&mut last, name) == name {
            continue;
        }
        for choice in preferences::choices(name, "", "") {
            let wanted = preferences::set_to(name, &choice);
            let Some(request) = preferences::picked(name, &choice) else {
                continue;
            };
            if wanted.is_empty() || name == "screen timeout" {
                continue;
            }
            // From another value, so that it is a change.
            for (schema, key, _) in &wanted {
                let mut there = s.runner.settings.lock().unwrap();
                there.insert(format!("{schema} {key}"), "'other'".into());
            }
            let reply = s.say(&request);
            let there = s.runner.settings.lock().unwrap().clone();
            let is_so = wanted
                .iter()
                .any(|(schema, key, value)| there.get(&format!("{schema} {key}")) == Some(value));
            if !is_so {
                wrong.push(format!("{request}: {}", reply.text));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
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
        // Ubuntu has all of them.
        as_on_a_new_ubuntu(&s);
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
        if std::env::var("HOW").is_ok() {
            let logs = talkos_core::core::stores::at("logs");
            for line in everything_written(&logs).lines() {
                println!("  {line}");
            }
        }
    }
    println!("COUNTS {counts:?}");
}

/// Somebody who doesn't know the name of a setting, and only says what is
/// wrong with it. A setting is offered or changed, and it is the right way.
#[test]
#[ignore = "with a real model"]
fn settings_by_what_bothers_them() {
    let table = include_str!("../people/settings_loose.tsv");
    let part = |key: &str, usual: usize| {
        let set = std::env::var(key).ok();
        set.and_then(|n| n.parse().ok()).unwrap_or(usual)
    };
    let (of, nth) = (part("OF", 1), part("NTH", 0));
    let (mut right, mut wrong_act, mut all) = (0, 0, 0);
    let lines = table.lines().filter(|l| !l.starts_with('#'));
    for line in lines.skip(nth).step_by(of) {
        let (wanted, said) = line.split_once('\t').unwrap();
        let wanted: Vec<(&str, &str)> = wanted
            .split(" | ")
            .map(|one| one.split_once(" = ").unwrap())
            .collect();
        let mut s = at_a_desk();
        s.assistant.goes_by(way());
        as_on_a_new_ubuntu(&s);
        for (name, to) in &wanted {
            let other = match *to {
                "on" => "off",
                "off" => "on",
                to => match preferences::choices(name, "", to).first() {
                    Some(other) => &other.clone(),
                    None => continue,
                },
            };
            for (schema, key, value) in preferences::set_to(name, other) {
                let mut there = s.runner.settings.lock().unwrap();
                there.insert(format!("{schema} {key}"), value);
            }
        }
        let before = s.runner.settings.lock().unwrap().clone();
        let reply = s.say(said);
        let after = s.runner.settings.lock().unwrap().clone();
        let offered = reply.choices.first().filter(|_| reply.asks);
        let is_right = wanted.iter().any(|(name, to)| {
            // "Turn off the trackpad" is as good as "turn touchpad off".
            let meant = |request: &str| {
                let words: Vec<String> = request.split(' ').map(str::to_string).collect();
                preferences::understand(&words).map(|ask| (ask.setting, ask.to))
            };
            let request = preferences::picked(name, to);
            let request = request.as_deref().and_then(meant);
            offered.is_some_and(|offer| request.is_some() && meant(&offer.say) == request)
                || preferences::set_to(name, to)
                    .iter()
                    .any(|(schema, key, value)| {
                        let key = format!("{schema} {key}");
                        before.get(&key) != after.get(&key) && after.get(&key) == Some(value)
                    })
        });
        all += 1;
        right += usize::from(is_right);
        wrong_act += usize::from(!is_right && before != after);
        let first = reply.text.lines().next().unwrap_or_default();
        println!("{is_right}\t{said}\t{wanted:?}\t{first}");
    }
    println!("COUNTS right {right}, changed something else {wrong_act}, of {all}");
}
