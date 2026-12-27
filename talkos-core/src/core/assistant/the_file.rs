//! Which file they mean when they ask to open one.
//!
//! A person says three things at once: a name, what kind of thing it is and
//! where it lies. "Doc", "note" or "song" are kinds. They say which endings
//! fit best and are never a part of the name, unless a file really has the
//! word in it. A place says where to look first, and an ending counts as one
//! only with the dot before it. Before anything is said to be missing, the
//! name is tried alone, with any ending and with a slip in it.

use std::path::{Path, PathBuf};

use super::engine::Assistant;
use super::reply::Reply;
use super::understand::{has_extension, kind_of};
use crate::core::files::find::{self, Hit, Kind, Query};
use crate::core::paths;
use crate::t;

/// The name, the kind and the place, each on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wanted {
    /// All of it but the place, the kind words too: "guest list".
    all: Vec<String>,
    /// Without those.
    name: Vec<String>,
    kind: Option<Kind>,
    /// Where to look first, in their words.
    place: Option<(String, PathBuf)>,
}

/// Some of those that were found, and whether the first is the one.
pub(super) struct Found {
    pub(super) hits: Vec<Hit>,
    pub(super) sure: bool,
}

const LEADS: &[&str] = &["on", "in", "from", "inside", "at", "under", "off"];
/// Nobody names a file like this.
const AROUND: &[&str] = &[
    "the", "my", "a", "an", "that", "this", "our", "file", "called", "named", "please", "one",
];

/// "The note about the boiler": these may be in a name, and mostly aren't.
const BETWEEN: &[&str] = &["about", "for", "of", "with", "and"];

/// What a word says about the ending. `Some(None)` is a thing with any of them.
fn kind_said(word: &str) -> Option<Option<Kind>> {
    Some(match word {
        "note" | "notes" | "letter" | "paper" | "papers" | "text" | "write-up" | "essay" => {
            Some(Kind::Document)
        }
        "sheet" | "table" | "excel" => Some(Kind::Spreadsheet),
        "pic" | "snapshot" | "drawing" | "jpg" | "jpeg" | "png" | "gif" => Some(Kind::Picture),
        "txt" | "docx" | "odt" | "md" => Some(Kind::Document),
        "xlsx" | "xls" | "ods" | "csv" => Some(Kind::Spreadsheet),
        "mp4" | "mkv" => Some(Kind::Video),
        "clip" | "film" | "films" => Some(Kind::Video),
        "track" | "tune" | "audio" => Some(Kind::Audio),
        "slideshow" | "deck" => Some(Kind::Presentation),
        "file" | "files" | "attachment" | "download" => None,
        word => Some(kind_of(word).filter(|kind| *kind != Kind::Folder)?),
    })
}

/// "The recital clip" and "open recital.mp4": the word is in the ending.
pub(super) fn says_its_kind(word: &str, request: &str) -> bool {
    let ending = request
        .strip_prefix("open ")
        .and_then(|file| file.rsplit_once('.'))
        .and_then(|(_, ending)| kind_said(&ending.to_lowercase()));
    match (kind_said(&word.to_lowercase()), ending) {
        (Some(None), Some(_)) => true,
        (Some(said), Some(is)) => said == is,
        _ => false,
    }
}

fn is_small(word: &str) -> bool {
    AROUND.contains(&word)
}

impl Wanted {
    pub(super) fn name(&self) -> String {
        self.name.join(" ")
    }

    pub(super) fn kind(&self) -> Option<Kind> {
        self.kind
    }

    pub(super) fn of_kind(self, kind: Kind) -> Self {
        Self {
            kind: Some(kind),
            ..self
        }
    }

