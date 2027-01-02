// ============================================================================
// File: talkos-core/src/core/assistant/pictures.rs
// Module: Pictures (looking at them)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "What's in this picture?" Whoever thinks looks at it, when that one can
// see: a small copy goes to the model, and the file stays as it is.
//
//   - Without eyes it says so at once and names what else can be done with a
//     picture.
//   - The copy has no notes of the camera in it, like where it was taken.
//   - Closed folders and files that look secret are never shown to a model.
//   - Before a picture goes to the cloud, the user is asked where that is
//     needed. The part that sends decides it.
// ============================================================================

use super::brain::{Carries, NoAnswer, Question};
use super::brought::AT_MOST;
use super::engine::{looks_secret, Assistant, OnProgress, Session};
use super::gate::Personal;
use super::reply::{Progress, Reply};
use crate::core::ai_router::LlmChatMessage;
use crate::t;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// How many dots the longer side has that a model on this computer gets. More
/// of them take a computer without a graphics card minutes, and say little
/// more.
const WIDE_HERE: u32 = 768;
/// The same for a model in the cloud.
pub(super) const WIDE_THERE: u32 = 1536;
/// A picture that needs more memory than this to be opened is not read.
const MOST_MEMORY: u64 = 400 * 1024 * 1024;

/// Words for a picture, and for several.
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

/// Words that begin a question.
const ASKS: &[&str] = &[
    "what", "what's", "whats", "who", "who's", "is", "are", "does", "do", "how", "which", "tell",
];

/// With one of these it is a question about the file, or something to do with
/// it. That needs no eyes.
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

// ============================================================================
// Internal Helpers: Reading the Words
// ============================================================================

/// Returns where a picture is from, to be shown with the answer. A pasted one
/// has no name that tells anyone anything, so it is only called that.
fn where_from(one: &Path) -> String {
    let in_a_chat = one.starts_with(crate::core::chat_pictures::folder());
    match in_a_chat || crate::core::boxes::was_pasted(one) {
        true => t!("pictures.yours_pasted").to_string(),
        false => crate::core::paths::friendly(one),
    }
}

/// Whether a file is a picture, going by the ending of its name.
pub(super) fn is_one(path: &Path) -> bool {
    path.extension().is_some_and(|end| {
        [
            "jpg", "jpeg", "png", "webp", "avif", "heic", "jxl", "svg", "bmp", "gif", "tif", "tiff",
        ]
        .contains(&end.to_string_lossy().to_lowercase().as_str())
    })
}

/// Returns the words of a text in small letters, without the signs around them.
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Whether the answer to this is in what a picture shows. "Describe it" needs
/// a look, and "how big is it" doesn't.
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

/// Whether the words point at one picture, like "this pic" or "my screenshot".
/// Which one that is has to be found out elsewhere.
fn points_at_one(words: &[String]) -> bool {
    words.windows(2).any(|two| {
        let (which, what) = (two[0].as_str(), two[1].as_str());
        let more = what.ends_with('s');
        PICTURE.contains(&what)
            && (["these", "those"].contains(&which)
                || !more && ["this", "that", "the", "my"].contains(&which))
    })
}

/// The picture that was looked at last, and what was asked and said about it.
pub(super) struct Looked {
    files: Vec<PathBuf>,
    said: Vec<(String, String)>,
}

/// How much of what was said about a picture goes along with the next look.
const SAID_BEFORE: usize = 3;

// ============================================================================
// Public API: Finding the Picture
// ============================================================================

impl Assistant {
    /// Whether the picture in view came with words or was pasted, and so stands
    /// in the chat.
    fn was_brought(&self) -> bool {
        let pasted = |all: Vec<PathBuf>| all.iter().any(|one| crate::core::boxes::was_pasted(one));
        let last = self.turns.iter().rev().find(|turn| turn.role == "user");
        last.is_some_and(|turn| !turn.things.pictures.is_empty())
            || self.pictures_in_view(0).is_some_and(pasted)
    }

