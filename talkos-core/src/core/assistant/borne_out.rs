//! What an answer says about files is held against the disk.
//!
//! A model takes up how the answers before it sound, and says "Created
//! plan.txt" in a turn in which nothing ran. Its own words prove nothing, and
//! neither does what it said a minute ago. What lies on the disk does.

use super::claims::{reports_an_act, sentences};
use super::with_tools::Used;
use crate::core::paths;
use std::path::{Path, PathBuf};

/// Kinds of files that people talk about. "example.com" isn't one.
const KINDS: &[&str] = &[
    "txt", "md", "pdf", "doc", "docx", "odt", "rtf", "xls", "xlsx", "ods", "csv", "tsv", "ppt",
    "pptx", "odp", "png", "jpg", "jpeg", "gif", "webp", "svg", "mp3", "flac", "wav", "ogg", "m4a",
    "mp4", "mkv", "webm", "avi", "zip", "tar", "gz", "html", "css", "js", "py", "sh", "rs", "json",
    "yaml", "yml", "toml", "conf", "log", "epub", "desktop",
];

/// Words that say of a file that it is there or what is in it.
const IS_THERE: &[&str] = &[
    "is", "are", "was", "it's", "there", "contains", "has", "holds", "exists", "exist", "says",
    "still", "now", "in", "on",
];

/// With one of these in it, a sentence says that it isn't, or only what could
/// be.
const ISNT_OR_COULD: &[&str] = &[
    "not", "no", "never", "missing", "cannot", "without", "gone", "deleted", "removed", "if",
    "would", "could", "should", "can", "will", "i'll", "may", "might", "want", "like", "example",
    "instead", "into",
];

/// How far down and how many a look takes. Whoever has more keeps the benefit
/// of the doubt.
const DEEP: usize = 4;
const MANY: usize = 20_000;

/// A file that an answer says is there, or that it did something to, and that
/// lies nowhere among their files. What a tool named in this turn was seen by
/// somebody.
pub(super) fn missing(answer: &str, used: &[Used], home: &Path, here: &Path) -> Option<String> {
    if answer.contains("```") {
        return None;
    }
    let said: Vec<String> = sentences(answer)
        .into_iter()
        .filter(|one| says_it_is_there(one))
        .flat_map(files_in)
        .collect();
    let seen = |name: &String| {
        let low = name.to_lowercase();
        used.iter().any(|one| {
            one.result.to_lowercase().contains(&low)
                || one.input.to_string().to_lowercase().contains(&low)
        })
    };
    let unseen: Vec<String> = said.into_iter().filter(|name| !seen(name)).collect();
    if unseen.is_empty() {
        return None;
    }
    let all = names_below(&[home.to_path_buf(), here.to_path_buf()])?;
    let is_there = |name: &String| {
        if name.contains('/') && place_of(name, home).exists() {
            return true;
        }
        let bare = name.rsplit('/').next().unwrap_or(name).to_lowercase();
        // Of "state capitals.txt" only the last word was read.
        all.iter().any(|one| {
            one.strip_suffix(bare.as_str())
                .is_some_and(|before| before.is_empty() || before.ends_with(' '))
        })
    };
    unseen.into_iter().find(|name| !is_there(name))
}

fn place_of(name: &str, home: &Path) -> PathBuf {
    match name.strip_prefix("~/") {
        Some(below) => home.join(below),
        None => paths::expand_home(name),
    }
}

fn words_of(sentence: &str) -> impl Iterator<Item = &str> {
    let around = |c: char| !c.is_alphanumeric() && !['~', '/', '_', '-'].contains(&c);
    sentence
        .split(|c: char| c.is_whitespace() || ['\u{2014}', '\u{2013}'].contains(&c))
        .map(move |word| word.trim_matches(around))
        .filter(|word| !word.is_empty())
}

