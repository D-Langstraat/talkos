// ============================================================================
// File: talkos-core/src/core/assistant/goes_on_from.rs
// Module: Questions that go on from the last answer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "And the one before that?" only means something next to the last answer.
// What it means is for the one who answers. The code hands it what can be
// counted or compared:
//
//   - The day or the year that the last answer was about.
//   - That a question for the search says "it" and names nobody.
//   - That an answer has nothing in it that the last one didn't have.
//
// Each of these is a note and no more. Nothing here changes an answer or keeps
// one back.
//
// Nothing here talks to a model or to the web. It only reads text.
// ============================================================================

use super::engine::Assistant;
use super::from_pages::{cited, has_something_new, years_in};
use crate::t;
use chrono::{Datelike, NaiveDate};

// ============================================================================
// Days in a text
// ============================================================================

/// The days that a text names: "December 20, 2026", "Dec. 20", "20 December".
/// One without a year is the one that lies nearest to `today`: in December,
/// "January 3" is a few days ahead and not a year ago.
pub(super) fn days_in(text: &str, today: NaiveDate) -> Vec<NaiveDate> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // "20th" is 20.
    let as_day = |word: Option<&&str>| -> Option<u32> {
        let word = word?;
        let end = word.find(|c: char| !c.is_ascii_digit());
        let (number, rest) = word.split_at(end.unwrap_or(word.len()));
        let is_day = ["", "st", "nd", "rd", "th"].contains(&rest);
        number
            .parse()
            .ok()
            .filter(|d| is_day && (1..=31).contains(d))
    };
    let as_year = |word: Option<&&str>| -> Option<i32> {
        let year = word.filter(|w| w.len() == 4)?.parse().ok()?;
        (1500..2200).contains(&year).then_some(year)
    };
    let mut all = Vec::new();
    for (at, word) in words.iter().enumerate() {
        // "May" is also a verb, and "mar" hardly a month in small letters.
        if !word.starts_with(char::is_uppercase) {
            continue;
        }
        let short = if *word == "Sept" { "Sep" } else { word };
        let Ok(month) = short.parse::<chrono::Month>() else {
            continue;
        };
        let (day, then) = match as_day(words.get(at + 1)) {
            Some(day) => (Some(day), at + 2),
            None => (as_day(at.checked_sub(1).and_then(|i| words.get(i))), at + 1),
        };
        let month = month.number_from_month();
        all.extend(day.and_then(|day| match as_year(words.get(then)) {
            Some(year) => NaiveDate::from_ymd_opt(year, month, day),
            None => nearest(month, day, today),
        }));
    }
    all
}

/// That day of the year in which it lies nearest to `today`.
pub(super) fn nearest(month: u32, day: u32, today: NaiveDate) -> Option<NaiveDate> {
    let years = [-1, 0, 1].map(|on| today.year() + on);
    let days = years.into_iter();
    days.filter_map(|year| NaiveDate::from_ymd_opt(year, month, day))
        .min_by_key(|one| (*one - today).num_days().abs())
}

/// When something was that an answer tells of, for whoever has to know what
/// "before that" is: its days, or its years where it has no day.
pub(super) fn when_it_was(last: &str, today: NaiveDate) -> Option<String> {
    let mut days = days_in(last, today);
    days.sort();
    days.dedup();
    let mut years = years_in(last);
    years.sort_unstable();
    years.dedup();
    let days: Vec<String> = days
        .iter()
        .map(|day| day.format("%B %-d, %Y").to_string())
        .collect();
    let years: Vec<String> = years.iter().map(i32::to_string).collect();
    let when = if days.is_empty() { years } else { days };
    (!when.is_empty()).then(|| when.join(", "))
}

// ============================================================================
// Before a search goes out
// ============================================================================