    /// Whether each word is in this name.
    pub(super) fn fits(&self, path: &Path) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = name.to_lowercase();
        let has = |word: &String| name.contains(&without_ending(word));
        !self.name.is_empty() && self.name.iter().all(has)
    }

    pub(super) fn place(&self) -> Option<&Path> {
        self.place.as_ref().map(|(_, folder)| folder.as_path())
    }

    /// `place` finds the folder that some words name.
    pub(super) fn read(said: &str, place: &dyn Fn(&str) -> Option<PathBuf>) -> Self {
        let words: Vec<String> = said
            .split_whitespace()
            .map(|w| w.trim_matches(|c: char| ",!?\"'\u{201c}\u{201d}".contains(c)))
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect();
        let there = (1..words.len()).find_map(|at| {
            if !LEADS.contains(&words[at].as_str()) {
                return None;
            }
            let mut rest: Vec<&str> = words[at + 1..].iter().map(String::as_str).collect();
            while rest.first().is_some_and(|w| is_small(w)) {
                rest.remove(0);
            }
            while rest
                .last()
                .is_some_and(|w| ["folder", "directory", "please"].contains(w))
            {
                rest.pop();
            }
            let name = rest.join(" ");
            let folder = (!name.is_empty()).then(|| place(&name)).flatten()?;
            Some((at, name, folder))
        });
        let own = &words[..there.as_ref().map_or(words.len(), |(at, ..)| *at)];
        let all: Vec<String> = own.iter().filter(|w| !is_small(w)).cloned().collect();
        let kind = all.iter().find_map(|w| kind_said(w));
        let name: Vec<String> = all
            .iter()
            .filter(|w| kind_said(w).is_none() && !BETWEEN.contains(&w.as_str()))
            .cloned()
            .collect();
        Self {
            name: if name.is_empty() { all.clone() } else { name },
            all,
            kind: kind.flatten(),
            place: there.map(|(_, name, folder)| (name, folder)),
        }
    }

    /// From what they said to what they may have meant.
    fn tries(&self) -> Vec<Query> {
        let query = |words: &[String], kind| Query {
            words: words.to_vec(),
            kind,
            ..Query::default()
        };
        let mut tries = vec![Query {
            whole_words: self.all != self.name,
            ..query(&self.all, None)
        }];
        if self.kind.is_some() {
            tries.push(query(&self.name, self.kind));
        }
        tries.push(query(&self.name, None));
        let bare: Vec<String> = self.name.iter().map(|w| without_ending(w)).collect();
        if bare != self.name {
            tries.push(query(&bare, None));
        }
        tries
    }

    /// Whether the file has just this name, whatever its ending.
    fn is(&self, hit: &Hit) -> bool {
        let parts = |text: &str| {
            let low = text.to_lowercase();
            let mut parts: Vec<String> = low
                .split(|c: char| !c.is_alphanumeric())
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect();
            parts.sort();
            parts
        };
        let of = |part: Option<&std::ffi::OsStr>| part.map(|p| parts(&p.to_string_lossy()));
        let bare: Vec<String> = self.name.iter().map(|w| without_ending(w)).collect();
        let said = [&self.all, &self.name, &bare].map(|words| parts(&words.join(" ")));
        [of(hit.path.file_name()), of(hit.path.file_stem())]
            .into_iter()
            .flatten()
            .any(|name| said.contains(&name))
    }
}

fn without_ending(word: &str) -> String {
    match word.rsplit_once('.') {
        Some((stem, _)) if has_extension(word) && !stem.is_empty() => stem.to_string(),
        _ => word.to_string(),
    }
}

/// The file with the very name they typed, before any other of that name.
fn is_typed(hit: &Hit, wanted: &Wanted) -> bool {
    let name = hit.path.file_name().unwrap_or_default().to_string_lossy();
    name.to_lowercase() == wanted.all.join(" ")
}

const MOST: usize = 6;

impl Assistant {
    pub(super) fn wanted_file(&self, said: &str) -> Wanted {
        Wanted::read(said, &|place| {
            self.known_folder(place)
                .or_else(|| self.folder_meant(place))
        })
    }

