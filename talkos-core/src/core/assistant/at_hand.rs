// ============================================================================
// File: talkos-core/src/core/assistant/at_hand.rs
// Module: At Hand (what "this" and "there" are)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands "move this there", "rename it" and "copy that to the stick".
//
//   - Why: people point at what is in front of them. So the files and folders
//     that were just opened, found, made or moved are kept in mind, the newest
//     last, for as long as TalkOS runs.
//   - Private: nothing of it is written down.
//   - How it fits in: other parts of the assistant note() what comes up. The
//     engine calls about_this() with each message that no earlier rule took.
//   - Limit: the last 12 places, and only those that still exist are used.
// ============================================================================

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::intent::{FileChange, Intent};
use super::reply::Reply;
use crate::core::paths;
use crate::t;
use std::path::{Path, PathBuf};

// How many places are kept in mind.
const KEPT: usize = 12;

// ============================================================================
// Initialization
// ============================================================================

/// The files and folders that came up lately.
#[derive(Debug, Default)]
pub(super) struct AtHand {
    /// The newest is last, and each is in it once.
    places: Vec<PathBuf>,
    /// Something was added since the last request.
    new: bool,
    /// How many times something came up.
    pub(super) came_up: usize,
}

impl AtHand {
    /// Puts a file or folder on top of the list. The oldest one goes when the
    /// list is full.
    pub(super) fn note(&mut self, path: &Path) {
        self.places.retain(|p| p != path);
        self.places.push(path.to_path_buf());
        if self.places.len() > KEPT {
            self.places.remove(0);
        }
        self.new = true;
        self.came_up += 1;
    }

    /// Whether something came up since this was last asked.
    ///
    /// Asking sets it back to no.
    pub(super) fn is_new(&mut self) -> bool {
        // take() returns the old value and leaves false in its place.
        std::mem::take(&mut self.new)
    }

    /// Returns the newest place that still exists and that `is` says yes to.
    pub(super) fn newest(&self, is: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        self.places
            .iter()
            .rev()
            .find(|p| p.exists() && is(p))
            .cloned()
    }
}

// ============================================================================
// Internal Helpers: Reading
// ============================================================================

/// What they point at, as far as their words tell.
#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    File,
    Folder,
    Either,
}

/// What should happen with it.
#[derive(Debug, Clone, PartialEq)]
enum Deed {
    /// Where to, in their words, or where they point.
    Move(Option<To>),
    Copy(Option<To>),
    /// The new name, when they said one.
    Rename(Option<String>),
    Trash,
}

/// Where it should go.
#[derive(Debug, Clone, PartialEq)]
enum To {
    There,
    Named(String),
}

