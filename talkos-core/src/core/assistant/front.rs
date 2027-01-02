// ============================================================================
// File: talkos-core/src/core/assistant/front.rs
// Module: Who Reads First (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Helpers for the choice who reads a sentence first: a quick rule or the
// model.
//
//   - A rule is instant and never tires, and it only sees the words it knows.
//     So it answers when it is a sure thing: when every word that says
//     something went into what it understood.
//   - Everything else is read by the model, whole, before anyone says that it
//     can't be done or found.
//   - Whatever comes of it, what is about to happen passes the same checks as
//     ever, and those are last.
// ============================================================================

use super::engine::{is_told_to, Assistant, OnProgress, Session};
use super::intent::Intent;
use super::reading;
use super::reply::Reply;
use super::understand::exactly;

use crate::core::desktop::apps::Found;
use crate::t;

// ============================================================================
// Public API: Kinds of Sentences
// ============================================================================

/// Who reads a sentence first.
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

/// Returns whether this is a question, by how it is built. "Can you" asks for
/// something to be done, so that is none.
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
    // "Do that when I say web" tells him to, and "do you" asks.
    if first == "do" && !low.contains('?') {
        let what = words.clone().next().unwrap_or_default();
        if ["that", "it", "this", "these", "those"].contains(&what) {
            return false;
        }
    }
    [
        "is", "are", "was", "were", "does", "do", "did", "has", "have", "should", "why", "which",
        "how", "what", "what's", "who", "when", "where", "am",
    ]
    .contains(&first)
        && !low.starts_with("are you able to ")
}

/// Returns whether it only asks, to its very end. "What time is it and turn on
/// the light" asks first and then says what to do, so that gives false.
pub(super) fn only_asks_all_along(text: &str) -> bool {
    let low = text.to_lowercase();
    let then = low
        .split(',')
        .flat_map(|part| part.split(" and "))
        .skip(1)
        .map(|part| part.trim().trim_start_matches("then "));
    only_asks(text) && !then.into_iter().any(is_told_to)
}

/// Returns whether someone asks if Paco can do a thing: "are you able to ...".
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

/// Returns whether a word (in lower case) says nothing about what is wanted.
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

/// Returns whether what a rule makes of a sentence takes in every word that
/// means something.
///
/// `reads` is the rule. In the place of each word, one after another, a word
/// that nobody knows has to make a difference: a rule that reads the same with
/// it never looked at that word, and has no right to answer for the whole.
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

/// Returns whether this is only a sum, like "12 times 30".
pub(super) fn is_a_plain_sum(text: &str) -> bool {
    matches!(exactly(text), Some(Intent::Calculate(_))) && takes_in_every_word(text, &reading::of)
}

/// Whoever says this much has more to say than one order.
const MANY: usize = 25;

// ============================================================================
// Integration Points: The Assistant
// ============================================================================

impl Assistant {
    /// Answers an order that says exactly what to do, where no guess about it is
    /// left. The mark `settled` is set for this one answer and taken off after
    /// it.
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

    /// Returns what they once told Paco that these words mean, when that is
    /// something to do. A word for a time or a person only helps to understand
    /// them, so it gives None.
    pub(super) fn what_they_told_me(&self, text: &str) -> Option<String> {
        let low = text.to_lowercase();
        let opened = || self.learned.told_to_mean(low.strip_prefix("open ")?);
        let meant = self.learned.told_to_mean(text).or_else(opened)?;
        if let Found::One(app) = self.app_called(meant) {
            return Some(format!("open {}", app.name));
        }
        self.knows(meant).then(|| meant.to_string())
    }

    /// Returns whether this is an order that he can do once somebody read it out
    /// of a loose sentence. Less than three of its words may be left over, or it
    /// has to be in the menu.
    pub fn knows_the_order(&self, order: &str) -> bool {
        self.knows(order) && (self.left_of_it(order) < 3 || self.is_in_the_menu(order))
    }

    /// Returns the last things they said and what came of each, in one line each.
    /// `text` is the sentence that is being answered, and is left out.
    pub(super) fn what_came_before(&self, text: &str) -> String {
        self.last_turns(text, false)
    }

    /// Builds those lines, oldest first. With `out` they are for the model in
    /// the cloud: private turns are left out, and turns that stayed here go
    /// along only when the user shares them.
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

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns whether an order got its thing from the lines before: "get rid of
/// it", read as "delete the tmpfs", when those lines were about the tmpfs.
///
/// `request` is the order that was read out of `text`, and `before` holds the
/// lines before. The first `skip` words of the request say what to do with it
/// and don't count.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that a word counts only when it is new in the order and was there
    /// before.
    #[test]
    fn it_can_be_what_the_lines_before_were_about() {
        let before = "They wrote: make me a ramdisk\nYou: Done, the ramdisk is there.";
        let takes = |request, text| takes_from_before(request, text, before, 1);
        assert!(takes("delete the ramdisk", "get rid of it"));
        assert!(!takes("delete the needle", "drop the needle"));
        assert!(!takes("delete it", "get rid of it"));
    }

    /// Proves that a rule that didn't look at a word doesn't count as sure.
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

    /// Proves that questions and orders are told apart.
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

// END OF FILE