    /// Answers "and the sky?" right after a look. Whatever is talk then may be
    /// about the picture, and only who sees it again can answer. Returns None
    /// if no picture is in view.
    pub(super) fn looks_again(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        if self.has_tools() {
            let files = self.pictures_in_view(0)?;
            return Some(self.look_at(session, &files, text, progress));
        }
        let one_line = text.trim().lines().count() <= 1;
        let is_about_it = self.with_words || one_line;
        let files = self.pictures_in_view(1).filter(|_| is_about_it)?;
        self.lies_here(files.clone(), self.asked_so_far);
        Some(self.look_at(session, &files, text, progress))
    }

    /// Answers "describe the photo" about one that was dropped, made or named.
    ///
    /// A name is looked for among the last files and then in the usual folders.
    /// Returns None if the text isn't about a picture that could be meant.
    pub(super) fn about_a_picture(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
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
        // "The picture" of an hour ago, or of a chat that was opened again.
        let earlier = match (&one, points && self.brain.can_see()) {
            (None, true) => self.last_brought(),
            _ => Vec::new(),
        };
        if !earlier.is_empty() {
            self.lies_here(earlier.clone(), self.asked_so_far);
            return Some(self.look_at(session, &earlier, text, progress));
        }
        match one {
            Some(one) => {
                self.lies_here(vec![one.clone()], self.asked_so_far);
                Some(self.look_at(session, &[one], text, progress))
            }
            // "The picture of Dorian Gray" is a book.
            None if points && words.last().is_some_and(|w| PICTURE.contains(&w.as_str())) => {
                Some(Reply::say(t!("pictures.which_one")))
            }
            None => None,
        }
    }
}

// ============================================================================
// Integration Points: Asking the Model
// ============================================================================

impl Assistant {
    /// Looks at these files and returns the answer to what is asked about them.
    ///
    /// A model that can use tools gets them as part of the chat. Any other gets
    /// one question with small copies and what was said about them before.
    /// Nothing is sent when one of the files is closed, secret or can not be
    /// read, and the answer says why.
    pub(super) fn look_at(
        &mut self,
        session: &mut Session,
        files: &[PathBuf],
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        if !self.brain.can_see() {
            return cant_look_at(files);
        }
        if self.has_tools() {
            if let Some(cant) = self.cant_be_shown(files) {
                return cant;
            }
            // One that lies in the chat needs no line about where it is from.
            let in_the_chat = self.with_words || self.was_brought();
            if !self.with_words {
                self.to_look_at = files.to_vec();
            }
            let facts = match self.may_do {
                true => t!("tools.told_to"),
                false => "",
            };
            let reply = self.converse(session, text, facts, progress);
            if let Some(turn) = self.turns.last_mut().filter(|t| t.role == "user") {
                turn.looked_at = std::mem::take(&mut self.to_look_at);
            }
            return match in_the_chat {
                true => reply,
                false => reply.evidence(files.iter().map(|one| where_from(one)).collect()),
            };
        }
        if files.len() > AT_MOST {
            return Reply::say(t!("pictures.too_many", most = AT_MOST));
        }
        let wide = match self.brain.asks_the_cloud() {
            true => WIDE_THERE,
            false => WIDE_HERE,
        };
        let mut pictures = Vec::new();
        for one in files {
            let name = one.file_name().unwrap_or_default().to_string_lossy();
            if let Some(closed) = self.shut_out(one, true) {
                return closed;
            }
            if looks_secret(one) {
                return Reply::sorry(t!("dropped.looks_secret", name = name));
            }
            if pictures.is_empty() {
                progress(Progress::Doing(t!("pictures.looking").into()));
            }
            let Some(picture) = small_copy(one, wide) else {
                return Reply::sorry(t!("pictures.cant_be_read", name = name))
                    .choice(t!("dropped.open_it"), "open it");
            };
            pictures.push(picture);
        }
        let what = t!(
            "pictures.the_picture",
            name = super::dropped::names_of(files)
        );
        // The same picture again keeps what was said about it. A chat that was
        // left or thrown away takes that along.
        let here = |said: &(String, String)| self.turns.iter().any(|turn| turn.text == said.1);
        let before = self.looked.as_ref().filter(|before| before.files == files);
        let before = before.filter(|before| before.said.last().is_some_and(here));
        let mut said = before.map_or(Vec::new(), |before| before.said.clone());
        said.drain(..said.len().saturating_sub(SAID_BEFORE));
        let sounds = match self.settings.paco.character {
            true => t!("paco.character"),
            false => "",
        };
        let system = [sounds, t!("pictures.how_to_look")].join("\n\n");
        let mut messages = vec![LlmChatMessage::new("system", system.trim())];
        for (asked, answered) in &said {
            messages.push(LlmChatMessage::new("user", asked));
            messages.push(LlmChatMessage::new("assistant", answered));
        }
        messages.push(LlmChatMessage::new("user", text));
        let question = Question {
            messages,
            pictures,
            ..Question::with(Carries::Theirs(vec![Personal(what)]))
        };
        let answer = self.brain.ask_once(&question, false, &mut |t| {
            progress(Progress::Text(t.to_string()))
        });
        match answer {
            Ok(answer) => {
                said.push((text.to_string(), answer.text.clone()));
                self.looked = Some(Looked {
                    files: files.to_vec(),
                    said,
                });
                Reply {
                    source: answer.source,
                    took_ms: answer.took_ms,
                    ..Reply::say(answer.text)
                }
                .evidence(files.iter().map(|one| where_from(one)).collect())
            }
            Err(NoAnswer::NeedsConsent(items)) => self.ask_to_send(session, question, items),
            Err(NoAnswer::Unavailable(why)) => Reply::sorry(why),
        }
    }
}

