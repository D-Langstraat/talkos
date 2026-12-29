//! Who reads a sentence first: a quick rule or the model.
//!
//! A rule is instant and never tires, and it only sees the words it knows. So
//! it answers when it is a sure thing: when every word that says something went
//! into what it understood. Everything else is read by the model, whole, before
//! anyone says that it can't be done or found. Whatever comes of it, what is
//! about to happen passes the same checks as ever, and those are last.

use super::engine::{is_told_to, Assistant, OnProgress, Session};
use super::intent::Intent;
use super::reading;
use super::reply::Reply;
use super::understand::exactly;

use crate::core::desktop::apps::Found;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// The rules first, whatever they leave lying.
    Rules,
    /// The model first, for everything that is said in words, until they said
    /// it once: from then on these very words are known. Nobody's idea of how
    /// people talk is built in.
    #[default]
    Model,
    /// A rule when it takes in every word, and else the model.
    Sure,
}

/// A question, by how it is built. "Can you" asks for something to be done.
pub(super) fn only_asks(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let mut words = low.split(|c: char| !c.is_alphanumeric() && c != '\'');
    let first = words.next().unwrap_or_default();
    // "When the battery is low, slow down" says when to do it.
    const ASKED: &[&str] = &[
        "is", "are", "was", "were", "does", "do", "did", "has", "have", "had", "will", "would",
        "can", "could", "should", "to", "am", "s", "exactly", "else", "on", "in", "about",
    ];
    if ["when", "where"].contains(&first) && !low.contains('?') {
        return words.next().is_none_or(|next| ASKED.contains(&next));
    }
    [
        "is", "are", "was", "were", "does", "do", "did", "has", "have", "should", "why", "which",
        "how", "what", "what's", "who", "when", "where", "am",
    ]
    .contains(&first)
        && !low.starts_with("are you able to ")
}

/// "What time is it and turn on the light" asks first and then says what to do.
pub(super) fn only_asks_all_along(text: &str) -> bool {
    let low = text.to_lowercase();
    let then = low
        .split(',')
        .flat_map(|part| part.split(" and "))
        .skip(1)
        .map(|part| part.trim().trim_start_matches("then "));
    only_asks(text) && !then.into_iter().any(is_told_to)
}

pub(super) fn whether_he_can(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    [
        "are you able to ",
        "would you be able to ",
        "is it possible to ",
        "is there a way to ",
        "is there any way to ",
        "do you know how to ",
    ]
    .iter()
    .any(|start| low.starts_with(start))
}

pub(super) fn is_small(word: &str) -> bool {
    SMALL.contains(&word)
}

/// Words that say nothing about what is wanted. All others do, also those that
/// no rule here ever heard of.
const SMALL: &[&str] = &[
    "a", "an", "the", "my", "your", "yourself", "me", "i", "you", "it", "its", "to", "of", "in",
    "on", "at", "for", "with", "and", "is", "are", "be", "please", "hey", "hi", "ok", "okay",
    "paco", "talkos", "can", "could", "would", "will", "do", "does", "want", "i'd", "id", "like",
    "let", "let's", "lets", "thanks", "thank", "now", "what", "what's", "whats", "show", "tell",
    "give", "get", "go", "there", "here", "this", "that",
];

