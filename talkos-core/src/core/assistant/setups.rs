//! Things that belong together: "it's time for work" opens all of them.
//!
//! The user says once what belongs to a setup. Each thing is looked up then,
//! and kept as what it is: an installed app, a file, a folder or a web
//! address, never as a command. Opening a setup needs no model.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::paths;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    /// The name of the app's desktop file.
    App(String),
    Path(PathBuf),
    Site(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    #[serde(flatten)]
    pub thing: Thing,
}

/// What someone wants with a setup.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// What belongs to it, in the user's words.
    Is(Vec<String>),
    Add(Vec<String>),
    Remove(Vec<String>),
    /// `sure` when the words can't mean anything else.
    Open {
        sure: bool,
    },
    Show,
    Forget,
}

/// All setups, by name.
#[derive(Debug, Clone)]
pub struct Setups {
    path: PathBuf,
}

impl Setups {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn all(&self) -> BTreeMap<String, Vec<Item>> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, all: &BTreeMap<String, Vec<Item>>) -> Result<(), String> {
        let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
        if let Some(folder) = self.path.parent() {
            paths::create_private_dir(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, text).map_err(|e| e.to_string())
    }
}

/// Ways to say what belongs to a setup. `*` is its name, and the list follows.
const IS: &[&str] = &[
    "these are my * apps",
    "these are the apps i need for *",
    "these are the apps for *",
    "here are my * apps",
    "here are the apps i need for *",
    "here's the apps i need for *",
    "heres the apps i need for *",
    "the apps i need for * are",
    "my * apps are",
    "my * setup is",
    "my * setup",
    "for * i need",
    "for * i use",
    "when i say it's time for * open",
    "when i say its time for * open",
    "when i say time for * open",
    "when it's time for * open",
    "when i start * open",
    "remember my * apps",
    "* apps:",
];

const OPEN_SURE: &[&str] = &[
    "open my * apps",
    "open all my * apps",
    "open my * apps at once",
    "open all my * apps at once",
    "open the * apps",
    "open all the * apps",
    "open my * setup",
    "open the * setup",
    "start my * setup",
    "start my * apps",
    "launch my * apps",
    "set me up for *",
    "set up for *",
    "get me ready for *",
];

/// These also mean other things, so they count only for a setup that exists,
/// or for work.
const OPEN_LOOSE: &[&str] = &[
    "time for *",
    "it's time for *",
    "its time for *",
    "time to *",
    "it's time to *",
    "i'm starting *",
    "im starting *",
    "i am starting *",
    "start *",
    "* time",
    "* mode",
    "let's get to *",
    "lets get to *",
    "let's *",
    "ready for *",
    "i'm ready for *",
    "i'm ready to *",
];

const SHOW: &[&str] = &[
    "what are my * apps",
    "what's in my * setup",
    "whats in my * setup",
    "show my * setup",
    "show my * apps",
    "show me my * apps",
    "which are my * apps",
    "list my * apps",
];

const FORGET: &[&str] = &[
    "forget my * setup",
    "forget my * apps",
    "delete my * setup",
    "remove my * setup",
    "forget the * setup",
];

/// Read a wish. The text comes whole, because the commas in it matter.
pub fn understand(text: &str) -> Option<(String, Wish)> {
    let text = text.trim().replace(['’', '‘'], "'");
    let lower = text.to_lowercase();
    // Lengths must agree to cut the original by positions in the other.
    if lower.len() != text.len() {
        return None;
    }
    let lower = lower.trim_end_matches(['.', '!', '?', ' ']);
    let lower = [
        "hey paco ",
        "paco ",
        "ok ",
        "okay ",
        "please ",
        "can you ",
        "could you ",
        "remember, ",
        "so ",
    ]
    .iter()
    .fold(lower, |text, start| {
        text.strip_prefix(start).unwrap_or(text)
    });
    let end = lower.trim_end_matches(" please");
    let whole = |ways: &[&str]| {
        ways.iter().find_map(|way| {
            let (before, after) = way.split_once('*')?;
            let name = end.strip_prefix(before)?.strip_suffix(after)?;
            a_name(name)
        })
    };

    for way in IS {
        let Some((before, after)) = way.split_once('*') else {
            continue;
        };
        let Some(rest) = lower.strip_prefix(before) else {
            continue;
        };
        let Some(at) = rest.find(after).filter(|_| !after.is_empty()) else {
            // "here's the apps i need for work: firefox, slack"
            if let Some((name, list)) = rest.split_once([':', ',']).filter(|_| after.is_empty()) {
                if let Some(name) = a_name(name) {
                    let list = list_of(&text, list, lower);
                    return (!list.is_empty()).then_some((name, Wish::Is(list)));
                }
            }
            continue;
        };
        let (name, list) = (&rest[..at], &rest[at + after.len()..]);
        if let Some(name) = a_name(name) {
            let list = list_of(&text, list, lower);
            if !list.is_empty() {
                return Some((name, Wish::Is(list)));
            }
        }
    }
    for (verb, joins, add) in [
        ("add ", &[" to my ", " to the "], true),
        ("put ", &[" in my ", " with my "], true),
        ("remove ", &[" from my ", " from the "], false),
        ("take ", &[" out of my ", " from my "], false),
    ] {
        let Some(rest) = lower.strip_prefix(verb) else {
            continue;
        };
        for join in joins {
            let Some((list, name)) = rest.rsplit_once(join) else {
                continue;
            };
            let Some(name) = [" apps", " setup"]
                .iter()
                .find_map(|e| name.strip_suffix(e))
            else {
                continue;
            };
            let (name, list) = (a_name(name)?, list_of(&text, list, lower));
            let wish = if add {
                Wish::Add(list)
            } else {
                Wish::Remove(list)
            };
            return Some((name, wish));
        }
    }
    if let Some(name) = whole(SHOW) {
        return Some((name, Wish::Show));
    }
    if let Some(name) = whole(FORGET) {
        return Some((name, Wish::Forget));
    }
    if let Some(name) = whole(OPEN_SURE) {
        return Some((name, Wish::Open { sure: true }));
    }
    whole(OPEN_LOOSE).map(|name| {
        let name = match name.as_str() {
            "working" => "work".to_string(),
            _ => name,
        };
        let sure = name == "work";
        (name, Wish::Open { sure })
    })
}

