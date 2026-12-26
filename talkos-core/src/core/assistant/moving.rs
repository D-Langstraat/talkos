//! "Send a.txt to the home folder", "stick the one on the desktop in papers".
//!
//! People have many words for moving a thing, and hardly any of them says it
//! alone. What says it is the rest: something that really is on this computer,
//! and a place that really is there. Both are looked up before anything is
//! taken for a move. "Send it to Maya" names no place, and stays with sending.

use std::path::{Path, PathBuf};

use super::engine::{Assistant, OnProgress, Session};
use super::intent::{FileChange, Intent};
use super::reply::Reply;
use super::understand::kind_of;
use crate::core::paths;
use crate::t;

/// How many are named when it isn't clear which.
const NAMED: usize = 8;

/// These carry something from one place to another.
const CARRIES: &[&str] = &[
    "move",
    "send",
    "put",
    "stick",
    "throw",
    "drop",
    "toss",
    "chuck",
    "shove",
    "stash",
    "pop",
    "dump",
    "get",
    "bring",
    "take",
    "transfer",
    "shift",
    "relocate",
    "place",
    "park",
    "slide",
    "drag",
    "shoot",
    "ship",
    "carry",
    "transport",
    "tuck",
    "stuff",
    "store",
    "file",
    "lob",
    "sling",
    "fling",
    "plop",
    "pull",
    "push",
    "haul",
    "lay",
    "set",
    "want",
    "need",
    "keep",
    "grab",
    "pick",
];

/// These do something else with a file, also where a place is named.
const ELSE: &[&str] = &[
    "copy",
    "duplicate",
    "save",
    "open",
    "show",
    "find",
    "search",
    "look",
    "print",
    "link",
    "zip",
    "compress",
    "pack",
    "extract",
    "unzip",
    "unpack",
    "rename",
    "call",
    "name",
    "delete",
    "remove",
    "trash",
    "erase",
    "read",
    "write",
    "create",
    "make",
    "add",
    "play",
    "sync",
    "back",
    "backup",
    "compare",
    "share",
    "email",
    "mail",
    "install",
    "download",
    "restore",
    "paste",
    "convert",
    "sort",
    "list",
    "explain",
    "describe",
    "edit",
    "change",
    "turn",
    "pin",
    "say",
    "tell",
    "count",
];

/// A question, and nothing to do.
const ASKS: &[&str] = &[
    "how", "why", "what", "what's", "where", "where's", "when", "who", "which", "is", "are", "was",
    "were", "did", "does", "do", "has", "have", "had", "don't", "never", "if",
];

const BEFORE: &[&str] = &[
    "no",
    "nope",
    "nah",
    "not",
    "wait",
    "actually",
    "ok",
    "okay",
    "please",
    "can",
    "could",
    "would",
    "will",
    "you",
    "paco",
    "hey",
    "hi",
    "just",
    "and",
    "then",
    "now",
    "so",
    "well",
    "um",
    "uh",
    "i",
    "i'd",
    "like",
    "to",
    "let's",
    "go",
    "ahead",
    "kindly",
    "sorry",
    "oh",
    "yes",
    "yeah",
    "instead",
    "mind",
    "quickly",
    "assistant",
    "computer",
    "buddy",
    "there",
];

const AFTER: &[&str] = &[
    "please",
    "now",
    "instead",
    "then",
    "thanks",
    "thank",
    "you",
    "for",
    "me",
    "paco",
    "ok",
    "okay",
    "again",
    "too",
    "immediately",
    "directly",
    "quickly",
];

/// The words of a request that carries something somewhere, before anything of
/// it was looked up.
#[derive(Debug, Clone, PartialEq)]
struct Told {
    /// It starts with a no.
    corrects: bool,
    /// They used a word that carries things.
    sure: bool,
    /// It stays where it is as well.
    copies: bool,
    what: What,
    to: String,
}

#[derive(Debug, Clone, PartialEq)]
enum What {
    Named(String),
    /// "The one on the desktop", "that blue picture in Downloads".
    Described {
        words: Vec<String>,
        place: Option<String>,
    },
}

