//! What was said, and when, the way it stands beside each message.

use chrono::{DateTime, Datelike, Local, TimeZone};
use serde::{Deserialize, Serialize};

/// Something said, and what came back.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Said {
    pub asked: String,
    pub answer: String,
    /// In seconds since 1970, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

const HOUR: i64 = 3600;

pub fn now() -> DateTime<Local> {
    Local::now()
}

/// "9:06" in the last twelve hours, "9:06 PM" up to a day, and after that
/// "Dec 21, 9:06 PM". A clock that counts to 24 says "21:06" instead.
pub fn beside(at: i64, now: DateTime<Local>, counts_to_24: bool) -> String {
    let Some(time) = Local.timestamp_opt(at, 0).single() else {
        return String::new();
    };
    // A clock that was set back doesn't make a message come from the future.
    let age = (now.timestamp() - at).max(0);
    let clock = match counts_to_24 {
        true => "%-H:%M",
        false => "%-I:%M %p",
    };
    let form = if age <= 12 * HOUR {
        if counts_to_24 { "%-H:%M" } else { "%-I:%M" }.to_string()
    } else if age <= 24 * HOUR {
        clock.to_string()
    } else if time.year() == now.year() {
        format!("%b %-d, {clock}")
    } else {
        format!("%b %-d, %Y, {clock}")
    };
    time.format(&form).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_says_more_as_it_gets_older() {
        let now = Local.with_ymd_and_hms(2026, 12, 23, 9, 30, 0).unwrap();
        let at = |month, day, hour, minute| {
            Local
                .with_ymd_and_hms(2026, month, day, hour, minute, 0)
                .unwrap()
                .timestamp()
        };
        for (at, twelve, twenty_four) in [
            (at(12, 23, 9, 6), "9:06", "9:06"),
            // Last night, eleven hours ago.
            (at(12, 22, 22, 30), "10:30", "22:30"),
            (at(12, 22, 21, 6), "9:06 PM", "21:06"),
            (at(12, 21, 21, 6), "Dec 21, 9:06 PM", "Dec 21, 21:06"),
            (at(1, 2, 0, 5), "Jan 2, 12:05 AM", "Jan 2, 0:05"),
        ] {
            assert_eq!(beside(at, now, false), twelve);
            assert_eq!(beside(at, now, true), twenty_four);
        }
        let last_year = Local
            .with_ymd_and_hms(2025, 6, 1, 14, 0, 0)
            .unwrap()
            .timestamp();
        assert_eq!(beside(last_year, now, false), "Jun 1, 2025, 2:00 PM");
        // The same message, looked at later.
        let said = at(12, 23, 9, 6);
        let evening = Local.with_ymd_and_hms(2026, 12, 23, 21, 30, 0).unwrap();
        assert_eq!(beside(said, evening, false), "9:06 AM");
    }
}
