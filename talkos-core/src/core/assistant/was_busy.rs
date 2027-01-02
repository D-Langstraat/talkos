//! "Why was my computer so slow this morning?": what kept it busy then, from
//! the minutes that were written down.

use chrono::{DateTime, Days, Local, NaiveTime, TimeDelta, TimeZone};
use std::collections::BTreeMap;

use super::changed;
use super::commands;
use super::engine::Assistant;
use super::reply::Reply;
use super::running;
use crate::core::busy::Minute;
use crate::t;

/// Busy minutes with less than this between them are one stretch.
const ONE_STRETCH: TimeDelta = TimeDelta::minutes(6);
/// More than this many programs is a list that nobody reads.
const MOST: usize = 3;

/// The part of the past that is asked about.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct When {
    pub from: DateTime<Local>,
    pub to: DateTime<Local>,
}

fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == ':'))
        .map(|w| w.trim_matches([':', '\'']))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub(super) fn understand(text: &str) -> Option<When> {
    understand_at(text, Local::now())
}

fn understand_at(text: &str, now: DateTime<Local>) -> Option<When> {
    let words = words_of(text);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let near = |a: &[&str], b: &[&str]| has(a) && has(b);
    if words.len() > 22 {
        return None;
    }
    let machine = &[
        "computer",
        "pc",
        "laptop",
        "machine",
        "desktop",
        "system",
        "everything",
        "things",
        "fan",
        "fans",
        "cpu",
        "processor",
        "ram",
        "memory",
        "mouse",
        "screen",
    ];
    let slow = has(&[
        "slow",
        "slower",
        "slowly",
        "slowed",
        "slowing",
        "lag",
        "lags",
        "lagged",
        "laggy",
        "lagging",
        "froze",
        "frozen",
        "freeze",
        "freezing",
        "stutter",
        "stuttering",
        "stuttered",
        "stuck",
        "sluggish",
        "crawling",
        "crawled",
        "choppy",
        "unresponsive",
        "hung",
        "hanging",
    ]);
    let hard = near(
        &["fan", "fans"],
        &["loud", "crazy", "noisy", "spinning", "roaring", "wild"],
    ) || near(
        machine,
        &[
            "hot",
            "warm",
            "busy",
            "overheating",
            "overheated",
            "roaring",
        ],
    );
    let which = has(&["what", "which", "who", "anything", "something"]);
    let used = which
        && (has(&["cpu", "processor", "memory", "ram"])
            || near(&["program", "app"], &["power", "resources", "energy"]))
        && has(&[
            "used", "using", "ate", "eating", "hogging", "hogged", "took", "taking",
        ]);
    // The network has an answer of its own, and so does one program.
    let other = has(&[
        "internet",
        "wifi",
        "wi-fi",
        "network",
        "download",
        "downloads",
        "upload",
        "website",
        "site",
        "page",
        "connection",
        "video",
        "song",
        "music",
    ]);
    if other || !(slow && (has(machine) || has(&["it"])) || hard || used) {
        return None;
    }
    let asks = text.trim_end().ends_with('?')
        || has(&[
            "why", "what", "which", "who", "how", "did", "was", "explain", "tell",
        ]);
    let past = has(&[
        "was", "were", "did", "got", "went", "had", "been", "used", "ate", "froze", "made",
    ]);
    let when = when_at(&words, now);
    // "Why is it so slow this morning" is about more than this moment.
    let at_this_moment = has(&["now", "rn", "currently"]) && !has(&["just"]);
    let past = past || when.is_some() && !at_this_moment;
    if !asks || !past || when.is_none() && !has(&["earlier", "before", "then"]) {
        return None;
    }
    // Without a time it is about today.
    Some(when.unwrap_or(When {
        from: now - TimeDelta::hours(6),
        to: now,
    }))
}