fn low(word: &str) -> String {
    word.trim_matches(|c: char| ",;:!?\"'\u{201c}\u{201d}".contains(c))
        .trim_end_matches('.')
        .to_lowercase()
        .replace('\u{2019}', "'")
}

/// "My documents folder" is called documents.
fn bare_place(words: &[&str]) -> String {
    let mut words = words;
    while let [first, rest @ ..] = words {
        if rest.is_empty() || !["the", "my", "your", "our", "that", "this"].contains(&&*low(first))
        {
            break;
        }
        words = rest;
    }
    if let [name @ .., last] = words {
        let kinds = ["folder", "directory", "subfolder", "area", "section"];
        if !name.is_empty() && kinds.contains(&&*low(last)) {
            words = name;
        }
    }
    let name = words.join(" ");
    name.trim_matches(|c: char| ",;!?\"'\u{201c}\u{201d}".contains(c))
        .trim_end_matches('.')
        .to_string()
}

/// The request, as long as `is_a_place` knows where to.
fn read(text: &str, is_a_place: impl Fn(&str) -> bool) -> Option<Told> {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > 24 {
        return None;
    }
    let corrects = ["no", "nope", "nah", "not"].contains(&low(words.first()?).as_str());
    if ASKS.contains(&low(words[0]).as_str()) {
        return None;
    }
    while words
        .first()
        .is_some_and(|w| BEFORE.contains(&low(w).as_str()))
    {
        words.remove(0);
    }
    while words
        .last()
        .is_some_and(|w| AFTER.contains(&low(w).as_str()))
    {
        words.pop();
    }
    // "I need to transfer it" says what in the word after.
    while words.len() > 3
        && ["need", "want"].contains(&low(words[0]).as_str())
        && low(words[1]) == "to"
    {
        words.drain(..2);
    }
    let verb = low(words.first()?);
    let copies = ["copy", "duplicate"].contains(&verb.as_str());
    if ASKS.contains(&verb.as_str()) || !copies && ELSE.contains(&verb.as_str()) {
        return None;
    }
    const INTO: &[&str] = &[
        "to", "in", "into", "onto", "on", "inside", "under", "within",
    ];
    // The earliest word after which all the rest is a place.
    let (at, to) = (2..words.len().saturating_sub(1).max(2))
        .chain([words.len().saturating_sub(2)])
        .filter(|at| *at >= 2 && *at + 1 < words.len())
        .filter(|at| INTO.contains(&low(words[*at]).as_str()))
        .map(|at| (at, bare_place(&words[at + 1..])))
        .find(|(_, to)| is_a_place(to))?;
    let mut thing = &words[1..at];
    // "Get it over to", "and move it to": said once is enough.
    loop {
        let lows: Vec<String> = thing.iter().map(|w| low(w)).collect();
        let lows: Vec<&str> = lows.iter().map(String::as_str).collect();
        thing = match lows.as_slice() {
            [_, .., "over" | "back" | "up" | "down" | "out" | "and" | "then" | "somewhere" | "away"
            | "moved" | "shifted" | "placed" | "sent" | "put" | "transferred" | "relocated"
            | "to" | "go"] => &thing[..thing.len() - 1],
            [_, .., verb, "it" | "that" | "this"] if CARRIES.contains(verb) => {
                &thing[..thing.len() - 2]
            }
            _ => break,
        };
    }
    let told = |what| Told {
        corrects,
        sure: copies || CARRIES.contains(&verb.as_str()),
        copies,
        what,
        to,
    };
    let lows: Vec<String> = thing.iter().map(|w| low(w)).collect();
    let lows: Vec<&str> = lows.iter().map(String::as_str).collect();
    let from = lows
        .iter()
        .rposition(|w| ["on", "in", "from", "at", "inside", "under"].contains(w));
    let (own, place) = match from {
        Some(from) if from > 0 && from + 1 < thing.len() => {
            let place = bare_place(&thing[from + 1..]);
            match is_a_place(&place) {
                true => (from, Some(place)),
                false => (thing.len(), None),
            }
        }
        _ => (thing.len(), None),
    };
    // "The file called a.txt" is a.txt.
    let called = lows[..own]
        .iter()
        .position(|w| ["called", "named"].contains(w))
        .filter(|at| *at + 1 < own && lows[..*at].iter().any(|w| ["file", "document"].contains(w)));
    if let Some(at) = called {
        let name = thing[at + 1..own].join(" ");
        let name = name.trim_matches(|c: char| ",\"'\u{201c}\u{201d}".contains(c));
        return Some(told(match place {
            Some(_) => What::Described {
                words: vec![name.to_lowercase()],
                place,
            },
            None => What::Named(name.to_string()),
        }));
    }
    let own_words = match lows[..own].split_first()? {
        (&("the" | "that" | "this" | "my" | "only"), rest) if !rest.is_empty() => rest,
        _ if place.is_some() && lows[..own] == ["that"] => &["one"][..],
        (
            &("it" | "that" | "this" | "them" | "those" | "these" | "me" | "everything" | "all"),
            _,
        ) => {
            return None;
        }
        _ => &lows[..own],
    };
    let points = own_words.iter().any(|w| {
        ["one", "file", "folder", "thing", "document"].contains(w) || kind_of(w).is_some()
    });
    let named = own_words.iter().any(|w| w.contains('.'));
    let what = if points && !named {
        // Only what tells it from the others.
        let words = own_words
            .iter()
            .filter(|w| {
                ![
                    "one",
                    "thing",
                    "only",
                    "other",
                    "is",
                    "that's",
                    "of",
                    "the",
                    "a",
                    "that",
                    "my",
                    "called",
                    "named",
                    "about",
                    "with",
                    "its",
                    "current",
                    "spot",
                    "moved",
                    "shifted",
                    "placed",
                    "taken",
                    "sent",
                    "transferred",
                    "whole",
                    "from",
                ]
                .contains(w)
            })
            .map(ToString::to_string)
            .collect();
        What::Described { words, place }
    } else {
        let skip = own - own_words.len();
        let name = thing[skip..own].join(" ");
        let name = name.trim_matches(|c: char| ",\"'\u{201c}\u{201d}".contains(c));
        match place {
            Some(place) => What::Described {
                words: vec![name.to_lowercase()],
                place: Some(place),
            },
            None => What::Named(name.to_string()),
        }
    };
    Some(told(what))
}

