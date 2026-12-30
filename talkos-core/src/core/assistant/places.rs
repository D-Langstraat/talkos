// ============================================================================
// File: talkos-core/src/core/assistant/places.rs
// Module: Places (trash, recent files, network, folders)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Hears wishes about places that have a window of their own: the trash,
// recent and starred files, the network and the usual folders.
//
//   - The verb decides: "open the trash" opens it, also when it is empty, and
//     only a question about it gets an answer in the chat.
//   - How it fits: the engine calls understand(). It opens a place with
//     open_place() from here. Showing and emptying the trash is other code.
//   - Careful by design: one word that is not known here, and the sentence is
//     left to others. "Open garbage collection in java" is no trash can.
//   - Limit: only English sentences are understood.
// ============================================================================

use super::browser::without_politeness;
use super::engine::Assistant;
use super::reply::Reply;

// ============================================================================
// Public API
// ============================================================================

/// A place that the file manager can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Trash,
    Recent,
    Starred,
    Network,
    /// One of the usual folders, by the name that names.rs has for it.
    Folder(&'static str),
}

/// What the user wants with such a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Open(Place),
    WhatIsInTheTrash,
    EmptyTheTrash,
    /// Something went that should not have.
    LostAFile,
}

/// Longer names first where one is in the other.
///
/// The first one that is found wins.
const NAMES: &[(&str, Place)] = &[
    ("trash can", Place::Trash),
    ("trash bin", Place::Trash),
    ("trashcan", Place::Trash),
    ("trash", Place::Trash),
    ("recycle bin", Place::Trash),
    ("recycling bin", Place::Trash),
    ("waste basket", Place::Trash),
    ("wastebasket", Place::Trash),
    ("waste bin", Place::Trash),
    ("rubbish bin", Place::Trash),
    ("rubbish", Place::Trash),
    ("garbage can", Place::Trash),
    ("garbage", Place::Trash),
    ("deleted files", Place::Trash),
    ("deleted items", Place::Trash),
    ("bin", Place::Trash),
    ("recently used files", Place::Recent),
    ("recently opened files", Place::Recent),
    ("files used recently", Place::Recent),
    ("files opened recently", Place::Recent),
    ("recent files", Place::Recent),
    ("recent documents", Place::Recent),
    ("recents", Place::Recent),
    // The way Files has it beside the others.
    ("recent", Place::Recent),
    ("starred files", Place::Starred),
    ("starred", Place::Starred),
    ("favorite files", Place::Starred),
    ("shared network folders", Place::Network),
    ("network folders", Place::Network),
    ("network folder", Place::Network),
    ("network drives", Place::Network),
    ("network places", Place::Network),
    ("network locations", Place::Network),
    ("computers on the network", Place::Network),
];

/// Verbs that ask for a window. A few come in pairs with a small word: "bring
/// up", "go to".
const OPENS: &[&str] = &[
    "open", "opens", "launch", "bring", "pull", "go", "take", "start", "load", "pop", "view",
    "show", "see", "look", "give", "display", "reopen",
];
/// Around a verb and a place, saying nothing more.
const SMALL: &[&str] = &[
    "up",
    "to",
    "the",
    "my",
    "a",
    "me",
    "us",
    "for",
    "let",
    "i",
    "want",
    "need",
    "would",
    "like",
    "wanna",
    "at",
    "into",
    "in",
    "with",
    "again",
    "now",
    "back",
    "just",
    "all",
    "of",
    "window",
    "folder",
    "folders",
    "menu",
    "directory",
    "view",
    "icon",
    "app",
    "please",
    "it",
    "and",
    "you",
    "can",
    "could",
    "is",
    "are",
    "that",
    "where",
    "have",
    "get",
    "id",
    "i'd",
];
/// Words of a question. With one of these, nothing is opened.
const ASKS: &[&str] = &[
    "what",
    "what's",
    "whats",
    "which",
    "how",
    "is",
    "are",
    "anything",
    "something",
    "list",
    "tell",
    "does",
    "did",
    "do",
    "any",
    "contents",
    "content",
    "count",
    "many",
];
/// Verbs for emptying the trash. They count only as the first word that is
/// left.
const EMPTIES: &[&str] = &["empty", "clear", "clean", "purge", "flush"];
/// What somebody did to a file that is gone now.
const WENT: &[&str] = &[
    "deleted", "delete", "threw", "throw", "thrown", "trashed", "erased", "removed", "binned",
];
/// Words that show that it was not on purpose, or that the file is wanted back.
const REGRETS: &[&str] = &[
    "back",
    "accident",
    "accidentally",
    "accidently",
    "mistake",
    "wrong",
    "oops",
    "undelete",
    "recover",
    "restore",
    "mistakenly",
    "unintentionally",
];

