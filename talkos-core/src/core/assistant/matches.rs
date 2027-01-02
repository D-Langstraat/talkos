// ============================================================================
// File: talkos-core/src/core/assistant/matches.rs
// Module: Matches (search while typing)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What someone may be typing, while they type it.
//
// The Smart Terminal is also the search box people know: a few letters are
// enough for an app, a file, a settings page or a sum.
//
//   - Speed: this has to feel instant, so it only looks through lists held in
//     memory. It asks no model and doesn't wait for the assistant, which may
//     be busy.
//   - How it fits in: the service holds a `Matcher`, makes a new one now and
//     then, and sends the `Matches` to the window.
//   - Scores: every kind of match gets a number, and the highest is shown
//     first. Files are looked for apart and come after the others.
// ============================================================================

use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::intent::Intent;
use super::setups::Setups;
use super::understand::understand;
use crate::core::desktop::apps::App;
use crate::core::desktop::gnome;
use crate::core::files::find::NOISE;
use crate::core::numbers::Marks;
use crate::core::paths;

/// So many matches are shown at most.
const SHOWN: usize = 6;
/// Files shown when there is anything else to show.
const FILES_SHOWN: usize = 3;
/// The walk through the folders stops after about so many names.
const MOST_FILES: usize = 200_000;
/// It also stops after this time, with what it has found by then.
const LONGEST_WALK: Duration = Duration::from_secs(20);

/// Things to say that people look for by their first letters.
const SAYINGS: &[&str] = &[
    "dark mode",
    "light mode",
    "do not disturb",
    "night light",
    "make the text bigger",
    "take a screenshot",
    "lock the screen",
    "log out",
    "restart the computer",
    "shut down",
    "show my open windows",
    "what went wrong?",
    "what can you do?",
    "what do you know about me?",
    "how much disk space is left",
    "what's taking up space?",
    "what's slowing down the computer?",
    "undo that",
    "be quiet",
    "talk to me",
    "show the dock",
    "hide the dock",
    "hide everything",
    "what can I change on the desktop?",
];

// ============================================================================
// Public API
// ============================================================================

/// One line in the list of matches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Match {
    /// What is shown.
    pub label: String,
    /// What it is: "app", "file", "settings", "say" or SUM.
    pub kind: String,
    /// What to say to the assistant to get it.
    pub say: String,
}

/// The kind of a sum: nothing opens there.
pub const SUM: &str = "sum";

/// The matches for some text, best first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Matches {
    /// The text that these are for, as it came in.
    pub typed: String,
    pub found: Vec<Match>,
    /// The first one is so likely meant that Enter should take it. Otherwise
    /// Enter says the text as it is.
    pub sure: bool,
}

/// A file or folder that can be found by its name.
struct File {
    /// The name in lower case.
    name: String,
    path: PathBuf,
    changed: SystemTime,
}

/// Everything that can be found, held in memory.
#[derive(Default)]
pub struct Matcher {
    apps: Vec<App>,
    files: Vec<File>,
    /// The names of the setups, for "time for work".
    setups: Vec<String>,
}

impl Matcher {
    /// Reads everything afresh: the names of all files below `home`, and the
    /// setups. That takes a while on a full disk, so the new one is made aside
    /// and then swapped in.
    pub fn look_around(apps: Vec<App>, home: &Path, setups: &Setups) -> Self {
        Self {
            apps,
            files: names_under(home),
            setups: setups.all().into_keys().collect(),
        }
    }

