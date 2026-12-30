// ============================================================================
// File: talkos-core/src/core/assistant/typed_times.rs
// Module: Typed Times (one form for times and days)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Times and days the way people type them: "755 am", "7.55", "0755", "7a",
// "seven thirty", "week day", "mon-fri". Whatever reads a time gets it in one
// form, so each way has to be known only here.
//
//   - How it fits in: schedule.rs calls `in_one_form` before it looks for a
//     time in a sentence.
//   - Only English is read.
//   - The hard part is what is no time: "room 101", "I sat to read", "250
//     dollars". A number or a short word is only changed when the words
//     around it make it clear.
// ============================================================================

/// The hours in words. The place in the list plus one is the hour.
const HOURS: [&str; 12] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
    "twelve",
];
/// Minutes in words, as in "seven thirty".
const TENS: &[(&str, u32)] = &[
    ("fifteen", 15),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("forty-five", 45),
    ("fifty", 50),
];
/// Each day with its short forms.
const DAYS: &[(&str, &[&str])] = &[
    ("monday", &["mon"]),
    ("tuesday", &["tue", "tues"]),
    ("wednesday", &["wed", "weds"]),
    ("thursday", &["thu", "thur", "thurs"]),
    ("friday", &["fri"]),
    ("saturday", &["sat"]),
    ("sunday", &["sun"]),
];

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the word in lower case without the marks around it.
fn plain(word: &str) -> String {
    word.trim_matches(|c: char| ",.!?".contains(c))
        .to_lowercase()
}

/// Returns the whole name of the day that `word` means, or None.
///
/// "Sat" and "sun" are words too. They are found here as well, so the caller
/// has to check that something beside a short one makes it a day.
fn day(word: &str) -> Option<&'static str> {
    let word = word.trim_end_matches('.');
    DAYS.iter()
        .find(|(whole, short)| {
            word.strip_suffix('s') == Some(whole) || *whole == word || short.contains(&word)
        })
        .map(|(whole, _)| *whole)
}

/// Whether the word is a short form of a day, such as "mon".
fn is_short(word: &str) -> bool {
    DAYS.iter().any(|(_, short)| short.contains(&word))
}

/// Returns "am" or "pm" for any of their forms, such as "a.m." or "p".
fn half(word: &str) -> Option<&'static str> {
    match word.replace('.', "").as_str() {
        "am" | "a" => Some("am"),
        "pm" | "p" => Some("pm"),
        _ => None,
    }
}

/// "755", "0755", "7.55", "7h55", "7:55" as hour and minute. A whole number
/// only when it has three or four digits.
///
/// The third value is true when the hour was typed with a zero in front, as in
/// "07:55". `None` when it is no time of a day.
fn hour_and_minute(word: &str) -> Option<(u32, u32, bool)> {
    let (hour, minute) = match word.split_once([':', '.', 'h']) {
        Some((h, m)) if m.len() == 2 && (1..=2).contains(&h.len()) => (h, m),
        Some(_) => return None,
        None if (3..=4).contains(&word.len()) && word.is_ascii() => word.split_at(word.len() - 2),
        None => return None,
    };
    let zero = hour.len() == 2 && hour.starts_with('0');
    let (hour, minute) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some((hour, minute, zero))
}

/// Returns the time as text, such as "7:05". An hour that was typed with a zero
/// in front keeps it.
fn written((hour, minute, zero): (u32, u32, bool)) -> String {
    match zero {
        true => format!("{hour:02}:{minute:02}"),
        false => format!("{hour}:{minute:02}"),
    }
}

/// Returns the hour that a word such as "seven" names, from 1 to 12, or None.
fn hour_in_words(word: &str) -> Option<u32> {
    let at = HOURS.iter().position(|h| *h == word)?;
    u32::try_from(at + 1).ok()
}

// ============================================================================
// Public API
// ============================================================================

