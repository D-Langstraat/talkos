// ============================================================================
// File: talkos-core/src/core/assistant/as_background.rs
// Module: A Picture as Background
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands "make the red barn jpg my background" and finds the picture that
// is meant.
//
//   - Which picture: the one in sight, one that came up earlier, or any of
//     theirs. Nobody says a path.
//   - A place that stays: a picture that was only shown lies in no folder of
//     theirs. It gets a copy beside the other backgrounds, where the settings
//     of the desktop list it too, because a background needs a file.
//   - How it fits in: the engine calls about_a_background(). The background
//     itself is set by use_picture() in everyday.rs.
//   - Limit: a plain color ("make my background red") is not read here.
// ============================================================================

use super::engine::Assistant;
use super::everyday;
use super::reply::Reply;
use super::the_file::Wanted;
use crate::core::exec::plan::quote;
use crate::core::files::find::Kind;
use crate::core::{paths, stores};
use crate::t;
use std::path::{Path, PathBuf};

// What people call it.
const BACKGROUND: &[&str] = &["background", "wallpaper", "backdrop"];
// Verbs that can put a picture there.
const PUTS: &[&str] = &["make", "set", "use", "put", "turn", "have", "want", "add"];

// ============================================================================
// Internal Helpers: Reading
// ============================================================================

