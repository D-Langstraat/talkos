//! Asking twice before believing it.
//!
//! A small model answers "who was the drummer of ..." with a name, whether it
//! knows one or not. What it knows, it says again when it is asked again. What
//! it made up comes out different each time. So an answer to a question with
//! one right answer is tried a second and a third time, in a few words, and
//! when no name and no number comes back, it isn't said.

use std::collections::BTreeSet;

use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

const TRIES: usize = 2;

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a question about the world has one right answer: a name, a place,
/// a year or a number.
pub(super) fn wants_a_fact(question: &str) -> bool {
    let words = words_of(question);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let theirs = [
        "i", "me", "my", "mine", "we", "us", "our", "you", "your", "yours", "should", "would",
        "could", "can", "do", "it", "this", "that",
    ];
    if words.len() < 3 || words.len() > 25 || words.iter().any(|w| theirs.contains(w)) {
        return false;
    }
    let (first, second) = (words[0], words[1]);
    let how = [
        "many", "much", "tall", "high", "old", "far", "long", "big", "deep", "heavy", "fast",
        "large", "wide",
    ];
    let what = [
        "year", "country", "city", "date", "day", "person", "actor", "author", "band", "singer",
        "team", "town", "state", "river", "language",
    ];
    match first {
        "who" | "when" | "where" | "whose" => true,
        "how" => how.contains(&second),
        "which" => true,
        "what" => {
            // "The largest ocean" is one, "the capital of Peru" is one.
            let most = |w: &&str| *w == "most" || w.len() > 4 && w.ends_with("est");
            what.contains(&second)
                || ["is", "was", "are", "were"].contains(&second)
                    && words.contains(&"the")
                    && (words.contains(&"of") || words.iter().any(most))
        }
        _ => false,
    }
}

/// The names and numbers of an answer that the question didn't have.
fn facts_in(answer: &str, question: &str) -> BTreeSet<String> {
    let asked: BTreeSet<String> = words_of(question).into_iter().collect();
    let mut facts = BTreeSet::new();
    for sentence in answer.split(['.', '!', '?', '\n']).map(str::trim) {
        // "3.794" and "3,794" have been cut or not: digits are enough.
        for word in sentence.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            let digits: String = word.chars().filter(char::is_ascii_digit).collect();
            if !digits.is_empty() {
                facts.insert(digits);
                continue;
            }
            let low = word.to_lowercase();
            let name = word.starts_with(char::is_uppercase);
            let small = [
                "the", "a", "an", "in", "it", "he", "she", "they", "i", "is", "of", "this", "that",
                "these", "there", "its", "his", "her", "their", "on", "at", "about", "yes", "no",
                "as", "while", "after", "before", "around", "during",
            ];
            if name && low.len() > 1 && !asked.contains(&low) && !small.contains(&low.as_str()) {
                facts.insert(low);
            }
        }
    }
    facts
}

/// Whether another try says the same: a name of it, or nearly the number.
fn says_the_same(facts: &BTreeSet<String>, again: &str, question: &str) -> bool {
    let other = facts_in(again, question);
    // Without capital letters a name is still a name.
    let words: BTreeSet<String> = words_of(again).into_iter().collect();
    facts.iter().any(|fact| {
        if other.contains(fact) || words.contains(fact) {
            return true;
        }
        let Ok(number) = fact.parse::<f64>() else {
            return false;
        };
        // A year is right or wrong, and a height can be rounded.
        let off = if (1000.0..2100.0).contains(&number) {
            0.001
        } else {
            0.03
        };
        other
            .iter()
            .filter_map(|w| w.parse::<f64>().ok())
            .any(|x| number > 0.0 && ((x - number) / number).abs() <= off)
    })
}

/// Something of theirs can have a place too, on this computer.
pub(super) fn asks_where(question: &str) -> bool {
    words_of(question).first().is_some_and(|w| w == "where")
}

