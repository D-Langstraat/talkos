// ============================================================================
// File: talkos-core/src/core/assistant/shape.rs
// ----------------------------------------------------------------------------
// The shape an answer should have, going by what was asked. Several things
// want a list, a way to do something wants steps, and one fact is a sentence.
// A small model gives one sentence for all of them unless it's told right at
// the question.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::calc::explained;
use crate::core::settings::PacoSettings;
use crate::t;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    /// So many things, one a line. None is as many as help.
    List(Option<usize>),
    /// How something is done.
    Steps,
}

/// How answers look from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    MathInWords(bool),
    LikeExcel(bool),
    Lists(bool),
}

/// Ask words, after which several things are wanted.
const ASKS: &[&str] = &[
    "give",
    "tell",
    "name",
    "show",
    "suggest",
    "recommend",
    "need",
    "want",
    "know",
    "have",
    "write",
    "make",
    "find",
    "get",
    "list",
    "think",
    "are",
    "which",
    "share",
    "offer",
    "got",
    "use",
    "like",
];

/// How many, in words. None is a few.
fn how_many(word: &str) -> Option<Option<usize>> {
    const FEW: &[&str] = &[
        "some",
        "few",
        "several",
        "couple",
        "different",
        "various",
        "more",
        "other",
        "best",
        "common",
        "good",
        "useful",
        "all",
    ];
    const NUMBERS: &[&str] = &[
        "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    ];
    if FEW.contains(&word) {
        return Some(None);
    }
    if let Some(at) = NUMBERS.iter().position(|n| *n == word) {
        return Some(Some(at + 3));
    }
    let number: usize = word.parse().ok()?;
    (3..=30).contains(&number).then_some(Some(number))
}

/// More than one of something. Good enough for English.
fn is_several(word: &str) -> bool {
    word.len() > 3
        && word.ends_with('s')
        && !["ss", "us", "is"].iter().any(|end| word.ends_with(end))
}

/// None for what one or two sentences answer.
pub(super) fn of(text: &str) -> Option<Shape> {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let two = |a: &str, b: &[&str]| words.windows(2).any(|w| w[0] == a && b.contains(&w[1]));
    let number = words.iter().find_map(|w| how_many(w).flatten());
    let list = words.iter().position(|w| *w == "list" || *w == "lists");
    if list.is_some_and(|at| {
        // "List the planets", "a list of", "as a list".
        at == 0
            || words.get(at + 1).is_some_and(|w| {
                ["of", "with", "about", "for", "the", "all", "some", "a"].contains(w)
            })
            || (at > 0 && ["a", "short", "long"].contains(&words[at - 1]))
            || ["please", "you", "just"].contains(&words[at - 1])
    }) {
        return Some(Shape::List(number));
    }
    let way = two("how", &["do", "to", "can", "would", "should"])
        || two("step", &["by"])
        || words.contains(&"steps")
        || low.contains("walk me through")
        || words.contains(&"recipe");
    let feels = ["you", "it", "that", "they", "he", "she", "we"];
    if way
        && !words
            .windows(3)
            .any(|w| w[0] == "how" && w[1] == "do" && feels.contains(&w[2]))
    {
        return Some(Shape::Steps);
    }
    // "Give me some ideas for a birthday", "what are good names for a cat".
    let asked = words.iter().position(|w| ASKS.contains(w))?;
    let several = words[asked..]
        .windows(4)
        .any(|w| how_many(w[0]).is_some() && w[1..].iter().any(|w| is_several(w)))
        || words.len() >= 2
            && words[asked..]
                .windows(2)
                .any(|w| how_many(w[0]).is_some() && is_several(w[1]));
    several.then_some(Shape::List(number))
}

/// "Give me a list of bash commands" is answered in words. "A list of the files
/// in my documents" is out there to be looked at, and "make a list called
/// packing" is to be kept.
pub(super) fn is_only_words(text: &str) -> bool {
    const REAL: &[&str] = &[
        "my",
        "our",
        "the",
        "this",
        "these",
        "those",
        "that",
        "here",
        "installed",
        "running",
        "open",
        "file",
        "folder",
        "called",
        "named",
        "save",
        "put",
        "add",
        "document",
        "spreadsheet",
        "desktop",
    ];
    of(text).is_some()
        && !text
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .any(|w| REAL.contains(&w))
}

/// What the model is told, right at the question.
pub(super) fn for_prompt(text: &str, how: &PacoSettings) -> String {
    let mut told = the_form(text, how);
    if is_math(text) {
        // A small model gets its own examples wrong.
        let known = explained::known_about(text).filter(|_| how.math_in_words);
        told.push_str(&match known {
            Some(says) => t!("shape.math_known", says = says),
            None if how.math_in_words => t!("shape.math_in_words").to_string(),
            None => t!("shape.math_in_signs").to_string(),
        });
        told.push('\n');
    }
    told
}

/// Whether formulas may come up in the answer. It only decides how those look,
/// so a wrong guess costs nothing.
fn is_math(text: &str) -> bool {
    const ABOUT: &[&str] = &[
        "math",
        "maths",
        "equation",
        "equations",
        "formula",
        "formulas",
        "theorem",
        "algebra",
        "geometry",
        "calculus",
        "derivative",
        "integral",
        "quadratic",
        "polynomial",
        "logarithm",
        "exponent",
        "exponential",
        "fraction",
        "fractions",
        "probability",
        "statistics",
        "deviation",
        "variance",
        "median",
        "regression",
        "correlation",
        "hypothesis",
        "percentile",
        "quartile",
        "confidence",
        "triangle",
        "circle",
        "radius",
        "circumference",
        "volume",
        "slope",
        "vector",
        "matrix",
        "sine",
        "cosine",
        "tangent",
        "pythagorean",
        "pythagoras",
        "compound",
        "interest",
        "solve",
        "proof",
        "z-score",
        "p-value",
        "t-test",
        "chi-square",
        "anova",
    ];
    // "Turn the volume up" has no formula.
    let low = text.to_lowercase();
    let words = low
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| ABOUT.contains(w))
        .count();
    let alone = ["volume", "interest", "compound", "confidence", "circle"];
    let weak = alone.iter().filter(|w| low.contains(**w)).count();
    words > weak || words > 1
}