// ============================================================================
// Internal Helpers: The Small Copy
// ============================================================================

/// Returns a smaller copy of a picture as a JPEG file in base64, which is text
/// that can stand in a message to a model. None if it can not be read.
///
/// It is the right way up and without what a camera writes into it, like
/// where it was taken. `wide` is the most dots of its longer side.
pub(super) fn small_copy(path: &Path, wide: u32) -> Option<String> {
    small_file(path, wide).map(|file| BASE64.encode(file))
}

/// Returns the same copy as the bytes of the file.
pub(super) fn small_file(path: &Path, wide: u32) -> Option<Vec<u8>> {
    let mut reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    // The camera notes how it was held. The copy loses that note, so the
    // picture itself is turned.
    let turned = decoder.orientation().ok();
    let mut whole = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turned) = turned {
        whole.apply_orientation(turned);
    }
    if whole.width().max(whole.height()) > wide {
        whole = whole.thumbnail(wide, wide);
    }
    // What can be seen through is white, the way a page is.
    let dots = whole.into_rgba8();
    let mut page = RgbaImage::from_pixel(dots.width(), dots.height(), Rgba([255; 4]));
    image::imageops::overlay(&mut page, &dots, 0, 0);
    let page = DynamicImage::ImageRgba8(page).into_rgb8();
    let mut file = Cursor::new(Vec::new());
    page.write_with_encoder(JpegEncoder::new_with_quality(&mut file, 85))
        .ok()?;
    Some(file.into_inner())
}

/// Returns the answer for when nobody can see, with buttons for what else can
/// be done with the picture.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The copy has the right size and is white where the picture can be seen
    /// through. A file that is no picture gives none.
    #[test]
    fn a_copy_is_small_and_white_where_nothing_is() {
        let file = std::env::temp_dir().join(format!("talkos-kite-{}.png", std::process::id()));
        let kite = RgbaImage::from_pixel(1200, 300, Rgba([0, 0, 0, 0]));
        kite.save(&file).unwrap();
        let copy = BASE64.decode(small_copy(&file, 600).unwrap()).unwrap();
        let copy = image::load_from_memory(&copy).unwrap().into_rgb8();
        assert_eq!((copy.width(), copy.height()), (600, 150));
        assert!(copy.get_pixel(300, 70).0.iter().all(|c| *c > 250));
        std::fs::write(&file, "no picture at all").unwrap();
        assert!(small_copy(&file, 600).is_none());
        std::fs::remove_file(&file).unwrap();
    }

    /// Questions that need eyes are told from those about the file.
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

// END OF FILE