impl Assistant {
    /// Who painted what and how far the moon is, asked with words that also
    /// fit something on this computer. Only what the model says twice.
    pub(super) fn known_of_the_world(&mut self, question: &str) -> Option<Reply> {
        let short = self.general_knowledge(question)?;
        let facts = facts_in(&short, question);
        let ask = t!("sure.in_a_few_words", question = question);
        let sure = !facts.is_empty()
            && (0..TRIES).any(|_| {
                let again = self.brain.try_out(&ask).unwrap_or_default();
                says_the_same(&facts, &again, question)
            });
        sure.then(|| Reply::say(short).for_anyone())
    }

    /// Whether no look at this computer could answer it, as the model sees it.
    pub(super) fn is_about_the_world(&self, question: &str) -> bool {
        let ask = t!("sure.computer_or_world", question = question);
        let says = self.brain.in_short(&ask).unwrap_or_default();
        says.trim().to_lowercase().starts_with("world")
    }

    /// The question alone, without this computer around it. Nothing when the
    /// model says that it doesn't know.
    pub(super) fn general_knowledge(&self, question: &str) -> Option<String> {
        let ask = t!("sure.in_a_sentence", question = question);
        let short = self.brain.in_short(&ask)?;
        let short = short.lines().next().unwrap_or_default().trim().to_string();
        let knows = !short.is_empty()
            && !short.to_lowercase().contains("unknown")
            && !super::looked_up::admits_it(&short);
        knows.then_some(short)
    }

    /// The answer as it is, or that nobody here knows.
    pub(super) fn if_it_is_sure(&mut self, question: &str, reply: Reply) -> Reply {
        let facts = facts_in(&reply.text, question);
        if facts.is_empty() {
            return reply;
        }
        let ask = t!("sure.in_a_few_words", question = question);
        let mut tries = Vec::new();
        for _ in 0..TRIES {
            match self.brain.try_out(&ask) {
                Some(again) if says_the_same(&facts, &again, question) => return reply,
                Some(again) => tries.push(again),
                None => return reply,
            }
        }
        // Asked without a chat around it, it may know after all.
        let other = self.general_knowledge(question).filter(|short| {
            let facts = facts_in(short, question);
            tries
                .iter()
                .any(|again| says_the_same(&facts, again, question))
        });
        if let Some(text) = other {
            return Reply { text, ..reply };
        }
        self.log(
            "INFO",
            "an answer that came out different each time, not said",
        );
        Reply {
            took_ms: reply.took_ms,
            source: reply.source,
            ..Reply::say(t!("sure.i_dont_know"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_questions_have_one_right_answer() {
        for yes in [
            "who was the drummer of the brass otters",
            "when did the vasa sink?",
            "how tall is mount erebus",
            "what is the capital of norway",
            "which year did the museum open",
            "what is the largest ocean",
            "which planet is the largest",
        ] {
            assert!(wants_a_fact(yes), "{yes}");
        }
        for no in [
            "who are you",
            "what should I cook",
            "how do i bake bread",
            "how is bread made",
            "what is love",
            "how loud is it",
            "where did I put my keys",
            "tell me a joke",
        ] {
            assert!(!wants_a_fact(no), "{no}");
        }
    }

    #[test]
    fn the_same_fact_is_heard_in_other_words() {
        let same = |question: &str, one: &str, two: &str| {
            says_the_same(&facts_in(one, question), two, question)
        };
        let q = "when did the vasa sink";
        assert!(same(q, "The Vasa sank on August 10, 1628.", "In 1628"));
        assert!(!same(q, "The Vasa sank in 1628.", "In 1682, near Oslo"));
        let q = "how tall is mount erebus";
        assert!(same(
            q,
            "Mount Erebus is 3,794 meters tall.",
            "about 3795 m"
        ));
        assert!(!same(q, "It is 3,794 meters tall.", "4892 metres"));
        let q = "who was the drummer of the brass otters";
        assert!(!same(q, "The drummer was Ben Kowalski.", "Tom Hale"));
        assert!(same(q, "The drummer was Pavel Lund.", "pavel lund"));
        // Nothing in it that could be checked.
        assert!(facts_in("I don't know who that was.", q).is_empty());
    }
}