/// The part of the past that the words name.
fn when_at(words: &[String], now: DateTime<Local>) -> Option<When> {
    let word = |i: usize| words.get(i).map_or("", String::as_str);
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let around = |at: DateTime<Local>, wide: TimeDelta| When {
        from: at - wide,
        to: (at + wide).min(now),
    };
    let day = |back: u64| now.date_naive().checked_sub_days(Days::new(back));
    let on = |back: u64, hour: u32| {
        let at = day(back)?.and_time(NaiveTime::from_hms_opt(hour, 0, 0)?);
        Local.from_local_datetime(&at).earliest()
    };
    // "An hour ago", "20 minutes ago", "a few days ago".
    if let Some(ago) = (1..words.len()).find(|i| word(*i) == "ago") {
        let unit = word(ago - 1);
        let count = words[..ago - 1].last().map_or("", String::as_str);
        let n = match count {
            "a" | "an" => 1,
            "few" => 3,
            "couple" | "of" => 2,
            n => commands::number(n).map_or(1, i64::from),
        };
        // No computer is older than that, and there is no such time either.
        let n = n.min(1_000_000);
        let (at, wide) = match unit {
            "second" | "seconds" | "moment" | "bit" | "while" => {
                (now - TimeDelta::minutes(10), TimeDelta::minutes(15))
            }
            "minute" | "minutes" | "min" | "mins" => (
                now - TimeDelta::minutes(n),
                TimeDelta::minutes((n / 3).max(5)),
            ),
            "hour" | "hours" => (
                now - TimeDelta::hours(n),
                TimeDelta::minutes(20 + 10 * n.min(9)),
            ),
            "day" | "days" => {
                let back = n.unsigned_abs();
                let from = on(back, 0)?;
                return Some(When {
                    from,
                    to: from + TimeDelta::hours(24),
                });
            }
            _ => return None,
        };
        return Some(around(at, wide));
    }
    let yesterday = u64::from(has(&["yesterday"]));
    let this_am = words
        .windows(2)
        .any(|two| two[0] == "this" && two[1] == "am");
    let part = if this_am || has(&["morning"]) {
        Some((5, 12))
    } else if has(&["afternoon"]) {
        Some((12, 18))
    } else if has(&["evening", "tonight"]) {
        Some((17, 24))
    } else if has(&["noon", "lunch", "lunchtime"]) {
        Some((11, 14))
    } else {
        None
    };
    // "At 9", "around 3:30 pm": the last time it was that late.
    let clock = words.iter().enumerate().find_map(|(i, w)| {
        let opens = i > 0 && ["at", "around", "about", "near"].contains(&word(i - 1));
        let (bare, half) = match w.strip_suffix("am").map(|b| (b, Some(false))) {
            Some(found) => found,
            None => match w.strip_suffix("pm").map(|b| (b, Some(true))) {
                Some(found) => found,
                None => (w.as_str(), None),
            },
        };
        let next = match word(i + 1) {
            "am" => Some(false),
            "pm" => Some(true),
            _ => None,
        };
        let half = half.or(next);
        let (hour, minute) = bare.split_once(':').unwrap_or((bare, "0"));
        let (hour, minute) = (commands::number(hour)?, minute.parse::<u32>().ok()?);
        let oclock = word(i + 1).starts_with("o'clock") || word(i + 1) == "oclock";
        let digits = bare.starts_with(|c: char| c.is_ascii_digit());
        let sure = opens && digits || oclock || half.is_some() || bare.contains(':');
        (sure && hour < 24 && minute < 60).then_some((hour, minute, half))
    });
    if let Some((hour, minute, half)) = clock {
        let hours: Vec<u32> = match half {
            Some(true) => vec![hour % 12 + 12],
            Some(false) => vec![hour % 12],
            None if hour > 12 || hour == 0 => vec![hour],
            None => vec![hour % 12, hour % 12 + 12],
        };
        let at = |back: u64| {
            hours
                .iter()
                .filter_map(|hour| Some(on(back, *hour)? + TimeDelta::minutes(minute.into())))
                .filter(|at| *at <= now)
                .filter(|at| {
                    use chrono::Timelike;
                    part.is_none_or(|(from, to)| (from..to).contains(&at.hour()))
                })
                .max()
        };
        let at = at(yesterday).or_else(|| at(yesterday + 1))?;
        return Some(around(at, TimeDelta::minutes(30)));
    }
    if let Some((from, to)) = part {
        let begins = on(yesterday, from)?;
        // "This evening" at noon was yesterday's.
        let begins = if begins > now { on(1, from)? } else { begins };
        return Some(When {
            from: begins,
            to: (begins + TimeDelta::hours((to - from).into())).min(now),
        });
    }
    let last_night = words
        .windows(2)
        .any(|two| two[0] == "last" && two[1] == "night");
    if last_night || has(&["overnight"]) {
        return Some(When {
            from: on(1, 18)?,
            to: on(0, 6)?.min(now),
        });
    }
    if yesterday == 1 {
        return Some(When {
            from: on(1, 0)?,
            to: on(0, 0)?,
        });
    }
    if words
        .windows(2)
        .any(|two| two[0] == "just" && two[1] == "now")
    {
        return Some(When {
            from: now - TimeDelta::minutes(15),
            to: now,
        });
    }
    let from = changed::from_in(words, now)?;
    Some(When { from, to: now })
}

