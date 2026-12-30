// ============================================================================
// File: talkos-core/src/core/assistant/instead.rs
// Module: Instead (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// One word in place of another: "not beans, I meant beets", "I meant 6",
// "no, Tuesday". The request was fine but for one part of it, and this file
// puts the right part in. It is used where corrections are read (meant.rs).
//
//   - How the part is found: in the request itself, by what was said to be
//     wrong, or by being the same sort of thing as what is right. A time
//     stands for a time, and a day for a day.
//   - Careful: when two parts could be meant, nothing is changed.
// ============================================================================

use super::everyday::is_a_color;

/// So many words at most make up one part of a request.
const PART: usize = 4;

const DAYS: &[&str] = &[
    "today",
    "tomorrow",
    "tonight",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "weekdays",
    "weekends",
];
const PARTS_OF_DAY: &[&str] = &["morning", "afternoon", "evening", "night", "noon"];
const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const SIDES: &[&str] = &["left", "right", "top", "bottom", "middle", "center"];
const NUMBERS: &[&str] = &[
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve",
];

// ============================================================================
// Public API: Reading a Correction
// ============================================================================

/// What was wrong, and what is right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Instead {
    pub was: String,
    pub is: String,
}

/// Returns the word in lower case, without the signs around it.
fn bare(word: &str) -> String {
    word.trim_matches(|c: char| ",.!?;\"'".contains(c))
        .to_lowercase()
        .replace('\u{2019}', "'")
}

/// Reads what was wrong and what is right: "not beans, I meant beets", "beets,
/// not beans", "I said beets not beans". None when it is no such correction.
pub(super) fn read(text: &str) -> Option<Instead> {
    let text = text.trim().trim_end_matches(['.', '!', ' ']);
    if text.contains('?') || text.lines().count() > 1 {
        return None;
    }
    let mut words: Vec<&str> = text.split_whitespace().collect();
    const BEFORE: &[&str] = &["no", "nope", "sorry", "oops", "actually", "wait", "paco"];
    while words.len() > 1 && BEFORE.contains(&bare(words[0]).as_str()) {
        words.remove(0);
    }
    let part = |words: &[&str]| {
        let words: Vec<&str> = words
            .iter()
            .map(|w| w.trim_matches(|c: char| ",.;\"".contains(c)))
            .filter(|w| !w.is_empty())
            .collect();
        (1..=PART).contains(&words.len()).then(|| words.join(" "))
    };
    let said = |words: &[&str]| -> usize {
        // Returns how many words "I meant" and the like take up at the start.
        let low: Vec<String> = words.iter().take(3).map(|w| bare(w)).collect();
        let is = |start: &[&str]| {
            low.len() >= start.len() && start.iter().zip(&low).all(|(a, b)| a == b)
        };
        [
            &["but", "i", "meant"][..],
            &["i", "meant"],
            &["i", "mean"],
            &["i", "said"],
            &["i", "wanted"],
            &["but"],
        ]
        .into_iter()
        .find(|start| is(start))
        .map_or(0, <[&str]>::len)
    };
    let not = words.iter().position(|w| bare(w) == "not")?;
    if not == 0 {
        // The part that is wrong ends at a comma, or where "I meant" begins.
        let rest = &words[1..];
        let end = (1..rest.len())
            .find(|at| rest[at - 1].ends_with([',', '.', ';']) || said(&rest[*at..]) > 0)?;
        let is = &rest[end..];
        return Some(Instead {
            was: part(&rest[..end])?,
            is: part(&is[said(is)..])?,
        });
    }
    let is = &words[..not];
    Some(Instead {
        was: part(&words[not + 1..])?,
        is: part(&is[said(is)..])?,
    })
}

