//! "Analyze this pic". TalkOS can't look at a picture yet. It says so at once
//! and names what it can do with one, instead of a try at something else.

use std::path::{Path, PathBuf};

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

/// Words for a picture.
const PICTURE: &[&str] = &[
    "pic",
    "picture",
    "photo",
    "photograph",
    "image",
    "img",
    "screenshot",
    "drawing",
    "painting",
    "snapshot",
    "selfie",
    "pics",
    "pictures",
    "photos",
    "images",
    "screenshots",
];

/// Verbs that nobody can carry out without seeing it.
const SEES: &[&str] = &[
    "analyze",
    "analyse",
    "analyzing",
    "analysis",
    "describe",
    "explain",
    "interpret",
    "identify",
    "recognize",
    "recognise",
    "caption",
    "examine",
    "inspect",
    "study",
    "look",
    "see",
    "read",
    "check",
    "transcribe",
    "translate",
    "summarize",
    "rate",
    "judge",
    "critique",
];

const ASKS: &[&str] = &[
    "what", "what's", "whats", "who", "who's", "is", "are", "does", "do", "how", "which", "tell",
];

/// A question about the file, and that can be answered.
const ABOUT_THE_FILE: &[&str] = &[
    "size",
    "big",
    "large",
    "small",
    "smaller",
    "old",
    "format",
    "kind",
    "type",
    "resolution",
    "dimensions",
    "pixels",
    "folder",
    "located",
    "called",
    "name",
    "named",
    "when",
    "where",
    "made",
    "taken",
    "open",
    "wallpaper",
    "background",
    "print",
    "undo",
    "delete",
];

pub(super) fn is_one(path: &Path) -> bool {
    path.extension().is_some_and(|end| {
        [
            "jpg", "jpeg", "png", "webp", "avif", "heic", "jxl", "svg", "bmp", "gif", "tif", "tiff",
        ]
        .contains(&end.to_string_lossy().to_lowercase().as_str())
    })
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether the answer to this is in what a picture shows.
pub(super) fn wants_a_look(text: &str) -> bool {
    let words = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let opens = words
        .iter()
        .find(|w| !["please", "hey", "ok", "so", "paco", "and"].contains(&w.as_str()));
    let asks = opens.is_some_and(|w| ASKS.contains(&w.as_str()));
    // "I want to see it", "let me have a look": theirs are the eyes.
    let theirs = opens.is_some_and(|w| ["i", "i'd", "let", "show"].contains(&w.as_str()))
        && has(&["see", "look"]);
    !theirs && !has(ABOUT_THE_FILE) && (has(SEES) || asks)
}

/// "This pic", "the photo", "my screenshot", and nothing more about which one.
fn points_at_one(words: &[String]) -> bool {
    words.windows(2).any(|two| {
        let (which, what) = (two[0].as_str(), two[1].as_str());
        let more = what.ends_with('s');
        PICTURE.contains(&what)
            && (["these", "those"].contains(&which)
                || !more && ["this", "that", "the", "my"].contains(&which))
    })
}

impl Assistant {
    /// "Describe the photo" about one that was dropped, made or named here.
    pub(super) fn about_a_picture(&mut self, text: &str) -> Option<Reply> {
        if !wants_a_look(text) {
            return None;
        }
        let words = words_of(text);
        let named = words.iter().find(|w| is_one(Path::new(w)));
        let (last, points) = (self.at_hand.newest(|_| true), points_at_one(&words));
        let one = match named {
            Some(name) => {
                let (home, low) = (&self.parts.home, name.to_lowercase());
                let is = |p: &Path| p.to_string_lossy().to_lowercase().ends_with(&low);
                let places = ["", "Desktop", "Downloads", "Pictures", "Documents"];
                let there = |place: &&str| {
                    let inside = std::fs::read_dir(home.join(place)).ok()?;
                    inside.flatten().map(|one| one.path()).find(|p| is(p))
                };
                self.at_hand
                    .newest(|p| is(p))
                    .or_else(|| places.iter().find_map(there))
            }
            None if points => last.filter(|p| is_one(p)),
            None => None,
        };
        match one {
            Some(one) => {
                let reply = cant_look_at(std::slice::from_ref(&one));
                self.lies_here(vec![one]);
                Some(reply)
            }
            // "The picture of Dorian Gray" is a book.
            None if points && words.last().is_some_and(|w| PICTURE.contains(&w.as_str())) => {
                Some(Reply::say(t!("pictures.cant_look_yet")))
            }
            None => None,
        }
    }
}

/// The plain truth, and what can be done with it instead.
pub(super) fn cant_look_at(files: &[PathBuf]) -> Reply {
    let [one] = files else {
        return Reply::say(t!("pictures.cant_look_at_these"))
            .choice(t!("dropped.open_them"), "open them");
    };
    let name = one.file_name().unwrap_or_default().to_string_lossy();
    Reply::say(t!("pictures.cant_look_at", name = name))
        .choice(t!("dropped.open_it"), "open it")
        .choice(t!("dropped.how_big"), "how big is it?")
        .choice(t!("dropped.wallpaper"), "make it my wallpaper")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_only_eyes_can_tell_is_told_apart() {
        for text in [
            "analyze this pic",
            "what's in this picture?",
            "please describe it",
            "who is in the photo",
            "can you read what the screenshot says",
            "tell me what you see here",
            "is there a dog in it?",
        ] {
            assert!(wants_a_look(text), "{text}");
        }
        for text in [
            "how big is this picture",
            "where was this photo taken",
            "make it black and white",
            "turn this image around",
            "open the picture",
            "make this my wallpaper",
            "what kind of file is it",
        ] {
            assert!(!wants_a_look(text), "{text}");
        }
    }
}