fn says_it_is_there(sentence: &str) -> bool {
    if sentence.trim().ends_with('?') {
        return false;
    }
    let low = sentence.to_lowercase().replace('\u{2019}', "'");
    let has = |list: &[&str]| words_of(&low).any(|word| list.contains(&word));
    let isnt = has(ISNT_OR_COULD) || low.contains("n't");
    reports_an_act(sentence) || has(IS_THERE) && !isnt
}

fn files_in(sentence: &str) -> Vec<String> {
    words_of(sentence)
        .filter(|word| !word.contains("://") && !word.contains('@'))
        .filter(|word| {
            word.rsplit_once('.').is_some_and(|(stem, kind)| {
                stem.contains(char::is_alphanumeric)
                    && KINDS.contains(&kind.to_lowercase().as_str())
            })
        })
        .map(str::to_string)
        .collect()
}

/// The names of all that lies there, small. Nothing when there is more than
/// anybody can go through.
fn names_below(places: &[PathBuf]) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut to_read: Vec<(PathBuf, usize)> = places.iter().map(|one| (one.clone(), 0)).collect();
    while let Some((folder, deep)) = to_read.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if is_folder && deep + 1 < DEEP && !name.starts_with('.') {
                to_read.push((entry.path(), deep + 1));
            }
            names.push(name);
            if names.len() > MANY {
                return None;
            }
        }
    }
    Some(names)
}

/// "I can move it to Documents.", said to somebody who asked for just that.
pub(super) fn only_offers(answer: &str) -> bool {
    let all = sentences(answer);
    let short = all.len() <= 2 && !answer.trim_end().ends_with('?');
    short
        && all.first().is_some_and(|first| {
            let low = first.to_lowercase();
            let low = low.trim().trim_start_matches("yes, ");
            ["i can ", "i could "]
                .iter()
                .filter_map(|start| low.strip_prefix(start))
                .filter_map(|rest| rest.split_whitespace().next())
                .any(|verb| super::claims::CHANGES.contains(&verb))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn there() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Desktop/plans")).unwrap();
        std::fs::write(home.path().join("Desktop/plans/big trip.txt"), "x").unwrap();
        std::fs::write(home.path().join("Desktop/peru.txt"), "x").unwrap();
        home
    }

    #[test]
    fn a_file_that_was_only_talked_about_is_missed() {
        let home = there();
        let look = |answer: &str| missing(answer, &[], home.path(), home.path());
        for said in [
            "Created chile.txt on your desktop, containing \"The capital of Chile is Santiago.\"",
            "Yes\u{2014}I made chile.txt on your desktop with the capital in it.",
            "I checked the desktop again. chile.txt is there.",
            "The file is ~/Desktop/chile.txt.",
        ] {
            let found = look(said);
            assert!(
                found.is_some_and(|name| name.ends_with("chile.txt")),
                "{said}"
            );
        }
        for said in [
            "Created peru.txt on your desktop.",
            "The plan is in big trip.txt.",
            "It's in ~/Desktop/peru.txt now.",
            "There is no chile.txt on your desktop.",
            "I couldn't find chile.txt.",
            "Should I call it chile.txt?",
            "You could name it chile.txt.",
            "It is at example.com now.",
            "Type this: ```rm chile.txt```",
        ] {
            assert_eq!(look(said), None, "{said}");
        }
    }

    #[test]
    fn what_a_tool_named_was_seen() {
        let home = there();
        let used = Used {
            name: "look".into(),
            input: json!({}),
            result: "/etc/chile.conf".into(),
            went_well: true,
            pages: Vec::new(),
        };
        let said = "It is in /etc/chile.conf.";
        assert_eq!(missing(said, &[used], home.path(), home.path()), None);
    }

    #[test]
    fn an_offer_is_told_from_an_answer() {
        assert!(only_offers("I can move peru.txt to ~/Documents."));
        assert!(only_offers("Yes, I can rename it."));
        assert!(!only_offers("I can hear you fine."));
        assert!(!only_offers("I can move it. Which folder?"));
        assert!(!only_offers("I can't move it."));
    }
}