/// Whether they want something worked out of numbers.
pub(super) fn is_about_numbers(text: &str) -> bool {
    const ABOUT: &[&str] = &[
        "average",
        "mean",
        "median",
        "total",
        "sum",
        "highest",
        "lowest",
        "biggest",
        "smallest",
        "most",
        "least",
        "max",
        "min",
        "maximum",
        "minimum",
        "spread",
        "outliers",
        "outlier",
        "typical",
        "differ",
        "difference",
        "different",
        "compare",
        "related",
        "relationship",
        "trend",
        "predict",
        "sure",
        "often",
        "add",
        "numbers",
        "stats",
        "unusual",
        "odd",
    ];
    let low = text.to_lowercase();
    is_math(text)
        || low
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| ABOUT.contains(&w))
}

/// "Show math in symbols", "no bullet points".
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
    if has(&["math", "maths", "formulas", "equations"])
        && has(&[
            "show", "write", "use", "explain", "put", "keep", "want", "like",
        ])
    {
        let in_signs = low.contains("in symbols") || low.contains("in signs");
        let with_signs = has(&["symbols", "signs"]) && has(&["use", "with", "only", "just"]);
        if in_signs || with_signs {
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
    pub(super) fn set_the_shape(&mut self, wish: Wish) -> Reply {
        let mut settings = self.settings.clone();
        match wish {
            Wish::MathInWords(yes) => settings.paco.math_in_words = yes,
            Wish::LikeExcel(yes) => settings.paco.counts_like_excel = yes,
            Wish::Lists(yes) => settings.paco.makes_lists = yes,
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
        })
    }
}

fn the_form(text: &str, how: &PacoSettings) -> String {
    let form = of(text);
    if !how.makes_lists && matches!(form, Some(Shape::List(_))) {
        return format!("{}\n", t!("shape.no_list"));
    }
    match form {
        Some(Shape::List(number)) => {
            let many = number.map_or(t!("shape.eight_to_ten").to_string(), |n| n.to_string());
            let mut told = t!("shape.a_list", many = many);
            // Told of commands, a small model packs a suitcase with them.
            let low = text.to_lowercase();
            if ["command", "bash", "terminal", "shell"]
                .iter()
                .any(|word| low.contains(word))
            {
                told.push(' ');
                told.push_str(t!("shape.commands"));
            }
            told + "\n"
        }
        Some(Shape::Steps) => format!("{}\n", t!("shape.steps")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_and_lists_are_theirs_to_choose() {
        let words = Wish::MathInWords;
        for (text, wish) in [
            ("show math in symbols", Some(words(false))),
            ("show math in signs", Some(words(false))),
            ("write formulas in words please", Some(words(true))),
            ("don't use symbols when you explain math", Some(words(true))),
            (
                "count statistics like a textbook",
                Some(Wish::LikeExcel(false)),
            ),
            (
                "do statistics like excel again",
                Some(Wish::LikeExcel(true)),
            ),
            ("no bullet points", Some(Wish::Lists(false))),
            (
                "never use bullet points in your answers",
                Some(Wish::Lists(false)),
            ),
            ("use bullet points again", Some(Wish::Lists(true))),
            ("what are bullet points", None),
            ("add a bullet point to my document", None),
            ("how do i write math in words", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
        assert!(is_math("can you explain the quadratic equation"));
        assert!(is_math("what is the volume of a circle with radius 3"));
        assert!(!is_math("turn the volume up"));
        assert!(!is_math("what's a good interest rate for savings"));
    }

    #[test]
    fn what_is_out_there_is_looked_at() {
        for ask in [
            "give me a list of practical bash commands",
            "how do I change a bike tire?",
            "i need some ideas for dinner",
        ] {
            assert!(is_only_words(ask), "{ask}");
        }
        for ask in [
            "give me a list of my photos",
            "make a list called packing",
            "list the files in Downloads",
            "what programs are running",
        ] {
            assert!(!is_only_words(ask), "{ask}");
        }
    }

    #[test]
    fn the_shape_follows_the_question() {
        for (ask, shape) in [
            (
                "give me a list of practical bash commands",
                Some(Shape::List(None)),
            ),
            ("list five knots", Some(Shape::List(Some(5)))),
            ("give me some ideas for a birthday", Some(Shape::List(None))),
            (
                "what are some good names for a cat",
                Some(Shape::List(None)),
            ),
            ("name 12 rivers in africa", Some(Shape::List(Some(12)))),
            ("how do I change a bike tire?", Some(Shape::Steps)),
            ("walk me through making bread", Some(Shape::Steps)),
            ("what's the capital of Kenya", None),
            ("how do you feel", None),
            ("tell me about the moon", None),
            ("who wrote Hamlet", None),
            ("what is a snapshot", None),
            ("why is the sky blue", None),
        ] {
            assert_eq!(of(ask), shape, "{ask}");
        }
    }
}