/// Whether these words fit something that is there.
fn fits(path: &Path, words: &[String]) -> bool {
    let name = name_of(path).to_lowercase();
    words
        .iter()
        .all(|word| match (word.as_str(), kind_of(word)) {
            ("folder", _) => path.is_dir(),
            ("file", _) => path.is_file(),
            ("text", _) => path.extension().is_some_and(|e| e == "txt" || e == "md"),
            (end, _)
                if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(end)) =>
            {
                true
            }
            (_, Some(kind)) => kind.fits(path) || name.contains(word.as_str()),
            _ => name.contains(word.as_str()),
        })
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// "Letter" for `Letter.odt`, or the whole of it.
fn is_the_name(path: &Path, said: &str) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    name_of(path).eq_ignore_ascii_case(said) || stem.eq_ignore_ascii_case(said)
}

pub(super) fn has_an_ending(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, end)| {
        !stem.is_empty() && (1..=5).contains(&end.len()) && end.chars().all(char::is_alphanumeric)
    })
}

impl Assistant {
    /// Moves what they name or describe. `None` when nothing real was named,
    /// or no place.
    pub(super) fn move_what_is_there(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let told = read(text, |place| self.known_place(place).is_some())?;
        let to = self.known_place(&told.to)?;
        let found = match &told.what {
            What::Named(name) => self.really_called(name),
            What::Described { words, place: None } => {
                // "That file", "the one": what is being talked about. Else
                // what lies where people see it.
                match self.at_hand.newest(|path| fits(path, words)) {
                    Some(newest) => vec![newest],
                    None if words.iter().all(|w| w == "file") => return None,
                    None => self.in_plain_sight(words),
                }
            }
            What::Described {
                words,
                place: Some(place),
            } => {
                let folder = self.known_place(place)?;
                let there = shown_in(&folder);
                let mut fitting: Vec<PathBuf> =
                    there.into_iter().filter(|p| fits(p, words)).collect();
                if fitting.is_empty() {
                    return told.sure.then(|| {
                        let place = paths::friendly(&folder);
                        Reply::missed(t!("moving.nothing_like_that_there", place = place))
                    });
                }
                // The name was said before, and only the place was missing.
                let said: Vec<PathBuf> = fitting
                    .iter()
                    .filter(|path| self.came_up_lately(&name_of(path)))
                    .cloned()
                    .collect();
                if !said.is_empty() {
                    fitting = said;
                }
                fitting
            }
        };
        let is_a_file_name = matches!(&told.what, What::Named(name) if has_an_ending(name));
        let clear = is_a_file_name || matches!(&told.what, What::Described { .. });
        // A word that happens to be a file as well: "put music on the desktop".
        if found.is_empty() || !clear && (!told.sure || self.knows(text)) {
            return None;
        }
        let asks = |path: &Path| {
            let (what, to) = (paths::friendly(path), paths::friendly(&to));
            let verb = if told.copies { "copy " } else { "move " };
            [verb, &what, " to ", &to].concat()
        };
        let [one] = found.as_slice() else {
            let mut ask = Reply::ask_back(t!("moving.which_one"));
            for path in found.iter().take(NAMED) {
                ask = ask.choice(paths::friendly(path), asks(path));
            }
            return Some(ask);
        };
        if !told.sure {
            let (what, place) = (paths::friendly(one), paths::friendly(&to));
            let ask = Reply::ask_back(t!("moving.should_i", what = what, place = place));
            return Some(ask.choice(t!("engine.yes_do_that"), asks(one)));
        }
        // The first one was the wrong one, so it goes back.
        let wrong = told.corrects
            && self.before.as_ref().is_some_and(|before| {
                before.changed && read(&before.text, |p| self.known_place(p).is_some()).is_some()
            });
        let back = wrong && self.do_put_back(1, None).ok;
        if !one.exists() {
            return None;
        }
        if one.parent() == Some(to.as_path()) {
            let (what, place) = (name_of(one), paths::friendly(&to));
            return Some(Reply::say(t!(
                "moving.already_there",
                what = what,
                place = place
            )));
        }
        let from = one.to_string_lossy().into_owned();
        let to = to.to_string_lossy().into_owned();
        let change = match told.copies {
            true => FileChange::Copy {
                from,
                to,
                except: None,
            },
            false => FileChange::Move { from, to },
        };
        let mut reply = self.act(session, Intent::Files(change), progress);
        if back {
            reply.text = t!("meant.i_took_the_first_one_back", text = reply.text);
        }
        Some(reply)
    }