/// The same sentence with its times as "7:55 am" and its days as "monday" and
/// "weekday". What is no time stays as it was typed.
///
/// The words are read from left to right. `said` is the new sentence so far.
/// Each round looks at the word at `i` and those after it, adds what they mean,
/// and moves `i` past the words it used.
pub(super) fn in_one_form(text: &str) -> String {
    let words = apart(text);
    let mut said: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        // `low(0)` is the word at `i` and `low(1)` the next one, plain. Past
        // the end they are empty.
        let low = |n: usize| words.get(i + n).map(|w| plain(w)).unwrap_or_default();
        let before = said.last().map(|w| plain(w)).unwrap_or_default();
        let after_at = ["at", "for", "by", "until", "till", "from"].contains(&before.as_str());
        let word = low(0);
        // "Quarter to eight" is one time, and read as one further on.
        let part_of = said.len().checked_sub(2).map(|at| plain(&said[at]));
        let parts = ["half", "quarter", "five", "ten", "twenty"];
        if ["to", "past", "after", "before"].contains(&before.as_str())
            && part_of.is_some_and(|part| parts.contains(&part.as_str()))
        {
            said.push(words[i].clone());
            i += 1;
            continue;
        }

        // "Business days" and "week days" are weekdays.
        let is_days = |w: &str| ["day", "days"].contains(&w);
        if ["week", "business", "working", "work"].contains(&word.as_str()) && is_days(&low(1)) {
            let many = low(1) == "days";
            if many && !["on", "every", "each"].contains(&before.as_str()) {
                said.push("on".into());
            }
            said.push(if many { "weekdays" } else { "weekday" }.into());
            i += 2;
            continue;
        }
        if ["week-day", "week-days", "workday", "workdays"].contains(&word.as_str()) {
            said.push(
                if word.ends_with('s') {
                    "weekdays"
                } else {
                    "weekday"
                }
                .into(),
            );
            i += 1;
            continue;
        }
        if word == "everyday" && (i == 0 || i + 1 == words.len() || is_a_time(&low(1), &low(2))) {
            said.extend(["every".into(), "day".into()]);
            i += 1;
            continue;
        }
        // "Every single day", "each and every morning".
        if ["every", "each"].contains(&word.as_str()) {
            let skipped = match (low(1).as_str(), low(2).as_str()) {
                ("single", _) => 2,
                ("and", "every") if low(3) == "single" => 4,
                ("and", "every") => 3,
                _ => 1,
            };
            said.push("every".into());
            i += skipped;
            continue;
        }
        if (word.as_str(), low(1).as_str(), low(2).as_str()) == ("on", "the", "weekend") {
            said.extend(["on".into(), "weekends".into()]);
            i += 3;
            continue;
        }
        if ["thru", "til", "-"].contains(&word.as_str()) && day(&before).is_some() {
            said.push("to".into());
            i += 1;
            continue;
        }
        if let Some(whole) = day(&word) {
            let near = |w: &str| {
                [
                    "on", "every", "each", "to", "and", "through", "thru", "-", "from", "next",
                ]
                .contains(&w)
                    || day(w).is_some()
            };
            let next = low(1);
            let ends = i + 1 == words.len();
            if !is_short(&word) {
                said.push(words[i].clone());
                i += 1;
                continue;
            }
            // "I sat to read" is no Saturday.
            // In Rust `&&` binds tighter than `||`: either both sides fit a
            // day, or a range or list goes on with another day.
            let sure = near(&before)
                && (ends || near(&next) || is_a_time(&next, &low(2)) || next == "at")
                || ["to", "through", "thru", "-", "and"].contains(&next.as_str())
                    && day(&low(2)).is_some();
            if sure {
                said.push(whole.into());
                i += 1;
                continue;
            }
        }

        // The times.
        // "am" may stand apart from the number. A lone "a" or "p" may not,
        // because "a" is mostly just a word. Joined to the number, as in "7a",
        // it is clear.
        let next_half = half(&low(1)).filter(|_| low(1).len() > 1);
        let joined = ["a.m", "p.m", "am", "pm", "a", "p"]
            .iter()
            .find_map(|end| Some((word.strip_suffix(end)?.to_string(), half(end)?)))
            .filter(|(number, _)| number.starts_with(|c: char| c.is_ascii_digit()));
        let (number, half_of_day, took) = match (joined, next_half) {
            (Some((number, half)), _) => (number, Some(half), 1),
            (None, Some(half)) => (word.clone(), Some(half), 2),
            (None, None) => (word.clone(), None, 1),
        };
        // "10:15", "1015 pm", "at 0830". A bare number is one only after "at".
        let clear = half_of_day.is_some() || after_at || word.contains(':') || {
            let digits = word.len() == 4 && word.starts_with('0');
            digits && word.bytes().all(|b| b.is_ascii_digit())
        };
        // Adds the "at" that belongs before a time, unless one of its kind is
        // there.
        let at_least = |said: &mut Vec<String>| {
            if !after_at {
                said.push("at".into());
            }
        };
        // A number with a unit behind it is an amount, such as "for 90
        // minutes".
        let is_unit = [
            "minutes", "minute", "min", "mins", "seconds", "hours", "days", "people", "dollars",
            "percent",
        ]
        .contains(&low(took).as_str());
        let found = hour_and_minute(&number).filter(|_| clear && !is_unit);
        if let Some(found) = found {
            at_least(&mut said);
            said.push(written(found));
            said.extend(half_of_day.map(str::to_string));
            i += took;
            continue;
        }
        if let (Some(half), Some(hour)) = (
            half_of_day,
            number
                .parse::<u32>()
                .ok()
                .filter(|h| (1..=12).contains(h))
                .or_else(|| hour_in_words(&number)),
        ) {
            if !after_at {
                said.push("at".into());
            }
            said.push(hour.to_string());
            said.push(half.into());
            i += took;
            continue;
        }
        // "7 55", "seven thirty", "6 15 am".
        let hour = word
            .parse::<u32>()
            .ok()
            .filter(|h| (1..=23).contains(h))
            .or_else(|| hour_in_words(&word));
        let next = low(1);
        let minute = TENS
            .iter()
            .find(|(name, _)| *name == next)
            .map(|(_, m)| *m)
            .or_else(|| next.parse().ok().filter(|m| next.len() == 2 && *m < 60));
        let then = half(&low(2)).filter(|_| low(2).len() > 1);
        if let (Some(hour), Some(minute)) = (hour, minute) {
            let ends = i + 2 >= words.len();
            let goes_on = [
                "every", "each", "on", "to", "in", "tomorrow", "tonight", "today",
            ]
            .contains(&low(2).as_str());
            if then.is_some() || after_at && before != "for" && (ends || goes_on) {
                if !after_at {
                    said.push("at".into());
                }
                said.push(written((hour, minute, false)));
                said.extend(then.map(str::to_string));
                i += 2 + usize::from(then.is_some());
                continue;
            }
        }
        if word == "@" {
            said.push("at".into());
            i += 1;
            continue;
        }
        said.push(words[i].clone());
        i += 1;
    }
    said.join(" ")
}

