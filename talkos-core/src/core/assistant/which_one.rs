//! Which of the files on offer they mean.
//!
//! "Which one?" gets a number from some people and from others "the letter",
//! "the folder" or "the one in Documents". What tells the files apart is what
//! sort of thing each one is, its name and the folder it is in.

use std::path::{Path, PathBuf};

use super::reply::Choice;
use super::understand::kind_of;
use crate::core::paths;

/// The file or folder that a choice is about.
fn place(choice: &Choice) -> Option<PathBuf> {
    let label = choice.label.trim();
    (label.starts_with("~/") || label.starts_with('/')).then(|| paths::expand_home(label))
}

/// Something written, whatever its ending.
const PAPERS: &[&str] = &["letter", "note", "paper", "text", "document", "doc", "list"];

fn is_called(path: &Path, word: &str) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|part| part == word)
}

fn is_in(path: &Path, word: &str) -> bool {
    let above = path.parent().and_then(Path::file_name);
    above.is_some_and(|name| {
        name.to_string_lossy()
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| part == word)
    })
}

/// The only choice that all of these words fit.
pub(super) fn among(text: &str, choices: &[Choice]) -> Option<String> {
    let low = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let all: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    // A name by itself is a request of its own.
    let points = matches!(all.first(), Some(&("the" | "that" | "my" | "in" | "from")))
        || all.last() == Some(&"one");
    if !points || all.len() > 7 {
        return None;
    }
    let by_place = all
        .iter()
        .any(|w| ["in", "from", "inside", "under"].contains(w));
    let around = [
        "the", "that", "my", "in", "from", "inside", "under", "one", "called", "named", "please",
        "of", "it's", "on",
    ];
    let words: Vec<&str> = all.into_iter().filter(|w| !around.contains(w)).collect();
    let places: Vec<(PathBuf, &Choice)> = choices
        .iter()
        .filter_map(|c| Some((place(c)?, c)))
        .collect();
    if words.is_empty() || places.len() < 2 {
        return None;
    }
    let fits = |path: &Path| {
        words.iter().all(|word| {
            let folder = path.is_dir();
            match *word {
                "folder" | "directory" => folder || by_place && words.len() > 1,
                "file" => !folder,
                _ if is_called(path, word) || by_place && is_in(path, word) => true,
                word if PAPERS.contains(&word) => {
                    !folder && kind_of("document").is_some_and(|kind| kind.fits(path))
                }
                word => !folder && kind_of(word).is_some_and(|kind| kind.fits(path)),
            }
        })
    };
    let mut found = places.iter().filter(|(path, _)| fits(path));
    let (_, choice) = found.next()?;
    found.next().is_none().then(|| choice.say.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_they_mean_is_picked() {
        let home = tempfile::tempdir().unwrap();
        let at = |name: &str| home.path().join(name).display().to_string();
        std::fs::create_dir_all(at("heating")).unwrap();
        std::fs::create_dir_all(at("Documents")).unwrap();
        std::fs::write(at("Documents/heating.txt"), "warm").unwrap();
        std::fs::write(at("Documents/heating plan.png"), "").unwrap();
        let choices: Vec<Choice> = [
            "heating",
            "Documents/heating.txt",
            "Documents/heating plan.png",
        ]
        .iter()
        .map(|name| Choice::new(at(name), format!("open {name}")))
        .collect();
        for (said, name) in [
            ("the folder", Some("heating")),
            ("the letter", Some("Documents/heating.txt")),
            ("the txt", Some("Documents/heating.txt")),
            ("the picture", Some("Documents/heating plan.png")),
            ("the heating folder", Some("heating")),
            ("the plan one", Some("Documents/heating plan.png")),
            // Two are in there, and a name alone is another request.
            ("the one in documents", None),
            ("documents", None),
            ("the documents folder", None),
            ("the weather", None),
        ] {
            let wanted = name.map(|name| format!("open {name}"));
            assert_eq!(among(said, &choices), wanted, "{said}");
        }
        assert_eq!(
            among("the one in documents", &choices[..2]).as_deref(),
            Some("open Documents/heating.txt")
        );
    }
}
