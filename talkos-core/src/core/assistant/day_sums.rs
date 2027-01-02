// ============================================================================
// File: talkos-core/src/core/assistant/day_sums.rs
// Module: Day Sums
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Counts with days: how many there are from one to another, and which day it
// is so many weeks before or after one.
//
//   - Why: a model knows what day it is and still gets "how many days until
//     January 1" wrong, because it puts a sum of month lengths together. Here
//     it only names the two days, and the calendar does the counting.
//   - How it fits in: the calculator of the model asks here first. What is no
//     day comes back as None and is read as a plain sum.
//   - A day without a year is the next one there is. After "today -" it is the
//     last one, since that asks how long ago something was.
//   - A month later is the same day of the next month, and not 30 days on.
// ============================================================================

use super::everyday::{day_before, day_named};
use crate::t;

use chrono::{Datelike, Days, Months, NaiveDate};

// ============================================================================
// Reading a day
// ============================================================================

/// A day somebody named, and whether they said of which year.
#[derive(Clone, Copy)]
struct Named {
    day: NaiveDate,
    has_year: bool,
}

/// The day meant by "tomorrow", "2027-01-01", "friday" or "march 3".
fn day(said: &str, today: NaiveDate) -> Option<Named> {
    let said = said.trim().trim_end_matches(['?', '.']).trim();
    let ahead = match said {
        "today" | "now" | "tonight" => Some(0),
        "tomorrow" => Some(1),
        "yesterday" => Some(-1),
        _ => None,
    };
    if let Some(ahead) = ahead {
        let day = today + chrono::Duration::days(ahead);
        return Some(Named {
            day,
            has_year: true,
        });
    }
    for form in ["%Y-%m-%d", "%m/%d/%Y"] {
        if let Ok(day) = NaiveDate::parse_from_str(said, form) {
            return Some(Named {
                day,
                has_year: true,
            });
        }
    }
    if let Some(day) = day_named(said, today) {
        let has_year = said.split_whitespace().any(|word| year(word).is_some());
        return Some(Named { day, has_year });
    }
    // "New year's day 2027": a feast with its year behind it.
    let (feast, last) = said.rsplit_once(' ')?;
    let feast = day_named(feast.trim_end_matches(','), today)?;
    let day = feast.with_year(year(last)?)?;
    Some(Named {
        day,
        has_year: true,
    })
}

/// A year with four digits.
fn year(word: &str) -> Option<i32> {
    let four = word.len() == 4 && word.bytes().all(|b| b.is_ascii_digit());
    four.then(|| word.parse().ok()).flatten()
}

// ============================================================================
// Counting
// ============================================================================

/// What a sum with days comes to, or None when no day is in it.
///
/// "january 1 - today" gives a number of days, and "friday + 3 weeks" a day.
pub(super) fn comes_to(sum: &str, today: NaiveDate) -> Option<String> {
    let low = sum.to_lowercase().replace('\u{2212}', "-");
    let low = low.trim();
    if let Some(counted) = until_or_since(low, today) {
        return Some(counted);
    }
    let (left, sign, right) = parts(low)?;
    if let Some(moved) = moved(left, sign, right, today) {
        return Some(moved);
    }
    (sign == '-').then(|| between(left, right, today)).flatten()
}

/// "Days until march 3", "weeks since june 9" and "days from march 3 to
/// june 9", the way people ask it.
fn until_or_since(low: &str, today: NaiveDate) -> Option<String> {
    let (unit, rest) = low.trim_start_matches("how many ").split_once(' ')?;
    let (word, named) = rest.split_once(' ')?;
    let (later, earlier) = match word {
        "until" | "till" | "til" | "to" => (named, "today"),
        "since" => ("today", named),
        "from" => named
            .split_once(" to ")
            .or_else(|| named.split_once(" until "))?,
        "between" => named.split_once(" and ")?,
        _ => return None,
    };
    let (later, earlier) = match word {
        // The first one of the two is the earlier one here.
        "from" | "between" => (earlier, later),
        _ => (later, earlier),
    };
    let days = between(later, earlier, today)?;
    match unit {
        "days" | "day" => Some(days),
        "weeks" | "week" => {
            let count: f64 = days.split(' ').next()?.parse().ok()?;
            let weeks = format!("{:.1}", count / 7.0);
            let weeks = weeks.trim_end_matches(".0");
            Some(t!("lookups.weeks", count = weeks, days = days))
        }
        _ => None,
    }
}

/// The two sides and the sign between them. A date can have a "-" in it too,
/// so one with room around it counts first.
fn parts(sum: &str) -> Option<(&str, char, &str)> {
    for (sign, mark) in [('+', " + "), ('-', " - "), ('+', "+"), ('-', "-")] {
        if let Some((left, right)) = sum.split_once(mark) {
            return Some((left.trim(), sign, right.trim()));
        }
    }
    None
}