/// Finds out what the user wants with the trash or another place.
///
/// `text` is what was typed. None means that it is about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let low = without_politeness(low.trim_end_matches(['.', '!', '?', ' ']));
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let has = |some: &[&str]| words.iter().any(|w| some.contains(w));
    // "I deleted a file by accident", without saying which.
    let mine = words.contains(&"i") && has(WENT);
    let unnamed = has(&[
        "file",
        "files",
        "something",
        "thing",
        "things",
        "stuff",
        "document",
    ]);
    // A dot looks like the name of a file, and then it is known which one went.
    // That is a job for other code.
    if mine && unnamed && has(REGRETS) && !low.contains('.') {
        return Some(Wish::LostAFile);
    }
    if mine && words[0].starts_with("what") && words.len() <= 6 {
        return Some(Wish::WhatIsInTheTrash);
    }

    // "The files I used recently" becomes "files used recently", which is a
    // name in the list. Politeness and commas are already gone.
    let told = low
        .replace(" i used ", " used ")
        .replace(" i opened ", " opened ");
    let words: Vec<&str> = told.split_whitespace().collect();
    let (place, at, end) = place_in(&words)?;
    let rest: Vec<&str> = words[..at].iter().chain(&words[end..]).copied().collect();
    let has = |some: &[&str]| rest.iter().any(|w| some.contains(w));
    let only = |some: &[&[&str]]| {
        rest.iter()
            .all(|w| SMALL.contains(w) || some.iter().any(|kind| kind.contains(w)))
    };
    if place == Place::Trash {
        let first = rest.first().copied().unwrap_or_default();
        if EMPTIES.contains(&first) && only(&[EMPTIES, &["out"]]) {
            return Some(Wish::EmptyTheTrash);
        }
        // "What is in the trash" has "in" before the place. "Put it in the
        // trash" is an order for a file and not a question.
        let inside = at > 1 && words[..at].contains(&"in") && !words.contains(&"put");
        let asks = has(ASKS) && !(rest.len() == 1 && rest[0] == "is");
        if asks && (inside || has(EMPTIES) || has(&["contents", "content", "full"])) {
            let known = [
                ASKS,
                OPENS,
                EMPTIES,
                &[
                    "there", "there's", "full", "stuff", "things", "files", "left", "still",
                    "right",
                ],
            ];
            return only(&known).then_some(Wish::WhatIsInTheTrash);
        }
    }
    // "Is that in the trash?" is not for opening it.
    if has(ASKS) || !only(&[OPENS]) {
        return None;
    }
    let opens = has(OPENS) || has(&["window"]) || has(&["want"]);
    opens.then_some(Wish::Open(place))
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Finds the first known place in `words`. Returns it with the position where
/// its name starts and the position behind its end, or None.
fn place_in(words: &[&str]) -> Option<(Place, usize, usize)> {
    for (name, place) in NAMES {
        let name: Vec<&str> = name.split(' ').collect();
        if let Some(at) = words.windows(name.len()).position(|some| some == name) {
            return Some((*place, at, at + name.len()));
        }
    }
    // The usual ones are called a folder here. Without that word, "show me my
    // downloads" may as well be for a list.
    let at = words
        .windows(2)
        .position(|two| matches!(two[1], "folder" | "directory" | "window"))?;
    // A word of three letters or less is too short to tell which folder it
    // means.
    let folder = super::names::folder_named(words[at]).filter(|_| words[at].len() > 3)?;
    Some((Place::Folder(folder), at, at + 2))
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Opens the window of `place` and returns the reply. None when it is a
    /// folder that this computer does not have.
    pub(super) fn open_place(&mut self, place: Place) -> Option<Reply> {
        let (name, target) = match place {
            Place::Folder(folder) => return self.open_named_folder(folder),
            // Addresses like "trash:///" are understood by the file manager of
            // Ubuntu.
            Place::Trash => ("the trash", "trash:///"),
            Place::Recent => ("your recent files", "recent:///"),
            Place::Starred => ("your starred files", "starred:///"),
            Place::Network => ("the network folders", "network:///"),
        };
        Some(self.launch_target(name, target))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that the verb decides between opening, asking and emptying, and
    /// that sentences about other things are left alone.
    #[test]
    fn the_verb_decides() {
        for (said, wish) in [
            ("open trash", Some(Wish::Open(Place::Trash))),
            ("what is in the trash", Some(Wish::WhatIsInTheTrash)),
            ("show me what's in the trash", Some(Wish::WhatIsInTheTrash)),
            ("empty the trash", Some(Wish::EmptyTheTrash)),
            ("put notes.txt in the trash", None),
            ("restore notes.txt from the trash", None),
            ("trash the old notes", None),
            ("when is the garbage collected", None),
            ("open garbage collection in java", None),
            ("remind me to take out the trash", None),
            ("i deleted notes.txt by accident", None),
            ("open recent.txt", None),
            ("open recent", Some(Wish::Open(Place::Recent))),
            ("open the most recent", None),
            ("open my recent photos", None),
            ("open starred", Some(Wish::Open(Place::Starred))),
        ] {
            assert_eq!(understand(said), wish, "{said}");
        }
    }
}

// END OF FILE