    /// A folder by its real name. A few letters of one are no place here.
    fn known_place(&self, said: &str) -> Option<PathBuf> {
        let low = said.to_lowercase();
        if let Some(known) = self.known_folder(&low) {
            return Some(known);
        }
        if low.starts_with(['~', '/']) {
            return Some(paths::expand_home(said)).filter(|p| p.is_dir());
        }
        let found = self.folder(said)?;
        name_of(&found).eq_ignore_ascii_case(said).then_some(found)
    }

    /// What fits these words at the top of the folders everybody has. "The
    /// desktop picture" says itself where.
    fn in_plain_sight(&self, words: &[String]) -> Vec<PathBuf> {
        let in_it = words.iter().position(|w| {
            let kind = kind_of(w).is_some() || w == "folder";
            !kind && self.known_folder(w).is_some()
        });
        let mut words = words.to_vec();
        let folders = match in_it {
            Some(at) if words.len() > 1 => vec![words.remove(at)],
            _ => ["home", "desktop", "documents", "downloads", "pictures"]
                .map(String::from)
                .to_vec(),
        };
        let fitting: Vec<PathBuf> = folders
            .iter()
            .filter_map(|name| self.known_folder(name))
            .flat_map(|folder| shown_in(&folder))
            .filter(|path| fits(path, &words))
            .collect();
        match fitting.len() {
            0..=NAMED => fitting,
            _ => Vec::new(),
        }
    }