/// A setup's name is a word or two.
fn a_name(text: &str) -> Option<String> {
    let text = text
        .trim()
        .trim_start_matches("the ")
        .trim_start_matches("my ");
    let plain = text
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-');
    (plain && !text.is_empty() && text.split(' ').count() <= 2 && text != "open")
        .then(|| text.to_string())
}

/// "firefox, VS Code and the terminal", with the letters as they were typed.
fn list_of(original: &str, part: &str, whole: &str) -> Vec<String> {
    let at = part.as_ptr() as usize - whole.as_ptr() as usize;
    // `whole` lost only its beginning and end, so count from what is left.
    let offset = original.to_lowercase().find(whole).unwrap_or(0) + at;
    let part = original.get(offset..offset + part.len()).unwrap_or(part);
    split_list(part)
}

/// Split what someone lists into single things.
pub fn split_list(text: &str) -> Vec<String> {
    let text = text
        .replace([';', '\n', '&', '+'], ",")
        .replace(" and ", ",")
        .replace(" plus ", ",");
    text.split(',')
        .map(|thing| {
            let mut thing = thing.trim().trim_matches([':', '.', '"', '\'']).trim();
            for start in ["and ", "the ", "my ", "also ", "open "] {
                thing = thing.strip_prefix(start).unwrap_or(thing);
            }
            thing.trim().to_string()
        })
        .filter(|thing| !thing.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn learns_what_belongs_together() {
        for text in [
            "these are my work apps: Firefox, VS Code and the terminal",
            "Here's the apps I need for work: Firefox, VS Code, terminal",
            "for work I need Firefox, VS Code and terminal",
            "my work apps are Firefox, VS Code and terminal.",
            "when I say it's time for work open Firefox, VS Code and terminal",
            "ok my work setup: Firefox + VS Code + terminal",
        ] {
            assert_eq!(
                understand(text),
                Some((
                    "work".into(),
                    Wish::Is(list(&["Firefox", "VS Code", "terminal"]))
                )),
                "{text}"
            );
        }
        assert_eq!(
            understand("add Slack to my work apps"),
            Some(("work".into(), Wish::Add(list(&["Slack"]))))
        );
        assert_eq!(
            understand("remove slack from my work setup"),
            Some(("work".into(), Wish::Remove(list(&["slack"]))))
        );
        assert_eq!(
            understand("forget my work setup"),
            Some(("work".into(), Wish::Forget))
        );
        assert_eq!(
            understand("what are my work apps?"),
            Some(("work".into(), Wish::Show))
        );
    }

    #[test]
    fn opens_it_in_everyday_words() {
        for text in [
            "it's time for work",
            "Time for work!",
            "open all my work apps at once",
            "I'm starting work",
            "let's get to work",
            "work mode",
            "set me up for work please",
        ] {
            assert_eq!(
                understand(text),
                Some(("work".into(), Wish::Open { sure: true })),
                "{text}"
            );
        }
        // Not sure without a setup of that name.
        assert_eq!(
            understand("time for lunch"),
            Some(("lunch".into(), Wish::Open { sure: false }))
        );
        assert_eq!(understand("time for a long walk in the park"), None);
        assert_eq!(understand("what is the best app for work"), None);
    }
}
