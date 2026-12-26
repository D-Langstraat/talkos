//! "Where is it?" and "what file is it in?"
//!
//! People say file for a folder and folder for a file. What they want to know
//! is the place, so both are looked for, and the answer is the place in words.

use crate::t;
use std::path::Path;

use super::engine::{Assistant, Session};
use super::explain::Evidence;
use super::reply::Reply;
use crate::core::files::find::{self, Hit, Query};
use crate::core::paths;

/// How a question for a place starts, and how it may end.
const CERTAIN: &[(&str, &str)] = &[
    ("what THING is ", " in"),
    ("which THING is ", " in"),
    ("in what THING is ", ""),
    ("in which THING is ", ""),
    ("what THING are ", " in"),
    ("which THING are ", " in"),
    ("what THING did i put ", " in"),
    ("which THING did i put ", " in"),
    ("what THING did i save ", " in"),
    ("which THING did i save ", " in"),
    ("what THING has ", " in it"),
    ("which THING has ", " in it"),
    ("what THING has ", ""),
    ("which THING has ", ""),
    ("what THING holds ", ""),
    ("which THING holds ", ""),
    ("what THING contains ", ""),
    ("which THING contains ", ""),
    ("where did i put ", ""),
    ("where did i save ", ""),
    ("where did i store ", ""),
    ("where did i keep ", ""),
    ("where do i keep ", ""),
    ("where have i put ", ""),
    ("where did ", " go"),
];
const THINGS: &[&str] = &["file", "folder", "directory", "place", "one"];
/// These may be about a town as well.
const PERHAPS: &[&str] = &["where is ", "where's ", "wheres ", "where are "];

/// What is looked for, and whether it can only be something on this computer.
pub fn asked(text: &str) -> Option<(String, bool)> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let low = low.trim().trim_end_matches(['?', '!', '.', ' ']);
    let low = [
        "hey paco ",
        "paco ",
        "ok ",
        "so ",
        "do you know ",
        "tell me ",
    ]
    .iter()
    .fold(low, |low, start| low.strip_prefix(start).unwrap_or(low));
    let named = |name: &str| {
        let mut name = name.trim();
        for start in [
            "the ", "my ", "that ", "our ", "folder ", "file ", "called ",
        ] {
            name = name.strip_prefix(start).unwrap_or(name);
        }
        for end in [" folder", " file", " directory", " at"] {
            name = name.strip_suffix(end).unwrap_or(name);
        }
        let name = name.trim_matches(['"', '\'']);
        (!name.is_empty() && name.split_whitespace().count() <= 6).then(|| name.to_string())
    };
    for (start, end) in CERTAIN {
        let things: &[&str] = if start.contains("THING") {
            THINGS
        } else {
            &[""]
        };
        for thing in things {
            let start = start.replace("THING", thing);
            let name = low
                .strip_prefix(start.as_str())
                .and_then(|rest| rest.strip_suffix(end));
            if let Some(name) = name.and_then(named) {
                return Some((name, true));
            }
        }
    }
    PERHAPS
        .iter()
        .find_map(|start| low.strip_prefix(start))
        .and_then(named)
        .map(|name| (name, false))
}

/// The place in words: "It's a folder, inside Finance in your home folder."
pub fn in_words(path: &Path, is_folder: bool, home: &Path) -> String {
    let what = if is_folder { "a folder" } else { "a file" };
    let Some(parent) = path.parent() else {
        return t!("whereis.its", what = what);
    };
    let Ok(inside) = parent.strip_prefix(home) else {
        return t!("whereis.its_in", what = what, parent = parent.display());
    };
    let mut folders: Vec<String> = inside
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    if folders.len() > 3 {
        return t!(
            "whereis.its_in",
            what = what,
            parent = paths::friendly(parent)
        );
    }
    if folders.is_empty() {
        return t!("whereis.its_right_in_your_home_folder", what = what);
    }
    folders.reverse();
    t!(
        "whereis.its_inside_in_your_home_folder",
        what = what,
        folders = folders.join(" in ")
    )
}

