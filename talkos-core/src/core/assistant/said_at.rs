//! What was said, and when, the way it stands beside each message.

use super::engine::{last_lines, SHOWN_LINES};
use super::reply::{Choice, FromWhere, InSight, Reply};
use super::with_tools::Used;
use crate::core::exec::journal::redact;
use crate::t;
use chrono::{DateTime, Datelike, Local, TimeZone};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

/// Something said, and what came back.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Said {
    pub asked: String,
    pub answer: String,
    /// In seconds since 1970, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// They typed a command, so it can run again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bash: bool,
    /// The model in the cloud that answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud: Option<String>,
    /// Pictures that they put beside their words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brought: Vec<InSight>,
    /// What was shown with it, and what can still be done with that.
    #[serde(default, skip_serializing_if = "Things::is_empty")]
    pub things: Things,
}

/// Everything that was shown with an answer besides its words. It stays as long
/// as the chat does, so that nothing in it is gone the next time.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Things {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<InSight>,
    /// Pages on the web that the answer rests on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_where: Vec<FromWhere>,
    /// Buttons that belong to a picture or a file, and not to a question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// What stood on all the others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offered: Vec<String>,
    /// The one of those that they took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<String>,
    /// Commands and what they printed, or a preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Skills that were used for the answer, and what came out of each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used: Vec<Used>,
    /// It was said with the cloud in the talk and holds nothing that has to stay
    /// here, so after a restart the chat goes on with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub goes: bool,
    /// Of a short version of a chat: the last message that it tells about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up_to: Option<i64>,
    /// It was behind a button from the start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
    /// The number under which what the model read for the answer is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<i64>,
    /// Our own line on what changed with the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
}

/// More of an output than this isn't kept with a chat. The end of it is what
/// mostly matters.
const KEPT_OF_AN_OUTPUT: usize = 100_000;

/// The beginning and the end of a very long output, without anything secret.
fn to_keep(output: &str) -> String {
    let output = redact(output);
    let letters = output.chars().count();
    if letters <= KEPT_OF_AN_OUTPUT {
        return output;
    }
    let start: String = output.chars().take(KEPT_OF_AN_OUTPUT / 5).collect();
    let end: String = output
        .chars()
        .skip(letters - KEPT_OF_AN_OUTPUT * 4 / 5)
        .collect();
    let gone = letters - KEPT_OF_AN_OUTPUT;
    [
        &start,
        "\n",
        &t!("said_at.left_out", count = gone),
        "\n",
        &end,
    ]
    .concat()
}

impl Things {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What is shown of the output, and all of it when that is only the end.
    pub fn shown(&self) -> (Option<String>, Option<String>) {
        let Some(all) = &self.output else {
            return (None, None);
        };
        if self.folded {
            return (None, Some(all.clone()));
        }
        let end = last_lines(all, SHOWN_LINES);
        match all.trim_end().lines().count() > SHOWN_LINES {
            true => (Some(end), Some(all.clone())),
            false => (Some(all.clone()), None),
        }
    }

    /// "Open it" and "Save as…" of a file with its whole place in it. "Yes"
    /// and "Which one?" are over once they are answered.
    pub fn of(reply: &Reply) -> Self {
        let a_place = |rest: &str| rest.trim_start_matches('"').starts_with(['/', '~']);
        let belongs = |choice: &&Choice| {
            ["open ", "save a copy of "]
                .iter()
                .any(|start| choice.say.strip_prefix(start).is_some_and(a_place))
        };
        let (choices, others): (Vec<_>, Vec<_>) = match reply.asks {
            true => (Vec::new(), reply.choices.iter().collect()),
            false => reply.choices.iter().partition(belongs),
        };
        let output = reply.all_details.as_ref().or(reply.details.as_ref());
        Self {
            pictures: reply.pictures.clone(),
            from_where: reply.from_where.clone(),
            choices: choices.into_iter().cloned().collect(),
            offered: others.into_iter().map(|one| one.label.clone()).collect(),
            picked: None,
            goes: false,
            up_to: None,
            output: output.map(|all| to_keep(all)),
            used: reply.used.clone(),
            folded: reply.folded || reply.details.is_none(),
            read: reply.read,
            changed: reply.changed.clone(),
        }
    }
}