/// Reads a value and nothing else, after or before a word that takes something
/// back: "sorry, 25", "no, Tuesday", "make that 7 pm". Returns the value as it
/// was written, or None.
pub(super) fn only_a_value(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > 7 || text.contains('?') {
        return None;
    }
    const BACK: &[&str] = &[
        "no", "nope", "sorry", "oops", "wait", "actually", "rather", "make", "that", "it", "i",
        "mean", "meant", "said", "paco",
    ];
    let takes_back = |w: &&&str| BACK.contains(&bare(w).as_str());
    let start = words.iter().take_while(takes_back).count();
    let end = words.iter().rev().take_while(takes_back).count();
    if start + end == 0 || start + end >= words.len() {
        return None;
    }
    // "It", "that" and "I" alone take nothing back.
    let around = words[..start].iter().chain(&words[words.len() - end..]);
    let clear = around
        .map(|w| bare(w))
        .any(|w| !["it", "that", "i", "paco"].contains(&w.as_str()));
    let value = &words[start..words.len() - end];
    let color = color_at(value) == value.len();
    let fits = value.iter().all(|w| {
        let word = bare(w);
        let word = word.as_str();
        let half = ["am", "pm"].contains(&word);
        sort_of(w).is_some() || half || AROUND.contains(&word) || UNITS.contains(&word)
    });
    let says = fits && value.iter().any(|w| sort_of(w).is_some());
    (clear && (color || says)).then(|| value.join(" "))
}