impl Assistant {
    /// `None` when there is nothing by that name.
    pub(super) fn where_is(
        &mut self,
        session: &mut Session,
        name: &str,
        certain: bool,
    ) -> Option<Reply> {
        let query = Query {
            words: name.split_whitespace().map(str::to_string).collect(),
            ..Query::default()
        };
        let mut hits = find::search(&self.parts.home, &query, 9);
        if !certain {
            // "Where is Lisbon" is only about a file when there is one. Two
            // words that a name begins with are no accident either: the price
            // list is "price list 2027.pdf".
            let several = name.contains(' ');
            let begins = |hit: &Hit| {
                let own = hit.path.file_name().unwrap_or_default().to_string_lossy();
                several && own.to_lowercase().starts_with(&name.to_lowercase())
            };
            hits.retain(|hit| hit.is_called(name) || begins(hit));
        }
        (!hits.is_empty()).then(|| self.these_places(session, &hits, name))
    }

    /// One place in words, or the ones it could be.
    pub(super) fn these_places(
        &mut self,
        session: &mut Session,
        hits: &[Hit],
        name: &str,
    ) -> Reply {
        session.results = hits
            .iter()
            .filter_map(|hit| {
                let text = super::engine::readable(&hit.path)?;
                Some(Evidence::new(paths::friendly(&hit.path), text))
            })
            .collect();
        let exact: Vec<&Hit> = hits.iter().filter(|hit| hit.is_called(name)).collect();
        let the_one = match (exact.as_slice(), hits) {
            ([one], _) => Some(*one),
            (_, [one]) => Some(one),
            _ => None,
        };
        let Some(one) = the_one else {
            let mut reply = Reply::say(match hits.len() {
                9 => t!("whereis.here_are_the_closest_ones").to_string(),
                n => t!("whereis.i_found", count = n),
            });
            for hit in hits {
                let path = paths::friendly(&hit.path);
                reply = reply.choice(path.clone(), format!("open {path}"));
            }
            return reply;
        };
        let path = paths::friendly(&one.path);
        let mut reply = Reply::say(in_words(&one.path, one.is_folder, &self.parts.home))
            .choice(t!("whereis.open", path = path), format!("open {path}"));
        if let Some(parent) = one.path.parent().filter(|_| !one.is_folder) {
            let parent = paths::friendly(parent);
            reply = reply.choice(
                t!("whereis.open_the_folder_its_in"),
                format!("open {parent}"),
            );
        }
        for hit in hits.iter().filter(|hit| hit.path != one.path).take(4) {
            let path = paths::friendly(&hit.path);
            reply = reply.choice(path.clone(), format!("open {path}"));
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_can_be_asked_for_in_many_ways() {
        for text in [
            "what file is recipes in?",
            "which folder is recipes in",
            "what folder has recipes",
            "which folder has recipes in it?",
            "where did I put recipes",
            "where did I put my recipes folder?",
            "where do i keep the recipes",
            "in which folder is recipes",
        ] {
            assert_eq!(asked(text), Some(("recipes".into(), true)), "{text}");
        }
        assert_eq!(asked("where is recipes"), Some(("recipes".into(), false)));
        assert_eq!(asked("what file is this"), None);
        assert_eq!(asked("what is a file"), None);
    }

    #[test]
    fn a_place_is_said_in_words() {
        let home = Path::new("/home/sam");
        let said = |path: &str, folder| in_words(&home.join(path), folder, home);
        assert_eq!(
            said("Finance/recipes", true),
            "It's a folder, inside Finance in your home folder."
        );
        assert_eq!(
            said("Documents/2024/a.pdf", false),
            "It's a file, inside 2024 in Documents in your home folder."
        );
        assert_eq!(said("a", true), "It's a folder, right in your home folder.");
    }
}
