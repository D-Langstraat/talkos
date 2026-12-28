//! "Run night light from 9 pm to 6 am", and from sunset to sunrise.

use chrono::{NaiveTime, Timelike};

use super::engine::Assistant;
use super::reply::Reply;
use super::schedule::time_of_day;
use crate::core::undo::{Hand, Place};
use crate::t;

const WHERE: &str = "org.gnome.settings-daemon.plugins.color";

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Wish {
    Between(NaiveTime, NaiveTime),
    WithTheSun,
}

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

/// 21.5 for half past nine in the evening, the way Ubuntu keeps it.
fn hours(at: NaiveTime) -> String {
    format!("{:?}", f64::from(at.hour()) + f64::from(at.minute()) / 60.0)
}

impl Assistant {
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

#[cfg(test)]
mod tests {
    use super::*;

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
