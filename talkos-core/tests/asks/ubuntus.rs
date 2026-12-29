//! What of Ubuntu's own Settings can be asked for. One line for each row in
//! there, with one plain way to ask.

use super::*;
use talkos_core::core::desktop::preferences;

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
            let reply = s.order(&request);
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
