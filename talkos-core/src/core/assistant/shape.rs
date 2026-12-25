// ============================================================================
// File: talkos-core/src/core/assistant/shape.rs
// ----------------------------------------------------------------------------
// The shape an answer should have, going by what was asked. Several things
// want a list, a way to do something wants steps, and one fact is a sentence.
// A small model gives one sentence for all of them unless it's told right at
// the question.
// ============================================================================

use crate::t;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    /// So many things, one a line. None is as many as help.
    List(Option<usize>),
    /// How something is done.
    Steps,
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
pub(super) fn for_prompt(text: &str) -> String {
    match of(text) {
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
