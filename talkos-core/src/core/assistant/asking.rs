//! How he asks whether they want something, and what only makes sense after
//! the line before.

use super::engine::{might_be_an_order, Assistant};
use super::reply::Reply;

use crate::t;

/// The words of a sentence, small and without what stands around them.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// Words for something that was said a moment ago.
const SAID_BEFORE: &[&str] = &[
    "it", "that", "this", "those", "these", "them", "one", "ones", "first", "second", "third",
    "last", "other", "same", "both", "again", "too", "also", "more", "less", "back", "instead",
];

pub(super) fn leans_on_the_last(text: &str) -> bool {
    let all: Vec<String> = words(text).collect();
    let goes_on = all
        .first()
        .is_some_and(|word| ["and", "then", "now", "but"].contains(&word.as_str()));
    goes_on || all.iter().any(|word| SAID_BEFORE.contains(&word.as_str()))
}

/// "Open my folder", said by him.
pub(super) fn as_he_asks(request: &str) -> String {
    // "Don't let apps know where I am" is "not let apps know where you are".
    let request = match request.strip_prefix("don't ") {
        Some(rest) => format!("not {rest}"),
        None => request.to_string(),
    };
    let request = request
        .replace(" i am", " you are")
        .replace(" i'm", " you're");
    let words = request.split(' ').map(|word| match word {
        "my" => "your",
        "me" => "you",
        "I" | "i" => "you",
        other => other,
    });
    words.collect::<Vec<_>>().join(" ")
}

impl Assistant {
    pub(super) fn ask_whether(&mut self, said: &str, whole: String) -> Reply {
        self.offered = Some((said.to_string(), whole.clone()));
        let asks = match might_be_an_order(&whole) {
            true => t!("asking.do_you_want", request = as_he_asks(&whole)),
            false => t!("meant.did_you_mean", request = whole),
        };
        Reply::did_you_mean(asks)
            .choice(t!("reply.yes"), whole)
            .choice(t!("reply.no"), "no")
    }
}