/// How this desktop writes the time. One for the whole program, because it is
/// one desktop.
static COUNTS_TO_24: AtomicBool = AtomicBool::new(false);

pub(super) fn count_to_24(yes: bool) {
    COUNTS_TO_24.store(yes, Ordering::Relaxed);
}

/// A way to write a time of day, with the clock of this desktop. The words
/// are written for "3:05 PM", and "15:05" goes in its place.
pub(super) fn by_the_clock(form: &str) -> String {
    if COUNTS_TO_24.load(Ordering::Relaxed) {
        form.replace("%-I:%M %p", "%-H:%M")
    } else {
        form.to_string()
    }
}

/// "15:05" the way this desktop writes it.
pub(super) fn time_in_words(time: &str) -> String {
    let read = chrono::NaiveTime::parse_from_str(time, "%H:%M");
    let form = by_the_clock("%-I:%M %p");
    read.map_or(time.to_string(), |time| time.format(&form).to_string())
}

pub fn now() -> DateTime<Local> {
    Local::now()
}

/// "9:06 AM" today, "Yesterday, 9:06 AM", and before that "Dec 21, 9:06 PM",
/// with the year when it is another one. It goes by the day on the calendar,
/// so nobody has to work out which morning it was. A clock that counts to 24
/// says "21:06" instead.
pub fn beside(at: i64, now: DateTime<Local>, counts_to_24: bool) -> String {
    let Some(time) = Local.timestamp_opt(at, 0).single() else {
        return String::new();
    };
    let clock = match counts_to_24 {
        true => "%-H:%M",
        false => "%-I:%M %p",
    };
    let form = match (now.date_naive() - time.date_naive()).num_days() {
        // A clock that was set back doesn't make a message come from the future.
        ..=0 => clock.to_string(),
        1 => t!("said_at.yesterday", clock = clock),
        _ if time.year() == now.year() => format!("%b %-d, {clock}"),
        _ => format!("%b %-d, %Y, {clock}"),
    };
    time.format(&form).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_says_which_day_it_was() {
        let now = Local.with_ymd_and_hms(2026, 12, 23, 9, 30, 0).unwrap();
        let at = |month, day, hour, minute| {
            Local
                .with_ymd_and_hms(2026, month, day, hour, minute, 0)
                .unwrap()
                .timestamp()
        };
        for (at, twelve, twenty_four) in [
            (at(12, 23, 0, 1), "12:01 AM", "0:01"),
            (at(12, 23, 9, 6), "9:06 AM", "9:06"),
            // The clock was set back.
            (at(12, 23, 9, 40), "9:40 AM", "9:40"),
            // Last night, eleven hours ago.
            (
                at(12, 22, 22, 30),
                "Yesterday, 10:30 PM",
                "Yesterday, 22:30",
            ),
            (at(12, 22, 0, 0), "Yesterday, 12:00 AM", "Yesterday, 0:00"),
            (at(12, 21, 23, 59), "Dec 21, 11:59 PM", "Dec 21, 23:59"),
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
        // The same message, before and after midnight.
        let said = at(12, 23, 9, 6);
        let shown = |now| beside(said, now, false);
        let late = Local.with_ymd_and_hms(2026, 12, 23, 23, 59, 59).unwrap();
        assert_eq!(shown(late), "9:06 AM");
        let later = late + chrono::Duration::seconds(1);
        assert_eq!(shown(later), "Yesterday, 9:06 AM");
        let next_year = Local.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(shown(next_year), "Dec 23, 2026, 9:06 AM");
        let new_year = Local.with_ymd_and_hms(2025, 12, 31, 23, 0, 0).unwrap();
        let day_after = Local.with_ymd_and_hms(2026, 1, 1, 8, 0, 0).unwrap();
        assert_eq!(
            beside(new_year.timestamp(), day_after, false),
            "Yesterday, 11:00 PM"
        );
    }
}