    /// Returns what `typed` may mean, SHOWN matches at most and the best first.
    /// A sum gives only its result. Files are only looked for from two letters
    /// on.
    pub fn matches(&self, typed: &str) -> Matches {
        let mut result = Matches {
            typed: typed.to_string(),
            ..Matches::default()
        };
        let text = typed.trim().to_lowercase();
        if text.is_empty() {
            return result;
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let intent = understand(typed);
        if let Some(Intent::Calculate(sum)) = &intent {
            if let Some(value) = meval::eval_str(sum).ok().filter(|v| v.is_finite()) {
                let here = Marks::here();
                result.found.push(Match {
                    label: format!("{} = {}", here.write_sum(sum), here.write(value)),
                    kind: SUM.into(),
                    say: typed.trim().to_string(),
                });
                result.sure = true;
                return result;
            }
        }

        let mut scored: Vec<(u32, Match)> = Vec::new();
        for app in &self.apps {
            if let Some(score) = app_score(app, &text) {
                scored.push((
                    score,
                    Match {
                        label: app.name.clone(),
                        kind: "app".into(),
                        say: format!("open {}", app.name),
                    },
                ));
            }
        }
        for (page, _) in gnome::PAGES {
            let name = t!("matches.settings", page = page);
            if let Some(score) = phrase_score(&name, &words) {
                // A page comes a little after an app that fits as well, and a
                // saying a little after a page.
                scored.push((
                    score - 10,
                    Match {
                        label: name.clone(),
                        kind: "settings".into(),
                        say: format!("open {name}"),
                    },
                ));
            }
        }
        let setups = self.setups.iter().map(|name| format!("time for {name}"));
        for saying in SAYINGS.iter().map(|s| s.to_string()).chain(setups) {
            if let Some(score) = phrase_score(&saying, &words) {
                scored.push((
                    score - 20,
                    Match {
                        label: saying.clone(),
                        kind: "say".into(),
                        say: saying,
                    },
                ));
            }
        }
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
        scored.dedup_by(|a, b| a.1.label == b.1.label);
        // An order that is understood as it stands goes before a guess.
        let understood = intent.is_some_and(|i| !matches!(i, Intent::Open(_)));
        result.sure = !understood
            && text.chars().count() >= 2
            && scored
                .first()
                .is_some_and(|(score, m)| *score >= SURE && m.kind == "app");
        result.found = scored.into_iter().map(|(_, m)| m).collect();

        if text.chars().count() >= 2 {
            // Files always get room. Up to FILES_SHOWN of the other matches
            // make way for them when the list is full.
            let room = SHOWN.saturating_sub(result.found.len());
            result
                .found
                .truncate(SHOWN - FILES_SHOWN.min(SHOWN - room.min(SHOWN)));
            let room = SHOWN - result.found.len();
            result.found.extend(self.files_like(&words, room));
        }
        result.found.truncate(SHOWN);
        result
    }

    // ============================================================================
    // Internal Helpers: Files
    // ============================================================================

    /// Returns up to `limit` files that have every one of the words in their
    /// name. Where a word begins a part of the name it counts more. After that,
    /// the newest comes first.
    fn files_like(&self, words: &[&str], limit: usize) -> Vec<Match> {
        let mut hits: Vec<(u32, &File)> = self
            .files
            .iter()
            .filter_map(|file| {
                let mut score = 0;
                for word in words {
                    let at = file.name.find(word)?;
                    let starts = at == 0
                        || file.name[..at]
                            .chars()
                            .next_back()
                            .is_some_and(|c| !c.is_alphanumeric());
                    score += if starts { 2 } else { 1 };
                }
                Some((score, file))
            })
            .collect();
        // Only the best few matter, and there may be very many.
        let order = |a: &(u32, &File), b: &(u32, &File)| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.changed.cmp(&a.1.changed))
                .then_with(|| a.1.path.cmp(&b.1.path))
        };
        if hits.len() > limit && limit > 0 {
            // This puts the best `limit` ones in front without sorting all of
            // them. They are sorted by themselves after that.
            hits.select_nth_unstable_by(limit - 1, order);
        }
        hits.truncate(limit);
        hits.sort_by(order);
        hits.into_iter()
            .map(|(_, file)| {
                let path = paths::friendly(&file.path);
                Match {
                    label: path.clone(),
                    kind: "file".into(),
                    say: format!("open {path}"),
                }
            })
            .collect()
    }
}

// ============================================================================
// Internal Helpers: Scores
// ============================================================================

/// From here on a match is what the user means.
const SURE: u32 = 80;

/// Returns how well an app fits what was typed, from 100 for its whole name
/// down to 40 for letters inside of it, or None. `text` is in small letters.
fn app_score(app: &App, text: &str) -> Option<u32> {
    let name = app.name.to_lowercase();
    if name == text {
        return Some(100);
    }
    if name.starts_with(text) {
        return Some(90);
    }
    let mut words = name.split(|c: char| !c.is_alphanumeric());
    if words.any(|word| word.starts_with(text)) {
        return Some(80);
    }
    if app.program.to_lowercase().starts_with(text) {
        return Some(70);
    }
    // "vsc" for Visual Studio Code.
    let initials: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .collect();
    if text.len() >= 2 && initials.starts_with(text) {
        return Some(65);
    }
    let long_enough = text.chars().count() >= 3;
    let generic = app.generic_name.to_lowercase();
    if long_enough
        && (generic.split(' ').any(|word| word.starts_with(text))
            || app
                .keywords
                .iter()
                .any(|k| k.to_lowercase().starts_with(text)))
    {
        return Some(50);
    }
    (long_enough && name.contains(text)).then_some(40)
}