/// One program and when it was busy.
struct Busy {
    name: String,
    me: bool,
    stretches: Vec<(DateTime<Local>, DateTime<Local>)>,
    minutes: usize,
    most_of_all: f64,
    kb: u64,
    tight: bool,
}

/// Minutes that belong together, for each program the one that did most
/// first.
fn stretches(all: &[Minute], name_of: impl Fn(&Minute) -> (String, bool)) -> Vec<Busy> {
    let mut found: BTreeMap<String, Busy> = BTreeMap::new();
    for minute in all {
        let (name, me) = name_of(minute);
        let busy = found.entry(name.clone()).or_insert_with(|| Busy {
            name,
            me,
            stretches: Vec::new(),
            minutes: 0,
            most_of_all: 0.0,
            kb: 0,
            tight: false,
        });
        match busy.stretches.last_mut() {
            Some((_, to)) if minute.at - *to <= ONE_STRETCH => *to = minute.at,
            _ => busy
                .stretches
                .push((minute.at - TimeDelta::minutes(1), minute.at)),
        }
        busy.minutes += 1;
        busy.most_of_all = busy.most_of_all.max(minute.of_all);
        busy.kb = busy.kb.max(minute.share.kb);
        busy.tight |= minute.tight;
    }
    let mut all: Vec<Busy> = found.into_values().collect();
    let did = |busy: &Busy| busy.minutes as f64 * busy.most_of_all.max(0.05);
    all.sort_by(|a, b| did(b).total_cmp(&did(a)));
    all
}

impl Assistant {
    /// Who worked the hardest in these minutes, and when.
    pub(super) fn the_busiest(&self, minutes: &[Minute]) -> Option<String> {
        let apps = (self.parts.apps)();
        let all = stretches(minutes, |minute| {
            running::whose(&minute.share.unit, &minute.share.program, &apps)
        });
        let first = all.first()?;
        let (from, to) = first
            .stretches
            .iter()
            .max_by_key(|(from, to)| *to - *from)?;
        let name = match first.me {
            true => t!("slow.i_was").to_string(),
            false => t!("slow.it_was", name = running::first_up(&first.name)),
        };
        Some(t!(
            "slow.earlier",
            who = name,
            part = format!("{:.0}", first.most_of_all * 100.0),
            from = self.at_in_a_sentence(*from),
            count = (*to - *from).num_minutes().max(1)
        ))
    }