    /// Where they said it is comes first, and then everywhere.
    pub(super) fn find_the_file(&self, wanted: &Wanted) -> Found {
        let nothing = Found {
            hits: Vec::new(),
            sure: false,
        };
        if wanted.all.is_empty() {
            return nothing;
        }
        let tries = wanted.tries();
        let there = wanted.place.iter().map(|(_, folder)| folder.as_path());
        for root in there.chain([self.parts.home.as_path()]) {
            let mut hits = find::first_of(root, &tries, 50);
            if hits.is_empty() {
                continue;
            }
            // In the order they fit, so the others stay behind.
            hits.sort_by_key(|hit| (!is_typed(hit, wanted), !wanted.is(hit)));
            let the_one =
                |fits: &dyn Fn(&Hit) -> bool| hits.iter().filter(|h| fits(h)).count() == 1;
            // A folder never has an ending, so its bare name says no more about
            // it than about a file that is called the same.
            let a_folder_of_the_same_name = hits
                .iter()
                .any(|hit| hit.is_folder && is_typed(hit, wanted))
                && hits.iter().any(|hit| !hit.is_folder && wanted.is(hit));
            let sure = hits.len() == 1
                || !a_folder_of_the_same_name && the_one(&|hit| is_typed(hit, wanted))
                || the_one(&|hit| wanted.is(hit));
            hits.truncate(MOST);
            return Found { hits, sure };
        }
        nothing
    }

    /// Where I looked, and what is there instead.
    pub(super) fn not_there(&self, wanted: &Wanted) -> Option<Reply> {
        let (_, folder) = wanted.place.as_ref()?;
        let place = paths::friendly(folder);
        let name = wanted.name.join(" ");
        let there = what_is_in(folder);
        let mut reply = match there.len() {
            0 => Reply::sorry(t!("the_file.nothing_is_there", name = name, place = place)),
            _ => Reply::ask_back(t!("the_file.but_this_is_there", name = name, place = place)),
        };
        for path in there {
            let label = path.file_name().unwrap_or_default().to_string_lossy();
            let say = format!("open {}", paths::friendly(&path));
            reply = reply.choice(label, say);
        }
        Some(reply)
    }
}

/// The newest file in there with a name like that.
pub(super) fn newest_like(folder: &Path, wanted: &Wanted) -> Option<PathBuf> {
    let mut found = find::first_of(folder, &wanted.tries(), 50);
    found.sort_by_key(|hit| std::cmp::Reverse(hit.changed));
    found
        .into_iter()
        .find(|hit| !hit.is_folder)
        .map(|hit| hit.path)
}

/// The newest few in a folder.
fn what_is_in(folder: &Path) -> Vec<PathBuf> {
    let mut there: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    there.sort_by(|a, b| b.cmp(a));
    there.into_iter().take(4).map(|(_, path)| path).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_a_kind_and_a_place_are_three_things() {
        let place = |name: &str| ["desktop", "usb stick"].contains(&name).then(PathBuf::new);
        for (said, name, kind, there) in [
            ("boiler doc", "boiler", Some(Kind::Document), None),
            (
                "the boiler note on my desktop",
                "boiler",
                Some(Kind::Document),
                Some("desktop"),
            ),
            ("boiler.doc", "boiler.doc", None, None),
            (
                "the porch pic from the usb stick",
                "porch",
                Some(Kind::Picture),
                Some("usb stick"),
            ),
            // No place is called Spain, so it is a part of the name.
            ("notes on spain", "on spain", Some(Kind::Document), None),
            ("the document", "document", Some(Kind::Document), None),
            ("budget", "budget", None, None),
        ] {
            let wanted = Wanted::read(said, &place);
            assert_eq!(wanted.name.join(" "), name, "{said}");
            assert_eq!(wanted.kind, kind, "{said}");
            assert_eq!(
                wanted.place.map(|(name, _)| name).as_deref(),
                there,
                "{said}"
            );
        }
    }
}