// ============================================================================
// Internal Helpers: Words Around a Time
// ============================================================================

/// Whether a time begins at `word`. `next` is the word after it. This is a
/// loose look, only used to tell what the word before it means.
fn is_a_time(word: &str, next: &str) -> bool {
    word == "at"
        || word == "@"
        || hour_and_minute(word).is_some()
        || word.starts_with(|c: char| c.is_ascii_digit())
            && (half(next).is_some() || word.ends_with('m'))
}

/// Splits the text into words, with "mon-fri" as three of them and "@9" as
/// two.
fn apart(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        let low = plain(word);
        match low.split_once(['-', '\u{2013}']) {
            Some((a, b)) if day(a).is_some() && day(b).is_some() => {
                words.extend([a.to_string(), "-".into(), b.to_string()]);
            }
            _ => match word
                .strip_prefix('@')
                .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
            {
                Some(rest) => words.extend(["@".into(), rest.to_string()]),
                None => words.push(word.to_string()),
            },
        }
    }
    words
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::in_one_form;

    /// Times and days come out in one form, and sentences without any stay the
    /// same.
    #[test]
    fn times_and_days_in_one_form() {
        for (typed, form) in [
            (
                "open mail at 640 am every week day",
                "open mail at 6:40 am every weekday",
            ),
            (
                "open mail 6.40am mon-fri",
                "open mail at 6:40 am monday to friday",
            ),
            ("at 0640 open mail", "at 06:40 open mail"),
            ("open mail at 6 40 every day", "open mail at 6:40 every day"),
            ("open mail at six thirty", "open mail at 6:30"),
            ("remind me 8pm to call", "remind me at 8 pm to call"),
            (
                "open mail on business days at 9a",
                "open mail on weekdays at 9 am",
            ),
            (
                "open mail every tue and thu",
                "open mail every tuesday and thursday",
            ),
            ("open mail @ 9 pm everyday", "open mail at 9 pm every day"),
        ] {
            assert_eq!(in_one_form(typed), form, "{typed}");
        }
        // No time and no day in it.
        for same in [
            "i sat to read",
            "the sun and the moon",
            "set a timer for 90 minutes",
            "put 250 dollars on the list",
            "open room 101",
            "remind me to buy 300 nails",
            "set the text to 1.25",
            "wait for 200 people",
            "open 1984 by orwell",
            "a man and a plan",
            "make a folder called 2026",
        ] {
            assert_eq!(in_one_form(same), same);
        }
    }
}

// END OF FILE