/// "Who won the game before that?": whoever searches doesn't know what "that"
/// is. True when nothing in the question has a name and a word stands in for it.
pub(super) fn points_at_nothing(question: &str) -> bool {
    const FOR_A_NAME: [&str; 10] = [
        "he", "she", "they", "him", "her", "them", "his", "their", "it", "its",
    ];
    let mut words = question.split(|c: char| !c.is_alphanumeric());
    let has_a_name = words
        .clone()
        .skip(1)
        .any(|w| w.starts_with(char::is_uppercase) && w.chars().count() > 1);
    let low = question.to_lowercase();
    let that = [
        "before that",
        "after that",
        "that one",
        "that list",
        "that game",
        "that year",
    ];
    !has_a_name
        && (words.any(|w| FOR_A_NAME.contains(&w.to_lowercase().as_str()))
            || that.iter().any(|that| low.contains(that)))
}

// ============================================================================
// After the answer is written
// ============================================================================

impl Assistant {
    /// The last answer, when it stood on a page that was looked up. "24-20"
    /// has no day, and then the answers before it come along up to one that
    /// has: that is still the same game.
    pub(super) fn last_looked_up(&self) -> Option<String> {
        const MOST: usize = 3;
        let before = self.turns.iter().rev().filter(|turn| turn.role != "user");
        let on_pages = before.take_while(|turn| !turn.things.from_where.is_empty());
        let mut said = String::new();
        for turn in on_pages.take(MOST) {
            said = [turn.text.as_str(), &said].join(" ");
            if !days_in(&said, NaiveDate::default()).is_empty() || !years_in(&said).is_empty() {
                break;
            }
        }
        (!said.is_empty()).then(|| said.trim().to_string())
    }

    /// The note for whoever wrote the last answer once more, in other words.
    /// It may be right: "are you sure?" wants the same. So it is told what the
    /// code sees, and decides by itself what to do with it.
    pub(super) fn said_that_already(&self, answer: &str) -> Option<String> {
        let typed = self.was_read.as_deref()?;
        let last = self.last_looked_up()?;
        // The number of a page is no figure of the answer.
        let (says, _) = cited(answer, usize::MAX);
        // "Any time" has neither a name nor a figure, so it repeats nothing.
        let tells = has_something_new(&says, typed) && !says.contains("```");
        if !tells || has_something_new(&says, &[&last, " ", typed].concat()) {
            return None;
        }
        let when = when_it_was(&last, chrono::Local::now().date_naive());
        let when = when.map_or_else(String::new, |day| t!("from_pages.it_was_about", day = day));
        Some(t!("from_pages.the_same_again", when = when))
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The day on which all of these are asked.
    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()
    }

    #[test]
    fn days_are_read_in_the_usual_ways() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        for text in [
            "December 20, 2026",
            "Dec. 20",
            "on the 20 December 2026",
            "Dec 20th",
        ] {
            assert_eq!(days_in(text, today()), [day(12, 20)], "{text}");
        }
        assert_eq!(
            days_in("Sept 3 and Oct 4", today()),
            [day(9, 3), day(10, 4)]
        );
        assert!(days_in("you may 5 times, May be", today()).is_empty());
        // The next one is a few days ahead.
        let next = NaiveDate::from_ymd_opt(2027, 1, 3).unwrap();
        assert_eq!(days_in("January 3", today()), [next]);
    }

    #[test]
    fn when_it_was_is_the_day_or_else_the_year() {
        let when = |text| when_it_was(text, today());
        let last = "No, the Kites lost to the Herons 24-20 on December 25, 2026.";
        assert_eq!(when(last).unwrap(), "December 25, 2026");
        assert_eq!(when("14.2 million in 2024.").unwrap(), "2024");
        assert_eq!(when("Ohio, by far."), None);
    }

    #[test]
    fn a_question_without_a_name_is_noticed() {
        for loose in ["Who won the game before that?", "How old is she?"] {
            assert!(points_at_nothing(loose), "{loose}");
        }
        for whole in [
            "Who did the Kites play before that game?",
            "What is the oldest tree?",
        ] {
            assert!(!points_at_nothing(whole), "{whole}");
        }
    }
}

// END OF FILE
