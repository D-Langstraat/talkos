// ============================================================================
// File: talkos-core/src/core/assistant/names.rs
// Module: Names (of things and of the usual folders)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Two things about names: where a name in a sentence ends, and which usual
// folder a name alone means.
//
//   - "Home", "downloads", "trash": only a name, like in a search box, and it
//     opens.
//   - "Call it Repairs for me so I can sort my bills": the name is Repairs.
//     The code that makes, moves and renames files asks here for that.
//   - Limit: the word lists are English.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::text::is_typo_of;

// ============================================================================
// Public API: Names in a Sentence
// ============================================================================

/// Returns the name at the beginning of what was said. "Repairs for me so I
/// can sort my bills" is called Repairs: people go on talking after a name,
/// and a name ends where that starts. A name in quotes is returned whole.
pub(super) fn only_the_name(said: &str) -> String {
    const ENDS: &[&str] = &[
        "so", "because", "since", "cause", "cos", "please", "yeah", "um", "uh", "okay", "ok",
        "thanks", "which", "where", "whenever", "as",
    ];
    const GOES_ON: &[&str] = &[
        "then", "open", "put", "save", "show", "make", "also", "move", "i", "it", "tell", "let",
        "please", "place", "add",
    ];
    let quoted = said.trim_start().starts_with(['"', '\u{201c}']);
    let words: Vec<&str> = said.split_whitespace().collect();
    let plain = |i: usize| -> String {
        let word: Option<&&str> = words.get(i);
        word.map_or(String::new(), |w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
    };
    let end = (0..words.len()).find_map(|i| {
        let (word, next) = (plain(i), plain(i + 1));
        let stops = i > 0
            && (ENDS.contains(&word.as_str())
                || word == "for" && ["me", "us", "it"].contains(&next.as_str())
                || word == "you" && next == "know"
                || word == "and" && GOES_ON.contains(&next.as_str()));
        if stops {
            return Some(i);
        }
        words[i].ends_with([',', ';']).then_some(i + 1)
    });
    match end.filter(|_| !quoted) {
        Some(end) => words[..end]
            .join(" ")
            .trim_end_matches([',', ';'])
            .to_string(),
        None => said.trim().to_string(),
    }
}

/// Whether the rest of a sentence can be the name of something.
///
/// Said with "called", or in quotes, anything is a name, and nobody has to ask
/// here. Otherwise a name is a few words that name a thing, and no talk about
/// one: "to the list you can see".
pub(super) fn reads_like_a_name(name: &str) -> bool {
    const LEADS_ON: &[&str] = &[
        "to", "where", "that", "which", "so", "if", "when", "from", "with", "of", "by", "as",
        "because", "into", "about", "like", "than", "and", "or",
    ];
    const TALKS: &[&str] = &[
        "i",
        "i'm",
        "you",
        "we",
        "they",
        "he",
        "she",
        "it",
        "me",
        "us",
        "them",
        "can",
        "could",
        "would",
        "should",
        "will",
        "want",
        "need",
        "see",
        "is",
        "are",
        "was",
        "were",
        "am",
        "be",
        "have",
        "has",
        "had",
        "do",
        "does",
        "did",
        "put",
        "keep",
        "think",
        "found",
        "said",
        "something",
        "anything",
        "somewhere",
    ];
    let low = name.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low.split_whitespace().collect();
    let first = words.first().copied().unwrap_or_default();
    // "It" is a film, and "To do" a folder.
    let short = words.len() <= 2 && !words.iter().all(|w| TALKS.contains(w));
    short
        || words.len() <= 6
            && !LEADS_ON.contains(&first)
            && !words.iter().any(|w| TALKS.contains(w))
}

// ============================================================================
// Public API: The Usual Folders
// ============================================================================

/// What people call the usual folders, and the name that TalkOS has for each.
const FOLDERS: &[(&str, &str)] = &[
    ("home", "home"),
    ("home folder", "home"),
    ("home directory", "home"),
    ("~", "home"),
    ("downloads", "downloads"),
    ("download", "downloads"),
    ("dl", "downloads"),
    ("documents", "documents"),
    ("document", "documents"),
    ("docs", "documents"),
    ("desktop", "desktop"),
    ("pictures", "pictures"),
    ("picture", "pictures"),
    ("photos", "pictures"),
    ("images", "pictures"),
    ("pics", "pictures"),
    ("music", "music"),
    ("songs", "music"),
    ("videos", "videos"),
    ("movies", "videos"),
    ("trash", "trash"),
    ("trash can", "trash"),
    ("trash bin", "trash"),
    ("recycle bin", "trash"),
    ("wastebasket", "trash"),
    ("rubbish", "trash"),
];

/// Returns the usual folder that a name alone means, or None. It may have a
/// slip of the finger in it, and "please" or "folder" after it.
pub(super) fn folder_named(text: &str) -> Option<&'static str> {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let low = low.trim_end_matches(" please");
    let name = ["go to ", "the ", "my "]
        .iter()
        .fold(low, |said, start| said.strip_prefix(start).unwrap_or(said));
    let name = name.strip_suffix(" folder").unwrap_or(name);
    let exact = FOLDERS.iter().find(|(said, _)| *said == name);
    let near = || {
        // Four letters say little, so there only two that changed places.
        let swapped = |said: &str| {
            let sorted = |s: &str| {
                let mut letters: Vec<char> = s.chars().collect();
                letters.sort_unstable();
                letters
            };
            // `sorted` has the letters in order, so two words with the same
            // letters are equal. The first letter has to be right.
            said.len() == name.len() && sorted(said) == sorted(name) && said[..1] == name[..1]
        };
        FOLDERS.iter().find(|(said, _)| {
            name.is_ascii()
                && !name.is_empty()
                && if said.len() < 6 {
                    said.len() > 3 && swapped(said)
                } else {
                    is_typo_of(name, said)
                }
        })
    };
    exact.or_else(near).map(|(_, folder)| *folder)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Opens one of the folders from `folder_named`. Returns None if this
    /// computer has no such folder.
    pub(super) fn open_named_folder(&mut self, folder: &str) -> Option<Reply> {
        if folder == "trash" {
            return Some(self.launch_target("the trash", "trash:///"));
        }
        let path = self.known_folder(folder)?;
        Some(self.launch_target(&format!("your {folder} folder"), &path.to_string_lossy()))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Names of folders are read, also with a slip in them, and other short
    /// words are left alone.
    #[test]
    fn a_name_alone_is_a_folder() {
        for (said, folder) in [
            ("home", Some("home")),
            ("Home", Some("home")),
            ("hoem", Some("home")),
            ("my home folder", Some("home")),
            ("downloads", Some("downloads")),
            ("downlods", Some("downloads")),
            ("dowloads", Some("downloads")),
            ("docs", Some("documents")),
            ("pictures", Some("pictures")),
            ("Trash.", Some("trash")),
            ("thanks", None),
            ("hello", None),
            ("yes", None),
            ("some", None),
            ("come", None),
            ("dome", None),
            ("home is where the heart is", None),
            ("", None),
        ] {
            assert_eq!(folder_named(said), folder, "{said}");
        }
    }
}

// END OF FILE