/// What is asked for, when it is about something they point at.
///
/// Returns what to do and what kind of thing it is about. None when they do not
/// point at anything, or when the words mean something else, like "call it a
/// day".
fn understand(text: &str) -> Option<(Deed, What)> {
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    let words: Vec<&str> = text
        .split_whitespace()
        .filter(|w| {
            !["please", "just", "now", "can", "you", "could"].contains(&w.to_lowercase().as_str())
        })
        .collect();
    let low: Vec<String> = words
        .iter()
        .map(|w| w.trim_matches(',').to_lowercase())
        .collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let (deed, rest) = match low.split_first()? {
        (&"move", rest) | (&"put", rest) | (&"send", rest) | (&"stick", rest) | (&"drop", rest) => {
            ("move", rest)
        }
        (&"copy", rest) | (&"duplicate", rest) => ("copy", rest),
        (&"rename", rest) => ("rename", rest),
        (&"call", rest) | (&"name", rest) => ("rename", rest),
        (&"delete", rest) | (&"trash", rest) => ("trash", rest),
        (&"throw" | &"toss" | &"chuck", [what @ .., "away"]) => ("trash", what),
        (&"throw" | &"toss" | &"chuck", rest) => ("move", rest),
        _ => return None,
    };
    // The words in their own spelling are needed for names, so `from` finds the
    // same place in `words` that `rest` has in `low`.
    let away = low.last() == Some(&"away") && deed == "trash";
    let from = words.len() - rest.len() - usize::from(away);
    const FILES: &[&str] = &[
        "file", "document", "photo", "picture", "song", "video", "paper", "movie", "sheet", "one",
    ];
    const FOLDERS: &[&str] = &["folder", "directory"];
    let (what, used) = match rest {
        ["this" | "that" | "the", kind, ..] if FILES.contains(kind) => (What::File, 2),
        ["this" | "that" | "the", kind, ..] if FOLDERS.contains(kind) => (What::Folder, 2),
        ["this" | "that" | "it", ..] => (What::Either, 1),
        _ => return None,
    };
    let mut after = &rest[used..];
    // "Call it Holiday instead" isn't a name of two words.
    while let [name @ .., "instead" | "please" | "now" | "then"] = after {
        if name.is_empty() {
            break;
        }
        after = name;
    }
    let said = |skip: usize| words[from + used + skip..from + used + after.len()].join(" ");
    const TRASH: &[&str] = &["trash", "bin", "garbage", "rubbish"];
    let to_the_trash = after.last().is_some_and(|w| TRASH.contains(w))
        && after.len() <= 4
        && ["to", "in", "into"].contains(&after[0]);
    let deed = match (deed, after) {
        ("move", _) if to_the_trash => Deed::Trash,
        // "Delete it" is left to other readers, because "it" can be anything.
        // "Delete that" alone is not.
        ("trash", []) if what != What::Either || rest[0] != "it" => Deed::Trash,
        ("rename", []) => Deed::Rename(None),
        ("rename", ["to" | "as" | "into", _, ..]) => Deed::Rename(Some(said(1))),
        // "Call it lease", but "call it a day".
        ("rename", [first, ..]) if *first != "a" && low[0] != "rename" => {
            Deed::Rename(Some(said(0)))
        }
        ("move" | "copy", after) => {
            let to = match after {
                [] if deed == "move" && low[0] == "move" => None,
                ["there" | "here"] | ["in" | "into" | "to" | "over", "there" | "here" | "it"] => {
                    Some(To::There)
                }
                ["to" | "into" | "in" | "onto" | "on", "that" | "this" | "the", "folder"] => {
                    Some(To::There)
                }
                ["to" | "into" | "in" | "onto", _, ..] => Some(To::Named(said(1))),
                _ => return None,
            };
            // "Put that in bold" is no place, and is sorted out by looking.
            match deed {
                "move" => Deed::Move(to),
                _ => Deed::Copy(to),
            }
        }
        _ => return None,
    };
    Some((deed, what))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Files and folders that an answer names are in front of someone now.
    ///
    /// They come from the buttons of the answer that open something. Nothing is
    /// added when something was noted during this request already.
    pub(super) fn note_what_is_shown(&mut self, reply: &Reply) {
        if self.at_hand.is_new() {
            return;
        }
        let shown: Vec<PathBuf> = reply
            .choices
            .iter()
            .filter_map(|choice| choice.say.strip_prefix("open "))
            .filter(|place| place.starts_with(['~', '/']))
            .map(paths::expand_home)
            .collect();
        // The first of a list is the one on top.
        for path in shown.iter().rev() {
            self.at_hand.note(path);
        }
        self.at_hand.is_new();
    }

    /// "Move this there." `None` when it isn't about a file in front of them.
    ///
    /// It takes the newest thing that fits, and asks back when the new name or
    /// the folder is missing.
    pub(super) fn about_this(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let (deed, what) = understand(text)?;
        let to_a_folder = matches!(
            &deed,
            Deed::Move(Some(To::There)) | Deed::Copy(Some(To::There))
        );
        let thing = match what {
            What::File => self.at_hand.newest(Path::is_file),
            What::Folder => self.at_hand.newest(Path::is_dir),
            // With a folder to go to, it is the file.
            What::Either if to_a_folder => self
                .at_hand
                .newest(Path::is_file)
                .or_else(|| self.at_hand.newest(Path::is_dir)),
            What::Either => self.at_hand.newest(|_| true),
        };
        let Some(thing) = thing else {
            // "Copy that" is about words as well.
            let about_files =
                what != What::Either || to_a_folder || matches!(deed, Deed::Rename(None));
            return about_files.then(|| Reply::sorry(t!("at_hand.im_not_sure_which_file_you")));
        };
        let from = thing.to_string_lossy().into_owned();
        let shown = paths::friendly(&thing);
        let to = match &deed {
            Deed::Move(to) | Deed::Copy(to) => to.clone(),
            _ => None,
        };
        let folder = match to {
            Some(To::There) => {
                // "There" is another folder than the one it is in already.
                let own = thing.parent().map(Path::to_path_buf);
                self.at_hand
                    .newest(|p| p.is_dir() && p != thing && Some(p) != own.as_deref())
            }
            Some(To::Named(name)) => {
                let name = ["my ", "the "]
                    .iter()
                    .find_map(|w| {
                        name.to_lowercase()
                            .starts_with(w)
                            .then(|| name[w.len()..].to_string())
                    })
                    .unwrap_or(name);
                let name = name.strip_suffix(" folder").unwrap_or(&name);
                match self.folder(name).or_else(|| self.media_place(name)) {
                    Some(folder) => Some(folder),
                    // Words, and no place at all.
                    None if what == What::Either => return None,
                    None => {
                        return Some(Reply::missed(t!(
                            "at_hand.i_cant_find_a_folder_called",
                            name = name
                        )));
                    }
                }
            }
            None => None,
        };
        let change = match (deed, folder) {
            (Deed::Trash, _) => FileChange::Trash {
                what: from,
                folder: None,
                older_than_days: None,
            },
            (Deed::Rename(Some(name)), _) => {
                let name = name.trim_matches(['"', '\'']).to_string();
                if name.contains('/') {
                    return Some(Reply::sorry(t!("at_hand.a_name_cant_have_a_slash")));
                }
                FileChange::Move { from, to: name }
            }
            (Deed::Rename(None), _) => {
                session.pending = Some(Pending::Blank(format!("rename {shown} to ")));
                return Some(Reply::ask_back(t!(
                    "at_hand.what_should_be_called",
                    shown = shown
                )));
            }
            (Deed::Move(_), Some(folder)) => FileChange::Move {
                from,
                to: folder.to_string_lossy().into_owned(),
            },
            (Deed::Copy(_), Some(folder)) => FileChange::Copy {
                from,
                to: folder.to_string_lossy().into_owned(),
                except: None,
            },
            (deed, None) => {
                let verb = if matches!(deed, Deed::Move(_)) {
                    "move"
                } else {
                    "copy"
                };
                session.pending = Some(Pending::Blank(t!(
                    "at_hand.that_to",
                    verb = verb,
                    thing = kind_of(&thing)
                )));
                self.at_hand.note(&thing);
                let mut reply = Reply::ask_back(t!("at_hand.where_should_go", shown = shown));
                for name in ["Documents", "Desktop"] {
                    reply = reply.choice(name, name);
                }
                return Some(reply);
            }
        };
        Some(self.do_this(session, change, progress))
    }

    /// Carries out a change to files the usual way, so that it can be undone.
    fn do_this(
        &mut self,
        session: &mut Session,
        change: FileChange,
        progress: OnProgress,
    ) -> Reply {
        self.act(session, Intent::Files(change), progress)
    }
}

