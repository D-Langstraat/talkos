// ============================================================================
// File: talkos-core/src/core/assistant/night_light.rs
// Module: Night Light (when it is on)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Run night light from 9 pm to 6 am", and from sunset to sunrise.
//
//   - How it works: `understand` reads the times, and `night_light` writes
//     them into Ubuntu's own settings, as one change that can be undone.
//   - Limit: only turning it on or off, without a time, is not read here.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use super::schedule::time_of_day;
use crate::core::undo::{Hand, Place};
use crate::t;
use chrono::{NaiveTime, Timelike};

/// Where Ubuntu keeps the settings of the night light.
const WHERE: &str = "org.gnome.settings-daemon.plugins.color";

/// When the night light should be on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Wish {
    /// From the first time to the second one, over midnight if need be.
    Between(NaiveTime, NaiveTime),
    /// From sunset to sunrise.
    WithTheSun,
}

/// Reads when the night light should be on. Returns None without a time or the
/// sun in the text, and for a question.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .trim()
        .to_lowercase()
        .replace("nightlight", "night light");
    if !low.contains("night light") {
        return None;
    }
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(|w| w.trim_matches(|c: char| ".!?".contains(c)))
        .filter(|w| !w.is_empty())
        .collect();
    let asks = [
        "what", "when", "why", "how", "is", "does", "did", "should", "which",
    ];
    if asks.contains(words.first()?) || words.iter().any(|w| ["don't", "dont", "not"].contains(w)) {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if has(&["sunset", "sundown", "sun"]) {
        return Some(Wish::WithTheSun);
    }
    let from = words.iter().position(|w| ["from", "between"].contains(w))? + 1;
    let at = |i: usize| words.get(i).copied().unwrap_or_default();
    // `sure` is false when nobody said am or pm. `took` is how many words the
    // time had.
    let (begins, sure, took) = time_of_day(at(from), at(from + 1))?;
    let till = from + took;
    if !["to", "until", "till", "and", "through"].contains(&at(till)) {
        return None;
    }
    let (ends, _, _) = time_of_day(at(till + 1), at(till + 2))?;
    // "From 9 to 6" is about the night.
    let begins = match !sure && begins.hour() < 12 {
        true => begins.with_hour(begins.hour() + 12)?,
        false => begins,
    };
    (begins != ends).then_some(Wish::Between(begins, ends))
}

/// Returns a time as hours with a fraction, the way Ubuntu keeps it: 21.5 for
/// half past nine in the evening.
fn hours(at: NaiveTime) -> String {
    // With {:?} a whole number keeps its ".0", and the setting needs that.
    format!("{:?}", f64::from(at.hour()) + f64::from(at.minute()) / 60.0)
}

impl Assistant {
    /// Turns the night light on with these times and returns the answer. If
    /// this desktop has no such setting, it says so.
    pub(super) fn night_light(&mut self, wish: Wish) -> Reply {
        let set = |key: &str, value: String| {
            let place = Place::Setting {
                schema: WHERE.to_string(),
                key: key.to_string(),
            };
            (t!("night_light.name").to_string(), place, value)
        };
        let mut all = vec![set("night-light-enabled", "true".into())];
        let says = match wish {
            Wish::WithTheSun => {
                all.push(set("night-light-schedule-automatic", "true".into()));
                t!("night_light.with_the_sun").to_string()
            }
            Wish::Between(begins, ends) => {
                all.push(set("night-light-schedule-automatic", "false".into()));
                all.push(set("night-light-schedule-from", hours(begins)));
                all.push(set("night-light-schedule-to", hours(ends)));
                let clock = |at: NaiveTime| {
                    at.format(&super::said_at::by_the_clock("%-I:%M %p"))
                        .to_string()
                };
                t!(
                    "night_light.between",
                    from = clock(begins),
                    to = clock(ends)
                )
            }
        };
        let hand = Hand {
            runner: self.parts.runner.as_ref(),
            home: &self.parts.home,
            copies: &self.parts.copies,
        };
        let mut outcome = hand.set_all(&all);
        if !outcome.failed.is_empty() && outcome.set.is_empty() {
            return Reply::sorry(t!("night_light.not_here"));
        }
        outcome.says = says;
        self.changed(t!("night_light.name"), Ok(outcome))
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Times and the sun are read, "from 9 to 6" is the night, and an order
    /// without a time is left alone.
    #[test]
    fn the_night_is_heard() {
        let at = |hour, minute| NaiveTime::from_hms_opt(hour, minute, 0).unwrap();
        for (text, wish) in [
            (
                "run night light from 9 pm to 6 am",
                Some(Wish::Between(at(21, 0), at(6, 0))),
            ),
            (
                "night light between 9 and 6",
                Some(Wish::Between(at(21, 0), at(6, 0))),
            ),
            (
                "turn the nightlight on from 10:30 pm until 7 am",
                Some(Wish::Between(at(22, 30), at(7, 0))),
            ),
            ("night light from sunset to sunrise", Some(Wish::WithTheSun)),
            ("turn on night light", None),
            ("when does night light come on", None),
        ] {
            assert_eq!(understand(text), wish, "{text}");
        }
        assert_eq!(hours(at(21, 30)), "21.5");
        assert_eq!(hours(at(6, 0)), "6.0");
    }
}

// END OF FILE