/// Whether what a rule makes of a sentence takes in every word that means
/// something. In the place of each, a word that nobody knows has to make a
/// difference: a rule that reads the same with it never looked at that word,
/// and has no right to answer for the whole.
fn takes_in_every_word<T: PartialEq>(text: &str, reads: &dyn Fn(&str) -> Option<T>) -> bool {
    let Some(reading) = reads(text) else {
        return false;
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > MANY {
        return false;
    }
    words.iter().enumerate().all(|(at, word)| {
        let bare = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
            .replace('\u{2019}', "'");
        if bare.is_empty() || SMALL.contains(&bare.as_str()) {
            return true;
        }
        let mut other = words.clone();
        other[at] = "qzxwv";
        reads(&other.join(" ")).as_ref() != Some(&reading)
    })
}

/// "12 times 30" isn't wording.
pub(super) fn is_a_plain_sum(text: &str) -> bool {
    matches!(exactly(text), Some(Intent::Calculate(_))) && takes_in_every_word(text, &reading::of)
}

/// Whoever says this much has more to say than one order.
const MANY: usize = 25;

impl Assistant {
    /// The whole sentence, read by the model. `None` leaves it to the rules.
    /// An order that says exactly what to do, and no guess about it is left.
    pub(super) fn as_settled(
        &mut self,
        session: &mut Session,
        order: &str,
        progress: OnProgress,
    ) -> Reply {
        self.settled = true;
        let reply = self.answer(session, order, progress);
        self.settled = false;
        reply
    }

    /// What they said these words mean, when that is something to do. A word
    /// for a time or a person only helps to understand them.
    pub(super) fn what_they_told_me(&self, text: &str) -> Option<String> {
        let low = text.to_lowercase();
        let opened = || self.learned.told_to_mean(low.strip_prefix("open ")?);
        let meant = self.learned.told_to_mean(text).or_else(opened)?;
        if let Found::One(app) = self.app_called(meant) {
            return Some(format!("open {}", app.name));
        }
        self.knows(meant).then(|| meant.to_string())
    }

    /// Whether this is an order that he can do once somebody read it out of a
    /// loose sentence.
    pub fn knows_the_order(&self, order: &str) -> bool {
        self.knows(order) && (self.left_of_it(order) < 3 || self.is_in_the_menu(order))
    }

    /// The last things they said and what came of each, in one line each.
    pub(super) fn what_came_before(&self, text: &str) -> String {
        self.last_turns(text, false)
    }

    fn last_turns(&self, text: &str, out: bool) -> String {
        // A small model loses the line to read behind a long talk. One that
        // reads the whole chat for its answers has no trouble with it.
        let (most, letters) = match out && self.has_tools() {
            true => (6, 700),
            false => (3, 160),
        };
        // The newest turn may be this very sentence.
        let mut turns = self.turns.iter().rev().peekable();
        turns.next_if(|turn| turn.role == "user" && turn.text == text);
        let shares = self.brain.share_personal;
        let turns = turns.filter(|turn| !out || !turn.private && (!turn.stayed || shares));
        let turns: Vec<_> = turns.take(2 * most).collect();
        let mut said = String::new();
        for turn in turns.into_iter().rev() {
            let line = turn.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let line = crate::core::text::shorten(&line, letters);
            let who = match turn.role {
                "user" => t!("front.they"),
                _ => t!("front.paco"),
            };
            said.push_str(&format!("{who}: {line}\n"));
        }
        said
    }
}

/// "Get rid of it", read as "delete the tmpfs", and that is what the lines
/// before were about.
/// The first `skip` words of the request say what to do with it.
pub(super) fn takes_from_before(request: &str, text: &str, before: &str, skip: usize) -> bool {
    let words = |text: &str| -> Vec<String> {
        let low = text.to_lowercase();
        let all = low.split(|c: char| !c.is_alphanumeric());
        all.filter(|word| word.len() > 2 && !is_small(word))
            .map(str::to_string)
            .collect()
    };
    let (said, before) = (words(text), words(before));
    let mut last = words(request).into_iter().skip(skip);
    last.any(|word| !said.contains(&word) && before.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_be_what_the_lines_before_were_about() {
        let before = "They wrote: make me a ramdisk\nYou: Done, the ramdisk is there.";
        let takes = |request, text| takes_from_before(request, text, before, 1);
        assert!(takes("delete the ramdisk", "get rid of it"));
        assert!(!takes("delete the needle", "drop the needle"));
        assert!(!takes("delete it", "get rid of it"));
    }

    #[test]
    fn a_rule_that_skips_a_word_is_not_sure() {
        // Reads "quiet" wherever it stands.
        let reads = |said: &str| said.contains("quiet").then_some(());
        assert!(takes_in_every_word("please be quiet", &reads));
        assert!(!takes_in_every_word(
            "find me a quiet place to read",
            &reads
        ));
        assert!(takes_in_every_word("volume down", &reading::of));
        assert!(!takes_in_every_word(
            "volume down when the news comes on",
            &reading::of
        ));
    }

    #[test]
    fn a_question_is_known_by_how_it_is_built() {
        assert!(only_asks("when was the last update"));
        assert!(only_asks("when the shop opens?"));
        assert!(!only_asks("when the battery is low slow things down"));
        for asks in ["is it on", "What's running?", "should i turn it off"] {
            assert!(only_asks(asks), "{asks}");
        }
        for orders in [
            "can you turn it on",
            "turn it on",
            "are you able to open it",
        ] {
            assert!(!only_asks(orders), "{orders}");
        }
    }
}
