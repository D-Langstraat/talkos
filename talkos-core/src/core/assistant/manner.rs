//! How this one person says things.
//!
//! Everybody has their own words. When a request that I didn't know turned out
//! to mean something I do, that is worth more than the one sentence: "whip out
//! the calculator" also says what "whip out my photos" wants. So what was said
//! and what it meant are kept, on this computer only, and the next request is
//! read with them, before any model is asked.
//!
//! It only ever turns one request into another, which goes the same way as if
//! it had been typed. Nothing learned here can skip a question.

use super::{righted, sense};

/// What someone wants who says `text`, going by what `said` turned out to mean.
pub(super) fn read(said: &str, meant: &str, text: &str) -> Option<String> {
    if same(said, text) {
        return Some(meant.to_string());
    }
    let (said, meant, words) = (split(said), split(meant), split(text));
    let slot = shared(&said, &meant)?;
    let (before, after) = (&said[..slot.in_said], &said[slot.in_said + slot.length..]);
    // Without words of their own around it, there is nothing to go by.
    if !telling(before) && !telling(after) {
        return None;
    }
    let low = |all: &[String]| -> Vec<String> { all.iter().map(|w| plain(w)).collect() };
    let (before, after, all) = (low(before), low(after), low(&words));
    let room = all.len().checked_sub(before.len() + after.len())?;
    if !(1..=6).contains(&room) || !all.starts_with(&before) || !all.ends_with(&after) {
        return None;
    }
    let name = &words[before.len()..before.len() + room];
    // The name of something isn't a word for what to do with it.
    if name.iter().all(|word| sense::is_known(&plain(word))) {
        return None;
    }
    let mut whole = meant[..slot.in_meant].to_vec();
    whole.extend(name.iter().cloned());
    whole.extend(meant[slot.in_meant + slot.length..].iter().cloned());
    let whole = whole.join(" ");
    Some(whole.trim_end_matches([',', '.', '!', '?']).to_string())
}

/// Whether a lesson says anything about other requests, or only names things.
pub(super) fn has_a_slot(said: &str, meant: &str) -> bool {
    shared(&split(said), &split(meant)).is_some()
}

struct Slot {
    in_said: usize,
    in_meant: usize,
    length: usize,
}

/// The name that stands in both: "calculator".
fn shared(said: &[String], meant: &[String]) -> Option<Slot> {
    let (a, b): (Vec<String>, Vec<String>) = (
        said.iter().map(|w| plain(w)).collect(),
        meant.iter().map(|w| plain(w)).collect(),
    );
    let mut best: Option<Slot> = None;
    for i in 0..a.len() {
        for j in 0..b.len() {
            let length = a[i..]
                .iter()
                .zip(&b[j..])
                .take_while(|(x, y)| x == y)
                .count();
            let names = a[i..i + length]
                .iter()
                .any(|w| !w.is_empty() && !sense::is_known(w) && !sense::is_filler(w));
            if names && best.as_ref().is_none_or(|slot| length > slot.length) {
                best = Some(Slot {
                    in_said: i,
                    in_meant: j,
                    length,
                });
            }
        }
    }
    best
}

fn telling(words: &[String]) -> bool {
    words.iter().any(|word| !sense::is_filler(&plain(word)))
}

/// The same words that matter, in any order and with any politeness.
pub(super) fn same(said: &str, text: &str) -> bool {
    let (a, b) = (telling_words(said), telling_words(text));
    !a.is_empty() && a == b
}

/// Nearly the same: most of what was said, a word of their own in it, and
/// nothing that turns it around. That is worth a question, and no more.
pub(super) fn near(said: &str, text: &str) -> bool {
    let (a, b) = (telling_words(said), telling_words(text));
    let both: Vec<&String> = a.iter().filter(|w| b.contains(w)).collect();
    let all = a.len() + b.len() - both.len();
    let turns = |words: &[String]| -> Vec<String> {
        let turns =
            |w: &&String| TURNS.contains(&w.as_str()) || w.chars().any(|c| c.is_ascii_digit());
        words.iter().filter(turns).cloned().collect()
    };
    let own = both.iter().any(|w| !sense::is_known(w));
    own && both.len() * 5 >= all * 3 && turns(&a) == turns(&b)
}

/// With one of these it says something else.
const TURNS: &[&str] = &[
    "no", "not", "never", "dont", "on", "off", "up", "down", "more", "less", "in", "out", "back",
];

/// What is left without the small words, the same however it's written.
fn telling_words(text: &str) -> Vec<String> {
    let mut all: Vec<String> = split(text)
        .iter()
        .map(|word| plain(word).replace('\'', ""))
        .filter(|word| {
            TURNS.contains(&word.as_str())
                || !word.is_empty()
                    && !sense::is_filler(word)
                    && !righted::is_around(word)
                    && ![
                        "my", "me", "this", "that", "them", "would", "ya", "of", "already", "yet",
                        "finally", "rn", "quick", "quickly", "asap",
                    ]
                    .contains(&word.as_str())
        })
        // "Runnin" is "running".
        .map(|word| match word.len() > 5 && word.ends_with("in") {
            true => word + "g",
            false => word,
        })
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn split(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_string).collect()
}

fn plain(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
        .replace('\u{2019}', "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lesson_covers_everything_said_the_same_way() {
        let read = |text: &str| read("whip out the calculator", "open calculator", text);
        assert_eq!(
            read("whip out the calculator").as_deref(),
            Some("open calculator")
        );
        assert_eq!(
            read("whip out the calculator please").as_deref(),
            Some("open calculator")
        );
        assert_eq!(
            read("Whip out the Lakeside pictures!").as_deref(),
            Some("open Lakeside pictures")
        );
        assert_eq!(read("wipe the calculator"), None);
        assert_eq!(read("whip out"), None);
    }

    #[test]
    fn a_lesson_without_a_name_is_only_itself() {
        let read = |text: &str| read("shush the box", "mute the sound", text);
        assert_eq!(
            read("hey shush that box now").as_deref(),
            Some("mute the sound")
        );
        assert_eq!(read("shush the dog"), None);
    }

    #[test]
    fn a_bare_name_teaches_nothing_about_others() {
        assert_eq!(read("the grobnik", "open grobnik", "the weather"), None);
    }
}