/// A day so many days, weeks, months or years before or after another.
fn moved(left: &str, sign: char, right: &str, today: NaiveDate) -> Option<String> {
    let unit_at = right.find(char::is_alphabetic)?;
    let count = meval::eval_str(right[..unit_at].trim()).ok()?;
    let count = (count.fract() == 0.0 && (0.0..100_000.0).contains(&count)).then_some(count)?;
    let count = count as u32;
    let from = day(left, today)?.day;
    let days = |each: u32| {
        let days = Days::new(u64::from(count) * u64::from(each));
        match sign {
            '+' => from.checked_add_days(days),
            _ => from.checked_sub_days(days),
        }
    };
    let months = |each: u32| {
        let months = Months::new(count * each);
        match sign {
            '+' => from.checked_add_months(months),
            _ => from.checked_sub_months(months),
        }
    };
    let there = match right[unit_at..].trim().trim_end_matches('s') {
        "day" => days(1),
        "week" => days(7),
        "month" => months(1),
        "year" => months(12),
        _ => None,
    }?;
    Some(in_full(there))
}

/// How many days there are from the second day to the first.
fn between(later: &str, earlier: &str, today: NaiveDate) -> Option<String> {
    let (until, mut since) = (day(later, today)?, day(earlier, today)?);
    if since.day > until.day && !since.has_year {
        // "Today - March 3" asks about the last one, and "January 5 -
        // December 20" about the one before that January.
        let last = match until.day == today {
            true => day_before(earlier.trim(), today),
            false => since.day.with_year(since.day.year() - 1),
        };
        since.day = last.unwrap_or(since.day);
    }
    let count = (until.day - since.day).num_days();
    // The day that isn't today, since that is the one they have in mind.
    let which = match until.day == today {
        true => since.day,
        false => until.day,
    };
    Some(match count.abs() {
        1 => t!("lookups.one_day", count = count, date = in_full(which)),
        _ => t!("lookups.days", count = count, date = in_full(which)),
    })
}

/// "Friday, January 1, 2027"
fn in_full(day: NaiveDate) -> String {
    day.format("%A, %B %-d, %Y").to_string()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// All of it is counted from Wednesday, December 30, 2026.
    fn of(sum: &str) -> Option<String> {
        comes_to(sum, NaiveDate::from_ymd_opt(2026, 12, 30).unwrap())
    }

    #[test]
    fn from_one_day_to_another() {
        for (sum, is) in [
            ("january 1 - today", "2 days (Friday, January 1, 2027)"),
            (
                "2027-01-01 - 2026-12-30",
                "2 days (Friday, January 1, 2027)",
            ),
            (
                "days until New Year's Day",
                "2 days (Friday, January 1, 2027)",
            ),
            (
                "new year's day 2027 - today",
                "2 days (Friday, January 1, 2027)",
            ),
            ("friday - today", "2 days (Friday, January 1, 2027)"),
            ("tomorrow - today", "1 day (Thursday, December 31, 2026)"),
            (
                "how many days till march 3",
                "63 days (Wednesday, March 3, 2027)",
            ),
            (
                "weeks until march 3",
                "9 weeks, 63 days (Wednesday, March 3, 2027)",
            ),
            (
                "weeks since december 20",
                "1.4 weeks, 10 days (Sunday, December 20, 2026)",
            ),
            ("march 3 - today", "63 days (Wednesday, March 3, 2027)"),
            ("today - march 3", "302 days (Tuesday, March 3, 2026)"),
            ("days since march 3", "302 days (Tuesday, March 3, 2026)"),
            (
                "january 5 - december 20",
                "16 days (Tuesday, January 5, 2027)",
            ),
        ] {
            assert_eq!(of(sum).as_deref(), Some(is), "{sum}");
        }
    }

    #[test]
    fn so_long_before_or_after_a_day() {
        for (sum, is) in [
            ("friday + 3 weeks", "Friday, January 22, 2027"),
            ("today + 45 days", "Saturday, February 13, 2027"),
            ("today+45 days", "Saturday, February 13, 2027"),
            ("today - 2 weeks", "Wednesday, December 16, 2026"),
            ("friday + 2 weeks", "Friday, January 15, 2027"),
            ("today + 1 month", "Saturday, January 30, 2027"),
            ("2027-01-31 + 1 month", "Sunday, February 28, 2027"),
            ("today + 2 years", "Saturday, December 30, 2028"),
        ] {
            assert_eq!(of(sum).as_deref(), Some(is), "{sum}");
        }
    }

    /// Plain sums are read by the calculator, and nothing in them is a day.
    #[test]
    fn a_plain_sum_is_no_day() {
        for sum in [
            "12 - 5",
            "31 - 30 + 31",
            "2027 - 2026",
            "3 - 1 day",
            "15% of 80",
            "",
        ] {
            assert_eq!(of(sum), None, "{sum}");
        }
    }
}

// END OF FILE