/// Returns a score if every typed word begins a word of the phrase, in the
/// same order. It is higher when the first word of the phrase is among them.
/// One letter alone is not enough.
fn phrase_score(phrase: &str, typed: &[&str]) -> Option<u32> {
    let mut words = phrase.split_whitespace().enumerate();
    let mut first = None;
    for part in typed {
        // `find` goes on where it stopped before, so the next word is only
        // looked for behind this one.
        let (at, _) = words.find(|(_, word)| word.starts_with(part))?;
        first.get_or_insert(at);
    }
    let length: usize = typed.iter().map(|part| part.len()).sum();
    match (first?, length) {
        (_, 0..=1) => None,
        (0, _) => Some(75),
        _ => Some(55),
    }
}

// ============================================================================
// Initialization: Reading the Names
// ============================================================================

/// Returns all files and folders below `root`, except hidden ones, links and
/// folders full of files that programs made. It goes level by level, so when it
/// has to stop early, the names nearest to `root` are there.
fn names_under(root: &Path) -> Vec<File> {
    let started = Instant::now();
    let mut files = Vec::new();
    let mut folders = VecDeque::from([root.to_path_buf()]);
    while let Some(folder) = folders.pop_front() {
        if started.elapsed() > LONGEST_WALK || files.len() >= MOST_FILES {
            break;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let Ok(meta) = entry.metadata() else { continue };
            if name.starts_with('.') || meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if NOISE.contains(&name.as_str()) {
                    continue;
                }
                folders.push_back(entry.path());
            }
            files.push(File {
                name,
                path: entry.path(),
                changed: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    files
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a matcher with a few made-up apps, files and one setup.
    fn matcher() -> Matcher {
        let app = |name: &str, program: &str| App {
            name: name.into(),
            program: program.into(),
            ..App::default()
        };
        let file = |path: &str, age: u64| File {
            name: path.rsplit('/').next().unwrap().to_lowercase(),
            path: path.into(),
            changed: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age),
        };
        Matcher {
            apps: vec![
                app("Calculator", "gnome-calculator"),
                app("Calendar", "gnome-calendar"),
                app("Firefox", "firefox"),
                app("Visual Studio Code", "code"),
                app("Files", "nautilus"),
            ],
            files: vec![
                file("/h/Documents/firewall notes.txt", 5),
                file("/h/Documents/budget 2025.ods", 900),
                file("/h/Documents/budget 2026.ods", 10),
            ],
            setups: vec!["work".into()],
        }
    }

    /// Returns the labels found for `typed`, and whether the first one is sure.
    fn labels(typed: &str) -> (Vec<String>, bool) {
        let result = matcher().matches(typed);
        (
            result.found.into_iter().map(|m| m.label).collect(),
            result.sure,
        )
    }

    /// Beginnings, initials and program names find an app, and files are still
    /// shown beside it.
    #[test]
    fn a_few_letters_find_an_app() {
        assert_eq!(labels("calc").0[0], "Calculator");
        assert!(labels("calc").1);
        assert_eq!(labels("cal").0[..2], ["Calculator", "Calendar"]);
        assert_eq!(labels("vsc").0[0], "Visual Studio Code");
        assert_eq!(labels("code").0[0], "Visual Studio Code");
        let (found, _) = labels("fire");
        assert_eq!(found[0], "Firefox");
        assert!(found.iter().any(|f| f.ends_with("firewall notes.txt")));
    }

    /// The newest file comes first, a sum shows its result, and pages, sayings
    /// and setups are found by their beginnings.
    #[test]
    fn files_settings_sums_and_sayings() {
        let (found, sure) = labels("budget");
        assert!(found[0].ends_with("2026.ods") && found[1].ends_with("2025.ods"));
        assert!(!sure);
        assert!(labels("wifi").0.contains(&"wifi settings".to_string()));
        assert_eq!(labels("12 * 7"), (vec!["12 × 7 = 84".to_string()], true));
        assert!(labels("dar").0.contains(&"dark mode".to_string()));
        assert!(labels("time for w")
            .0
            .contains(&"time for work".to_string()));
    }

    /// Enter does not turn a sentence into the opening of an app.
    #[test]
    fn a_sentence_is_said_as_it_is() {
        for typed in [
            "what is the meaning of life",
            "turn the volume up",
            "what went",
            "",
        ] {
            assert!(!labels(typed).1, "{typed}");
        }
    }

    /// A hundred thousand files are searched in a moment.
    #[test]
    fn stays_fast_with_very_many_files() {
        let mut matcher = matcher();
        matcher.files = (0..100_000)
            .map(|i| File {
                name: format!("holiday picture {i}.jpg"),
                path: format!("/h/Pictures/{i}.jpg").into(),
                changed: SystemTime::UNIX_EPOCH,
            })
            .collect();
        let started = Instant::now();
        assert_eq!(matcher.matches("picture 99").found.len(), SHOWN);
        // Generous, because this runs unoptimised on shared computers.
        assert!(started.elapsed() < Duration::from_millis(1500));
    }
}

// END OF FILE