/// Which picture, in their words. "It" for the one they see.
///
/// Returns the words for the picture ("the lake photo"), or "it". None when the
/// message asks for something else, like a color or no picture at all.
pub(super) fn understand(text: &str) -> Option<String> {
    if text.contains('\n') {
        return None;
    }
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| ",!?\"'.".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let at = words.iter().position(|w| BACKGROUND.contains(w))?;
    // The last word that counts. If the background comes last, the picture
    // stands before it, and else after a "to".
    let last = words.iter().rposition(|w| {
        ![
            "please", "paco", "now", "then", "again", "thanks", "image", "picture",
        ]
        .contains(w)
    })?;
    if words.len() > 16
        || words
            .iter()
            .any(|w| ["don't", "not", "why", "how"].contains(w))
    {
        return None;
    }
    let around = [
        "my",
        "the",
        "a",
        "as",
        "into",
        "in",
        "to",
        "be",
        "for",
        "on",
        "your",
        "desktop",
        "computer",
        "new",
        "computer's",
        "screen",
    ];
    let named = if at == last {
        // "Make the barn picture my background".
        let verb = words[..at].iter().position(|w| PUTS.contains(w))?;
        // Goes back over the small words, so that "the lake photo as my"
        // becomes "the lake photo".
        let mut end = at;
        while end > verb + 1 && around.contains(&words[end - 1]) {
            end -= 1;
        }
        let glue = &words[end..at];
        let says_so = glue
            .iter()
            .any(|w| ["my", "as", "your", "into", "the"].contains(w));
        // "Make my desktop background" names no picture.
        (says_so && end > verb + 1).then(|| words[verb + 1..end].to_vec())?
    } else {
        // "Set my background to the barn picture".
        let to = at + 1;
        let begins = words[..at]
            .iter()
            .any(|w| ["set", "change", "switch", "make", "turn"].contains(w));
        if !begins || words.get(to) != Some(&"to") {
            return None;
        }
        // With nothing after the "to", the range is empty and so is the name.
        words[to + 1..=last.max(to + 1).min(words.len() - 1)].to_vec()
    };
    let small = [
        "the", "my", "that", "this", "a", "an", "picture", "pic", "photo", "image", "one",
    ];
    let bare: Vec<&str> = named
        .iter()
        .filter(|w| !small.contains(w))
        .copied()
        .collect();
    let shades = [
        "plain",
        "solid",
        "dark",
        "light",
        "deep",
        "bright",
        "pale",
        "all",
        "color",
        "colour",
        "darker",
        "lighter",
        "brighter",
        "just",
        "single",
        "something",
        "different",
        "else",
        "blank",
        "nothing",
        "transparent",
        "bigger",
        "smaller",
        "off",
        "on",
        "gone",
        "normal",
        "default",
        "random",
        "change",
        "very",
        "really",
        "more",
        "less",
        "and",
        "nice",
    ];
    let only_a_color = !bare.is_empty()
        && bare
            .iter()
            .all(|w| shades.contains(w) || everyday::is_a_color(w));
    if named.is_empty() || only_a_color {
        return None;
    }
    let it = bare.is_empty() || bare == ["it"];
    // "Make a background" alone points at nothing.
    if it
        && !named
            .iter()
            .any(|w| ["it", "that", "this", "the"].contains(w))
    {
        return None;
    }
    Some(match it {
        true => "it".to_string(),
        false => named.join(" "),
    })
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Makes the picture that a message names the background, and returns the
    /// answer.
    ///
    /// None when the message is not about that. When no picture fits, it asks
    /// which one, or offers to look for one on the web.
    pub(super) fn about_a_background(&mut self, text: &str) -> Option<Reply> {
        let named = understand(text)?;
        if let Some(picture) = self.picture_called(&named) {
            return Some(self.use_picture(&picture));
        }
        let wanted = Wanted::read(&named, &|_| None);
        if named == "it" {
            return Some(Reply::missed(t!("as_background.which_one")));
        }
        // Without a word for a picture it may be about anything.
        if wanted.kind() != Some(Kind::Picture) {
            return None;
        }
        let name = wanted.name();
        let get = format!("get a picture of {name} as my background");
        Some(
            Reply::ask_back(t!("as_background.no_such_picture", name = name))
                .choice(t!("as_background.look_for_one"), get),
        )
    }

    /// The one in sight, one that was shown before, or one in their folders.
    ///
    /// `named` holds the words for it, or "it". Returns None when no picture
    /// fits.
    pub(super) fn picture_called(&self, named: &str) -> Option<PathBuf> {
        let is_one = |path: &Path| path.is_file() && Kind::Picture.fits(path);
        if named == "it" {
            let dropped = self.the_file_at_hand().filter(|path| is_one(path));
            return dropped.or_else(|| self.at_hand.newest(is_one));
        }
        let direct = self.parts.home.join(paths::expand_home(named));
        if is_one(&direct) {
            return Some(direct);
        }
        let wanted = self.wanted_file(named).of_kind(Kind::Picture);
        // What came up in this talk goes before a file from last year.
        self.at_hand
            .newest(|path| is_one(path) && wanted.fits(path))
            .or_else(|| super::the_file::newest_like(&stores::at("shown"), &wanted))
            .or_else(|| {
                let found = self.find_the_file(&wanted).hits;
                found.into_iter().map(|hit| hit.path).find(|p| is_one(p))
            })
    }

    /// A place that stays, for a picture that has none.
    ///
    /// Returns the path of the copy, or None when the picture already lies in a
    /// folder of its own and can stay there.
    pub(super) fn keep_as_background(&self, picture: &Path) -> std::io::Result<Option<PathBuf>> {
        if !picture.starts_with(stores::at("shown")) {
            return Ok(None);
        }
        let folder = self.parts.home.join(".local/share/backgrounds");
        std::fs::create_dir_all(&folder)?;
        super::save_it::copy_into(picture, &folder).map(Some)
    }
}

/// Returns the command that takes the copy away again, for when the background
/// before it is back. The copy goes to the trash.
pub(super) fn without(copy: &Path) -> String {
    let copy = quote(&copy.to_string_lossy());
    format!("if [ -e {copy} ]; then gio trash -- {copy}; fi")
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks how a picture is named, and that colors and other requests are
    /// left alone.
    #[test]
    fn any_way_to_say_which_picture() {
        for (said, named) in [
            ("make the red barn jpg my background", "the red barn jpg"),
            ("make it my background", "it"),
            ("Make that picture my wallpaper please", "it"),
            ("use this one as my background", "it"),
            ("set the lake photo as wallpaper", "the lake photo"),
            ("set my background to the lake photo", "the lake photo"),
            ("change the wallpaper to porch.jpg", "porch.jpg"),
            ("i want the red barn as my background", "the red barn"),
            (
                "can you put the old mill on my desktop as the background",
                "the old mill",
            ),
        ] {
            assert_eq!(understand(said).as_deref(), Some(named), "{said}");
        }
        for other in [
            "make my background red",
            "make the background dark blue",
            "set my background to black",
            "make red my background",
            "turn my background off",
            "change my background",
            "why is the lake photo my background",
            "make a background",
            "run it in the background",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }
}

// END OF FILE