    pub(super) fn what_was_busy(&mut self, when: &When) -> Reply {
        let now = Local::now();
        let minutes = self.parts.system.busy_between(when.from, when.to);
        let apps = (self.parts.apps)();
        let all = stretches(&minutes, |minute| {
            running::whose(&minute.share.unit, &minute.share.program, &apps)
        });
        if all.is_empty() {
            let since = self.parts.system.busy_since();
            let text = match since {
                Some(since) if since <= when.to => t!("was_busy.nothing_seen").to_string(),
                Some(since) => {
                    t!(
                        "was_busy.not_that_far_back",
                        since = self.at_in_a_sentence(since)
                    )
                }
                None => t!("was_busy.only_from_now_on").to_string(),
            };
            return self.and_what_else(text, false).choice(
                t!("was_busy.what_does_now"),
                "what is slowing the computer down",
            );
        }
        let clock = |at: DateTime<Local>| self.at_in_a_sentence(at);
        let lines: Vec<String> = all
            .iter()
            .take(MOST)
            .map(|busy| {
                let (from, to) = busy
                    .stretches
                    .iter()
                    .max_by_key(|(from, to)| *to - *from)
                    .copied()
                    .unwrap_or((now, now));
                let name = match busy.me {
                    true => t!("was_busy.me").to_string(),
                    false => running::first_up(&busy.name),
                };
                let long = (to - from).num_minutes();
                let time = match long {
                    0..=2 => t!("was_busy.around", at = clock(from)),
                    _ => t!(
                        "was_busy.from_to",
                        from = clock(from),
                        to = self.at_in_a_sentence(to)
                    ),
                };
                let more = match busy.stretches.len() {
                    1 => String::new(),
                    2 => t!("was_busy.and_once_more").to_string(),
                    n => t!("was_busy.and_more_times", n = n - 1),
                };
                let what = match busy.tight {
                    true => t!("was_busy.held_memory", kb = running::size(busy.kb)),
                    false => t!(
                        "was_busy.had_of_the_processor",
                        part = format!("{:.0}", busy.most_of_all * 100.0)
                    ),
                };
                t!(
                    "was_busy.one",
                    name = name,
                    what = what,
                    time = time,
                    more = more
                )
            })
            .collect();
        let first = &all[0];
        let head = match (first.tight, first.me) {
            (true, _) => t!("was_busy.memory_was_full").to_string(),
            (false, true) => t!("was_busy.that_was_me").to_string(),
            (false, false) => t!("was_busy.it_was", name = running::first_up(&first.name)),
        };
        Reply::say(format!("{head}\n{}", lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::busy::Share;
    use chrono::Timelike;

    /// Friday, 14:30.
    fn friday() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, 18, 14, 30, 0).unwrap()
    }

    fn hours(text: &str) -> Option<(u32, u32, u32, u32)> {
        use chrono::Datelike;
        let when = understand_at(text, friday())?;
        Some((
            when.from.day(),
            when.from.hour(),
            when.to.day(),
            when.to.hour(),
        ))
    }

    #[test]
    fn the_time_is_read_from_the_words() {
        for (text, window) in [
            ("why was my computer so slow this morning", (18, 5, 18, 12)),
            ("what made the fan go crazy an hour ago?", (18, 13, 18, 14)),
            ("why did everything freeze at 9", (18, 8, 18, 9)),
            (
                "why was it so laggy around 9 pm yesterday",
                (17, 20, 17, 21),
            ),
            ("what was using the cpu yesterday", (17, 0, 18, 0)),
            ("why did my laptop get so hot last night", (17, 18, 18, 6)),
            ("why was the pc slow earlier", (18, 8, 18, 14)),
            (
                "what ate all my memory yesterday afternoon",
                (17, 12, 17, 18),
            ),
            (
                "the computer froze just now, what was that?",
                (18, 14, 18, 14),
            ),
        ] {
            assert_eq!(hours(text), Some(window), "{text}");
        }
    }

    fn understood(all: &str) -> (usize, usize) {
        let all: Vec<&str> = all.lines().filter(|l| !l.starts_with('#')).collect();
        let right = all
            .iter()
            .filter(|text| understand_at(text, friday()).is_some())
            .count();
        (right, all.len())
    }

    #[test]
    fn it_is_asked_in_many_ways() {
        let (right, many) = understood(include_str!("../../../tests/people/was_busy.tsv"));
        assert_eq!(right, many);
    }

    /// Never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/was_busy_unseen.tsv");
        let (right, many) = understood(all);
        println!("{right} of {many} right");
        assert!(right * 3 >= many * 2, "only {right}");
    }

    #[test]
    fn now_and_other_things_are_not_the_past_of_this_computer() {
        for text in [
            "why is my computer slow",
            "what is using the cpu",
            "why was the internet slow yesterday",
            "what did i do yesterday",
            "was it hot in denver yesterday",
            "remind me to clean the fan tomorrow",
            "play something slow",
        ] {
            assert_eq!(hours(text), None, "{text}");
        }
    }

    #[test]
    fn minutes_that_belong_together_become_one_stretch() {
        let minute = |hour, min, program: &str, of_all| Minute {
            at: friday()
                .with_hour(hour)
                .and_then(|t| t.with_minute(min))
                .unwrap(),
            share: Share {
                program: program.into(),
                unit: "/x.scope".into(),
                cores: of_all * 4.0,
                kb: 1000,
            },
            of_all,
            tight: false,
        };
        let all = [
            minute(9, 1, "backup", 0.3),
            minute(9, 1, "firefox", 0.6),
            minute(9, 2, "firefox", 0.7),
            minute(9, 6, "firefox", 0.8),
            minute(11, 0, "firefox", 0.5),
        ];
        let found = stretches(&all, |m| (m.share.program.clone(), false));
        assert_eq!(found[0].name, "firefox");
        assert_eq!((found[0].stretches.len(), found[0].minutes), (2, 4));
        assert_eq!(found[1].name, "backup");
    }
}