/// Returns "folder" or "file", for the question where it should go.
fn kind_of(thing: &Path) -> &'static str {
    if thing.is_dir() {
        "folder"
    } else {
        "file"
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks what is read from words that point, and which ones are left
    /// alone.
    #[test]
    fn pointing_is_understood() {
        let named = |name: &str| Some(To::Named(name.to_string()));
        for (said, deed, what) in [
            ("move this there", Deed::Move(Some(To::There)), What::Either),
            (
                "put it in there please",
                Deed::Move(Some(To::There)),
                What::Either,
            ),
            (
                "can you move that file to my Taxes folder",
                Deed::Move(named("my Taxes folder")),
                What::File,
            ),
            (
                "copy that to the stick",
                Deed::Copy(named("the stick")),
                What::Either,
            ),
            ("rename this", Deed::Rename(None), What::Either),
            (
                "rename it to Lease 2026",
                Deed::Rename(Some("Lease 2026".into())),
                What::Either,
            ),
            (
                "call it Lease",
                Deed::Rename(Some("Lease".into())),
                What::Either,
            ),
            ("throw that file away", Deed::Trash, What::File),
            ("move it", Deed::Move(None), What::Either),
        ] {
            assert_eq!(understand(said), Some((deed, what)), "{said}");
        }
        for said in [
            "copy that",
            "delete it",
            "call it a day",
            "move the dock there",
            "put it on",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }
}

// END OF FILE
