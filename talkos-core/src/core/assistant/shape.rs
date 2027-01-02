// ============================================================================
// File: talkos-core/src/core/assistant/shape.rs
// Module: Shape (how answers look)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Holds how answers look, as the person set it: mathematics in words or
// signs, lists or none, statistics like Excel or like a textbook, and
// whether Paco shows character.
//
//   - Only settings, no guesses: whether a list, steps or a sentence fits a
//     question is for the model to see, which has read all of it. Guessed
//     from single words, "27 persons" in a riddle made 27 lines.
//   - How it fits: the engine calls understand() and set_the_shape(). What
//     goes to the model with a question has the text of as_they_like().
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::settings::PacoSettings;
use crate::t;

/// How answers look from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    /// True for words, false for signs.
    MathInWords(bool),
    /// True to count like Excel, false to count like a textbook.
    LikeExcel(bool),
    /// Whether answers may have lists.
    Lists(bool),
    /// Whether Paco talks with some character.
    Character(bool),
}

/// What they chose, told once with everything else that holds for each
/// question, and without a guess at what this one is about.
///
/// `how` has the settings. Returns one line for each thing there is to say.
pub(super) fn as_they_like(how: &PacoSettings) -> String {
    let math = match how.math_in_words {
        true => t!("shape.math_in_words"),
        false => t!("shape.math_in_signs"),
    };
    let lists = match how.makes_lists {
        true => "",
        false => t!("shape.no_list"),
    };
    [math, lists]
        .iter()
        .filter(|says| !says.is_empty())
        .map(|says| format!("{says}\n"))
        .collect()
}

/// "Show math in symbols", "no bullet points".
///
/// None when it is a question, or about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = [
        "what", "why", "how", "who", "when", "is", "are", "does", "did",
    ];
    let do_you = matches!(words.as_slice(), ["do", "you" | "i" | "we" | "they", ..]);
    if words.len() > 14 || do_you || words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    let not = has(&["no", "never", "dont", "stop", "without", "not"]);
    let of_him = has(&["your", "you", "yours", "paco", "pacos"]);
    if of_him && has(&["character", "personality"]) {
        let off = not || has(&["off", "drop", "lose", "disable", "less"]);
        let on = has(&["on", "back", "again", "enable", "with"]);
        return (off || on).then_some(Wish::Character(!off));
    }
    if has(&["math", "maths", "formulas", "equations"])
        && has(&[
            "show", "write", "use", "explain", "put", "keep", "want", "like",
        ])
    {
        let in_signs = low.contains("in symbols") || low.contains("in signs");
        let with_signs = has(&["symbols", "signs"]) && has(&["use", "with", "only", "just"]);
        if in_signs || with_signs {
            // "No math in symbols" means words, so here `not` is the answer
            // itself.
            return Some(Wish::MathInWords(not));
        }
        let in_words = low.contains("in words") || low.contains("in plain words");
        return in_words.then_some(Wish::MathInWords(!not));
    }
    if has(&["statistics", "stats", "percentiles", "quartiles"])
        && has(&["count", "use", "calculate", "work", "do", "like"])
    {
        if has(&["excel", "spreadsheet"]) {
            return Some(Wish::LikeExcel(!not));
        }
        if has(&["textbook", "textbooks", "book", "books"]) {
            return Some(Wish::LikeExcel(not));
        }
    }
    let points = low.contains("bullet") || low.contains("lists in your answers");
    let about_him = has(&[
        "your", "you", "answers", "answer", "use", "write", "points", "bullets",
    ]);
    (points && about_him && !has(&["file", "document", "add", "make", "insert"]))
        .then_some(Wish::Lists(!not))
}

impl Assistant {
    /// Saves what was wished and says so. When it can not be saved, nothing
    /// changes.
    pub(super) fn set_the_shape(&mut self, wish: Wish) -> Reply {
        let mut settings = self.settings.clone();
        match wish {
            Wish::MathInWords(yes) => settings.paco.math_in_words = yes,
            Wish::LikeExcel(yes) => settings.paco.counts_like_excel = yes,
            Wish::Lists(yes) => settings.paco.makes_lists = yes,
            Wish::Character(yes) => settings.paco.character = yes,
        }
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match wish {
            Wish::MathInWords(true) => t!("shape.words_from_now"),
            Wish::LikeExcel(true) => t!("shape.like_excel_from_now"),
            Wish::LikeExcel(false) => t!("shape.like_books_from_now"),
            Wish::MathInWords(false) => t!("shape.signs_from_now"),
            Wish::Lists(true) => t!("shape.lists_from_now"),
            Wish::Lists(false) => t!("shape.no_lists_from_now"),
            Wish::Character(true) => t!("shape.character_from_now"),
            Wish::Character(false) => t!("shape.no_character_from_now"),
        })
    }
}

// END OF FILE