impl Instead {
    /// Returns the request with the right part in it, or None when the wrong one
    /// was not there exactly once.
    pub(super) fn in_request(&self, last: &str) -> Option<String> {
        let words: Vec<&str> = last.split_whitespace().collect();
        let was: Vec<String> = self.was.split_whitespace().map(bare).collect();
        // "Not the beans" is about beans, so the small word stays as it was.
        let was = match was.first().map(String::as_str) {
            Some("the" | "my" | "a") if was.len() > 1 => &was[1..],
            _ => &was[..],
        };
        // The same for what is right: its "the" goes, unless the request holds
        // it already.
        let is = match last.to_lowercase().contains(&self.is.to_lowercase()) {
            true => self.is.as_str(),
            false => ["the ", "a "]
                .iter()
                .find_map(|start| self.is.strip_prefix(start))
                .unwrap_or(&self.is),
        };
        let mut found = (0..words.len()).filter(|at| {
            was.iter()
                .enumerate()
                .all(|(i, w)| words.get(at + i).is_some_and(|there| bare(there) == *w))
        });
        let at = found.next()?;
        found
            .next()
            .is_none()
            .then(|| put(&words, at, was.len(), is))
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the words with `new` in place of `count` words from `at` on, and
/// with the comma that was behind them.
fn put(words: &[&str], at: usize, count: usize, new: &str) -> String {
    let last = words[at + count - 1];
    let kept = last
        .rfind(|c: char| !",.!?;".contains(c))
        .and_then(|end| last.char_indices().find(|(i, _)| *i > end))
        .map_or("", |(i, _)| &last[i..]);
    let mut all: Vec<String> = words[..at].iter().map(|w| w.to_string()).collect();
    all.push(format!("{new}{kept}"));
    all.extend(words[at + count..].iter().map(|w| w.to_string()));
    all.join(" ")
}

/// The sorts of things that can stand for each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Number,
    Day,
    PartOfDay,
    Month,
    Side,
}

/// Returns what sort of thing a word is, or None. Times like "6:30", "5pm" and
/// "40%" are numbers too.
fn sort_of(word: &str) -> Option<Sort> {
    let word = bare(word);
    let word = word.as_str();
    let digits = word.starts_with(|c: char| c.is_ascii_digit());
    let rest = word.trim_start_matches(|c: char| c.is_ascii_digit() || ":.".contains(c));
    if digits && ["", "%", "am", "pm", "a.m", "p.m"].contains(&rest) || NUMBERS.contains(&word) {
        return Some(Sort::Number);
    }
    [
        (DAYS, Sort::Day),
        (PARTS_OF_DAY, Sort::PartOfDay),
        (MONTHS, Sort::Month),
        (SIDES, Sort::Side),
    ]
    .into_iter()
    .find(|(all, _)| all.contains(&word))
    .map(|(_, sort)| sort)
}

/// Small words that may stand around a value.
const AROUND: &[&str] = &["at", "on", "the", "in", "to", "for", "percent", "all"];
/// What a number can count.
const UNITS: &[&str] = &[
    "second", "seconds", "minute", "minutes", "min", "mins", "hour", "hours", "day", "days",
    "week", "weeks", "percent",
];

/// Returns how many words name a color from here on, or 0 if none does. "Dark
/// blue" is one color, so two words are tried before one.
fn color_at(words: &[&str]) -> usize {
    [2, 1]
        .into_iter()
        .find(|count| {
            let name: Vec<String> = words.iter().take(*count).map(|w| bare(w)).collect();
            name.len() == *count && is_a_color(&name.join(" "))
        })
        .unwrap_or(0)
}

/// Returns the request with its one color changed to the one that was `told`.
/// None when there is no color in it, or more than one.
fn another_color(words: &[&str], told: &[&str]) -> Option<String> {
    if told.is_empty() || color_at(told) != told.len() {
        return None;
    }
    let at = (0..words.len()).find(|at| color_at(&words[*at..]) > 0)?;
    let count = color_at(&words[at..]);
    let more = (at + count..words.len()).any(|at| color_at(&words[at..]) > 0);
    let new: Vec<String> = told.iter().map(|w| bare(w)).collect();
    (!more).then(|| put(words, at, count, &new.join(" ")))
}

// ============================================================================
// Public API: The Same Sort of Thing
// ============================================================================

/// Returns the request with the one thing of the same sort changed: "I meant 6"
/// after "remind me at 5". With two of them it could be either, so that gives
/// None.
pub(super) fn same_sort(last: &str, meant: &str) -> Option<String> {
    let words: Vec<&str> = last.split_whitespace().collect();
    let told: Vec<&str> = meant
        .split_whitespace()
        .filter(|w| !AROUND.contains(&bare(w).as_str()))
        .collect();
    if let Some(whole) = another_color(&words, &told) {
        return Some(whole);
    }
    // "2 hours" and then "1 hour" or "90 minutes".
    if let [number, unit] = told.as_slice() {
        let is_unit = |w: &str| UNITS.contains(&bare(w).as_str());
        if sort_of(number) == Some(Sort::Number) && is_unit(unit) {
            let at = (1..words.len())
                .find(|at| is_unit(words[*at]) && sort_of(words[*at - 1]) == Some(Sort::Number))?;
            return Some(put(&words, at - 1, 2, &told.join(" ")));
        }
    }
    let half = |w: &str| ["am", "pm"].contains(&bare(w).as_str());
    let (new, sort) = match told.as_slice() {
        [one] => (bare(one), sort_of(one)?),
        [one, two] if half(two) => (format!("{} {}", bare(one), bare(two)), sort_of(one)?),
        _ => return None,
    };
    let mut found = (0..words.len()).filter(|at| sort_of(words[*at]) == Some(sort));
    let at = found.next()?;
    if found.next().is_some() {
        return None;
    }
    // "5 pm" stays in the afternoon as "6 pm", and "6 am" takes its place. The
    // same for "5pm" in one word, and for a percent sign.
    let old_half = words.get(at + 1).is_some_and(|w| half(w));
    let own_half = new.ends_with("am") || new.ends_with("pm");
    let was = bare(words[at]);
    let glued = ["am", "pm"].into_iter().find(|h| was.ends_with(h));
    let percent = was.ends_with('%') && !new.ends_with('%');
    let new = match glued.filter(|_| !own_half && sort == Sort::Number) {
        Some(half) => format!("{new}{half}"),
        None if percent => format!("{new}%"),
        None => new,
    };
    Some(put(&words, at, 1 + usize::from(old_half && own_half), &new))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that both parts are found in the usual ways to say it, and that a
    /// "not" in other sentences is left alone.
    #[test]
    fn what_was_wrong_and_what_is_right() {
        for (said, was, is) in [
            ("not beans, i meant beets", "beans", "beets"),
            ("no not beans i meant beets", "beans", "beets"),
            ("beets, not beans", "beans", "beets"),
            ("I said beets not beans.", "beans", "beets"),
            ("sorry, not the dentist, the vet", "the dentist", "the vet"),
            ("not Tuesday but Friday", "Tuesday", "Friday"),
        ] {
            let wanted = Instead {
                was: was.into(),
                is: is.into(),
            };
            assert_eq!(read(said), Some(wanted), "{said}");
        }
        for said in [
            "not that",
            "not now",
            "why not",
            "is it not working?",
            "i do not want the update that came in this morning to run",
        ] {
            assert_eq!(read(said), None, "{said}");
        }
    }

    /// Proves that the right part takes the place of the wrong one, signs
    /// included.
    #[test]
    fn the_right_part_goes_where_the_wrong_one_was() {
        let right = |last: &str, said: &str| read(said).and_then(|i| i.in_request(last));
        assert_eq!(
            right(
                "add tomatoes, beans and corn to my garden list",
                "not beans, i meant beets"
            )
            .as_deref(),
            Some("add tomatoes, beets and corn to my garden list")
        );
        assert_eq!(
            right("remind me to call the dentist", "not the dentist, the vet").as_deref(),
            Some("remind me to call the vet")
        );
        // Nothing of the kind was asked.
        assert_eq!(right("open firefox", "it's fun, not boring"), None);
    }

    /// Proves that a value needs a word that takes something back, and that
    /// nothing else may be said.
    #[test]
    fn a_value_alone_can_take_back_another() {
        for (said, value) in [
            ("sorry, 25", Some("25")),
            ("no, Tuesday", Some("Tuesday")),
            ("make that 7 pm", Some("7 pm")),
            ("sorry, 1 hour", Some("1 hour")),
            ("no, dark blue", Some("dark blue")),
            ("25 I mean", Some("25")),
            ("no wait, at 6:30", Some("at 6:30")),
            ("25", None),
            ("it 25", None),
            ("no", None),
            ("make it bigger", None),
            ("make 3 folders", None),
            ("no, the meeting is tuesday", None),
        ] {
            assert_eq!(only_a_value(said).as_deref(), value, "{said}");
        }
    }

    /// Proves that times, days, sides, colors and lengths replace their own
    /// kind, and that two of a kind change nothing.
    #[test]
    fn a_time_stands_for_a_time() {
        for (last, meant, whole) in [
            (
                "remind me to call mum at 5",
                "6",
                "remind me to call mum at 6",
            ),
            (
                "remind me at 5pm to stretch",
                "6:30",
                "remind me at 6:30pm to stretch",
            ),
            (
                "remind me at 5 pm to stretch",
                "7 am",
                "remind me at 7 am to stretch",
            ),
            (
                "remind me on Tuesday, early",
                "on friday",
                "remind me on friday, early",
            ),
            ("set the volume to 40%", "60", "set the volume to 60%"),
            (
                "put the dock on the left",
                "the right",
                "put the dock on the right",
            ),
        ] {
            assert_eq!(same_sort(last, meant).as_deref(), Some(whole), "{last}");
        }
        assert_eq!(
            same_sort("change the background to all black", "dark blue").as_deref(),
            Some("change the background to all dark blue")
        );
        assert_eq!(
            same_sort("update screen lock to 2 hours", "1 hour").as_deref(),
            Some("update screen lock to 1 hour")
        );
        assert_eq!(same_sort("wake me at 6 and at 7", "8"), None);
        assert_eq!(same_sort("open taxes", "2024"), None);
    }
}

// END OF FILE