    /// Everything of theirs with exactly this name.
    fn really_called(&self, name: &str) -> Vec<PathBuf> {
        if name.starts_with(['~', '/']) {
            return Some(paths::expand_home(name))
                .filter(|p| p.exists())
                .into_iter()
                .collect();
        }
        // On the desktop and at the top is where people see things.
        let near: Vec<PathBuf> = [Some(self.parts.home.clone()), self.known_folder("desktop")]
            .into_iter()
            .flatten()
            .flat_map(|folder| shown_in(&folder))
            .filter(|path| is_the_name(path, name))
            .collect();
        let mut found = near;
        for hit in self.files_with_words(name) {
            if is_the_name(&hit.path, name) && !found.contains(&hit.path) {
                found.push(hit.path);
            }
        }
        // The whole name beats the name without its ending.
        if found.iter().any(|p| name_of(p).eq_ignore_ascii_case(name)) {
            found.retain(|p| name_of(p).eq_ignore_ascii_case(name));
        }
        found
    }

    /// Whether this name came up in what was said last.
    fn came_up_lately(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        let last = self.turns.iter().rev().take(6);
        last.into_iter()
            .any(|turn| turn.text.to_lowercase().contains(&name))
    }

    /// A guess that leaves out a file they named, or which desktop they said,
    /// isn't what they meant.
    pub(super) fn leaves_out_a_name(&self, text: &str, guess: &str) -> bool {
        if super::sense::opens_instead(text, guess) {
            return true;
        }
        let guess = guess.to_lowercase();
        let said: Vec<String> = text.split_whitespace().map(low).collect();
        let a_number = said.windows(2).find_map(|pair| {
            let place = ["desktop", "workspace"].contains(&pair[0].as_str());
            (place && pair[1].parse::<u32>().is_ok()).then(|| pair[1].clone())
        });
        if a_number.is_some_and(|n| !guess.split_whitespace().any(|w| w == n)) {
            return true;
        }
        text.split_whitespace()
            .map(low)
            .filter(|word| has_an_ending(word) && word.chars().any(char::is_alphabetic))
            .any(|word| !guess.contains(&word) && !self.really_called(&word).is_empty())
    }
}

/// What someone sees in this folder.
fn shown_in(folder: &Path) -> Vec<PathBuf> {
    let mut there: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect();
    there.sort();
    there
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(name: &str) -> bool {
        ["home", "desktop", "documents", "old bills"].contains(&name.to_lowercase().as_str())
    }

    #[test]
    fn what_goes_where() {
        let named = |name: &str| What::Named(name.to_string());
        let there = |words: &[&str], place: &str| What::Described {
            words: words.iter().map(ToString::to_string).collect(),
            place: Some(place.to_string()),
        };
        for (said, what, to) in [
            (
                "send oven.pdf to the home folder",
                named("oven.pdf"),
                "home",
            ),
            (
                "could you stick oven.pdf in my old bills folder please",
                named("oven.pdf"),
                "old bills",
            ),
            (
                "no, chuck the one on the desktop and move it to documents",
                there(&[], "desktop"),
                "documents",
            ),
            (
                "get that green picture from the desktop over to documents",
                there(&["green", "picture"], "desktop"),
                "documents",
            ),
            (
                "yeet Oven Plan.pdf into documents",
                named("Oven Plan.pdf"),
                "documents",
            ),
        ] {
            let told = read(said, places).unwrap_or_else(|| panic!("{said}"));
            assert_eq!(
                (told.what, told.to.to_lowercase().as_str()),
                (what, to),
                "{said}"
            );
        }
        for other in [
            "send it to Maya",
            "send oven.pdf to Maya",
            "is oven.pdf in documents",
            "open oven.pdf in documents",
            "take me to the desktop",
            "put it on the desktop",
            "move everything to documents",
        ] {
            assert_eq!(read(other, places), None, "{other}");
        }
    }
}
