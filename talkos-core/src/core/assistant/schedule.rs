//! Things at a set time: "open my work apps every weekday at 8".
//!
//! What is kept is the request in the user's own words and when it is due. At
//! that time it goes through the same door as something they type, with the
//! same rules, except that nobody is there to say yes: what needs a yes isn't
//! done, and the user is told so.

use super::at_sign_in;
use super::engine::{Assistant, Pending, Session};
use super::private_chat::Later;
use super::reply::Reply;
use super::said_at;
use crate::core::desktop::PowerAction;
use crate::core::exec::plan::quote;
use crate::core::lang;
use crate::core::todos::{Back, Kind, Run, State, Todo};
use crate::t;
use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveTime, TimeZone, Timelike, Weekday};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Once(DateTime<Local>),
    /// At this time on these days, Monday first. All seven is every day.
    Days {
        at: NaiveTime,
        days: Vec<Weekday>,
    },
    /// Every so many minutes.
    Every(i64),
    /// At the start of a day at the computer. No days are all of them.
    SignIn {
        days: Vec<Weekday>,
        from: Option<NaiveTime>,
        until: Option<NaiveTime>,
    },
    /// Whenever the person types these words.
    Said {
        words: String,
    },
}

const WORK_DAYS: [Weekday; 5] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
];
const ALL_DAYS: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

impl When {
    /// The first time after a moment.
    pub(super) fn next(&self, after: DateTime<Local>) -> Option<DateTime<Local>> {
        match self {
            When::Once(at) => (*at > after).then_some(*at),
            When::Every(minutes) => Some(after + Duration::minutes(*minutes)),
            When::SignIn { .. } | When::Said { .. } => None,
            When::Days { at, days } => (0..8).find_map(|ahead| {
                let day = after.date_naive().checked_add_days(Days::new(ahead))?;
                if !days.contains(&day.weekday()) {
                    return None;
                }
                // When the clocks change, a time can be missing. The next one
                // that exists is close enough.
                let moment = Local
                    .from_local_datetime(&day.and_time(*at))
                    .earliest()
                    .or_else(|| {
                        let later = day.and_time(*at) + Duration::hours(1);
                        Local.from_local_datetime(&later).earliest()
                    })?;
                (moment > after).then_some(moment)
            }),
        }
    }

    pub fn in_words(&self) -> String {
        match self {
            When::Once(at) => {
                let today = Local::now().date_naive();
                let day = match (at.date_naive() - today).num_days() {
                    0 => t!("schedule.today").to_string(),
                    1 => t!("schedule.tomorrow").to_string(),
                    _ => at.format("on %A, %B %-d").to_string(),
                };
                t!("schedule.at", day = day, time = clock(at.time()))
            }
            When::Every(60) => t!("schedule.every_hour").to_string(),
            When::Every(minutes) if minutes % 60 == 0 => {
                t!("schedule.every_hours", count = minutes / 60)
            }
            When::Every(minutes) => t!("schedule.every_minutes", count = minutes),
            When::Days { at, days } => {
                t!("schedule.at_2", days = days_in_words(days), at = clock(*at))
            }
            When::Said { words } => t!("shortcuts.when_you_type", words = words),
            When::SignIn { days, from, until } => {
                let mut says = t!("at_sign_in.when_you_sign_in").to_string();
                if !days.is_empty() && days.len() < 7 {
                    says += &t!("at_sign_in.on_days", days = days_in_words(days));
                }
                says += &match (from.map(clock), until.map(clock)) {
                    (Some(from), Some(until)) => {
                        t!("at_sign_in.between", from = from, until = until)
                    }
                    (Some(from), None) => t!("at_sign_in.after", from = from),
                    (None, Some(until)) => t!("at_sign_in.before", until = until),
                    (None, None) => String::new(),
                };
                says
            }
        }
    }
}

fn days_in_words(days: &[Weekday]) -> String {
    if days.len() == 7 {
        return t!("schedule.every_day_at").to_string();
    }
    if days == WORK_DAYS {
        return t!("schedule.monday_to_friday").to_string();
    }
    let names: Vec<String> = days.iter().map(|d| day_name(*d)).collect();
    t!(
        "schedule.every_day_of",
        days = names.join(t!("schedule.and"))
    )
}

fn clock(at: NaiveTime) -> String {
    at.format(&said_at::by_the_clock("%-I:%M %p")).to_string()
}

fn day_name(day: Weekday) -> String {
    let names = lang::list("schedule.days");
    let name = names.get(day.num_days_from_monday() as usize);
    name.cloned().unwrap_or_else(|| day.to_string())
}

/// As [`understand`] reads it.
fn day_in_english(day: Weekday) -> &'static str {
    [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ][day.num_days_from_monday() as usize]
}

// ---------------------------------------------------------------------------
// Reading a request
// ---------------------------------------------------------------------------

/// What is still open after reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unclear {
    /// "at 8" could be morning or evening.
    HalfOfDay,
    /// "Every day" for something about work.
    Weekend,
    /// "every day", and no time.
    NoTime,
    /// "Set a reminder for June 13", and not of what.
    OfWhat,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub request: String,
    pub remind: bool,
    at: Option<NaiveTime>,
    /// Empty for once.
    days: Vec<Weekday>,
    /// Days from now, for "tomorrow".
    ahead: Option<u64>,
    every: Option<i64>,
    after: Option<i64>,
    /// "When I'm away": no time, and nobody waits for it.
    when_away: bool,
    /// When the day at the computer starts, and between which times.
    pub(super) signed_in: bool,
    from: Option<NaiveTime>,
    until: Option<NaiveTime>,
    /// It makes a sound until someone stops it.
    rings: bool,
    /// The AI filled it into the blanks of a tool, out of an order of theirs.
    from_blanks: bool,
    pub unclear: Option<Unclear>,
}

/// Where a plan comes from that rings when it is time.
const ALARM: &str = "alarm";
/// A plan in words that they typed.
const THEIRS: &str = "in their own words";
/// The computer goes off by such a plan, and they were told a minute ago.
pub(super) const TOLD_THEM: &str = "a minute is left";

/// The time in these words, for an alarm. What else they say is its name.
/// Nobody asks to be woken in the evening without saying so.
pub(super) fn alarm(words: &str, wakes: bool) -> Option<Draft> {
    let mut draft = match understand(&format!("remind me to ring {words}")) {
        Some(draft) => draft,
        // No time yet.
        None if words.split_whitespace().count() <= 3 => Draft {
            request: format!("ring {words}"),
            remind: true,
            unclear: Some(Unclear::NoTime),
            ..Draft::default()
        },
        None => return None,
    };
    draft.rings = true;
    let name = draft.request.trim_start_matches("ring").trim();
    let name = name.trim_start_matches("to ").trim_start_matches("so ");
    if name.split_whitespace().count() > 5 {
        return None;
    }
    draft.request = name.to_string();
    if wakes && draft.unclear == Some(Unclear::HalfOfDay) {
        draft.settle("morning");
    }
    Some(draft)
}

/// "Tidy up my downloads when I'm away": the request without that.
fn for_when_away(text: &str) -> Option<String> {
    const AWAY: &[&str] = &[
        "when i'm away",
        "when im away",
        "when i am away",
        "while i'm away",
        "while im away",
        "while i am away",
        "when i'm gone",
        "while i'm gone",
        "when i'm not here",
        "while i'm not here",
        "when i'm not using the computer",
        "when you have time",
        "when you have a moment",
        "when you get a chance",
        "whenever you have time",
        "in your free time",
        "when nobody is here",
    ];
    let text = text
        .trim()
        .trim_end_matches(['.', '!'])
        .replace('\u{2019}', "'");
    let low = text.to_lowercase();
    if low.len() != text.len() || text.ends_with('?') {
        return None;
    }
    AWAY.iter().find_map(|away| {
        let rest = match (low.strip_suffix(away), low.strip_prefix(away)) {
            (Some(rest), _) => &text[..rest.len()],
            (_, Some(rest)) => &text[text.len() - rest.len()..],
            _ => return None,
        };
        let rest = rest.trim_matches([' ', ',']);
        (!rest.is_empty()).then(|| rest.to_string())
    })
}

/// "At half past six" is "at 6:30", and "at seven" is "at 7".
pub(super) fn with_digits(text: &str) -> String {
    const HOURS: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let text = super::typed_times::in_one_form(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain = |word: &str| {
        word.trim_matches(|c: char| ",.!?".contains(c))
            .to_lowercase()
    };
    let hour = |i: usize| -> Option<u32> {
        let word = plain(words.get(i)?);
        let named = HOURS.iter().position(|h| *h == word);
        let found = named.and_then(|i| u32::try_from(i + 1).ok());
        found.or_else(|| word.parse().ok().filter(|h| (1..=12).contains(h)))
    };
    let mut said: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let after_at = said
            .last()
            .is_some_and(|w| ["at", "for", "by"].contains(&plain(w).as_str()));
        let part = match plain(words[i]).as_str() {
            "half" => Some(30),
            "quarter" => Some(15),
            word => HOURS[4..10]
                .iter()
                .position(|h| *h == word)
                .filter(|at| [0, 5].contains(at))
                .map(|at| if at == 0 { 5 } else { 10 })
                .or((word == "twenty").then_some(20)),
        };
        let way = words.get(i + 1).map(|w| plain(w)).unwrap_or_default();
        if let (Some(part), Some(hour)) = (part, hour(i + 2)) {
            let time = match way.as_str() {
                "past" | "after" => Some((hour, part)),
                "to" | "before" if part < 30 && after_at => Some((hour + 11, 60 - part)),
                _ => None,
            };
            if let Some((hour, minute)) = time {
                if !after_at {
                    said.push("at".to_string());
                }
                said.push(format!("{}:{minute:02}", (hour - 1) % 12 + 1));
                i += 3;
                continue;
            }
        }
        let is_at = said.last().is_some_and(|w| plain(w) == "at");
        // "At one point" is no time.
        let next = words.get(i + 1).map(|w| plain(w)).unwrap_or_default();
        let goes_on = [
            "", "am", "pm", "o'clock", "to", "tomorrow", "today", "every", "tonight",
        ];
        let word = plain(words[i]);
        let named =
            HOURS.contains(&word.as_str()) && (word != "one" || goes_on.contains(&next.as_str()));
        match hour(i).filter(|_| is_at && named) {
            Some(hour) => said.push(hour.to_string()),
            None => said.push(words[i].to_string()),
        }
        i += 1;
    }
    said.join(" ")
}

/// Read "do this at that time". `None` when no time is set, or it is a
/// question.
pub fn understand(text: &str) -> Option<Draft> {
    let (text, when_away) = match for_when_away(text) {
        Some(rest) => (rest, true),
        None => (text.to_string(), false),
    };
    let (text, signed_in) = match at_sign_in::without_the_clause(&text) {
        Some(rest) if !when_away => (rest, true),
        _ => (text, false),
    };
    let text = with_digits(&text);
    let typed: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = typed
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| ",.!?\"".contains(c))
                .to_lowercase()
        })
        .collect();
    let first = low.first()?.as_str();
    let asks = [
        "what", "what's", "when", "why", "how", "who", "did", "is", "was", "do", "does", "where",
        "which", "show", "find", "explain", "if",
    ];
    // "do this at 8am" is no question.
    let do_this = first == "do"
        && low
            .get(1)
            .is_some_and(|w| ["this", "that", "it"].contains(&w.as_str()));
    if asks.contains(&first) && !do_this {
        return None;
    }
    // "Remember that the dog eats at six" is something to know. Only what
    // someone has to do is a plan.
    let has_to = ["to", "must", "should", "gotta"];
    let told = first == "remember" && low.get(1).is_some_and(|w| w == "that");
    if told && !low.iter().any(|w| has_to.contains(&w.as_str())) {
        return None;
    }
    let mut used = vec![false; low.len()];
    let mut draft = Draft {
        request: String::new(),
        remind: false,
        at: None,
        days: Vec::new(),
        ahead: None,
        every: None,
        after: None,
        when_away,
        signed_in,
        from: None,
        until: None,
        rings: false,
        from_blanks: false,
        unclear: None,
    };
    let mut half_unknown = false;
    let mut evening = false;
    let mut i = 0;
    while i < low.len() {
        let word = |n: usize| low.get(i + n).map_or("", String::as_str);
        let took = match (word(0), word(1), word(2)) {
            ("before" | "until", w, half) if signed_in && time_of_day(w, half).is_some() => {
                let (at, _, took) = time_of_day(w, half)?;
                draft.until = Some(at);
                1 + took
            }
            ("after" | "from", w, half) if signed_in && time_of_day(w, half).is_some() => {
                let (at, _, took) = time_of_day(w, half)?;
                draft.from = Some(at);
                1 + took
            }
            ("between", w, half) if signed_in && time_of_day(w, half).is_some() => {
                let (from, _, took) = time_of_day(w, half)?;
                let and = i + 1 + took;
                let at = |n: usize| low.get(n).map_or("", String::as_str);
                let to = time_of_day(at(and + 1), at(and + 2)).filter(|_| at(and) == "and");
                let (until, _, more) = to?;
                draft.from = Some(from);
                // "Between 9 and 5" ends in the afternoon.
                draft.until = match until.hour() < 12 && until <= from {
                    true => until.with_hour(until.hour() + 12),
                    false => Some(until),
                };
                2 + took + more
            }
            ("in", "the", "morning" | "mornings") if signed_in => {
                draft.until = NaiveTime::from_hms_opt(12, 0, 0);
                3
            }
            ("every" | "each", "morning", _) if signed_in => {
                draft.until = NaiveTime::from_hms_opt(12, 0, 0);
                2
            }
            ("only", next, _) if signed_in && ["on", "in", "before", "between"].contains(&next) => {
                1
            }
            ("not" | "never" | "except", "on", "weekends" | "sundays" | "saturdays")
                if signed_in =>
            {
                draft.days = match word(2) {
                    "weekends" => WORK_DAYS.to_vec(),
                    day => ALL_DAYS
                        .into_iter()
                        .filter(|d| Some(*d) != weekday(day))
                        .collect(),
                };
                3
            }
            ("but" | "though", "not" | "only" | "never", _) if signed_in => 1,
            ("on", "work", "day" | "days") => {
                draft.days = WORK_DAYS.to_vec();
                3
            }
            ("at", w, half) if time_of_day(w, half).is_some() => {
                let (at, sure, took) = time_of_day(w, half)?;
                draft.at = Some(at);
                half_unknown = !sure;
                1 + took
            }
            ("in", count, unit) if minutes(count, unit).is_some() => {
                draft.after = minutes(count, unit);
                // "In an hour and 45", "in 1 hour and 45 minutes"
                let and = usize::from(word(3) == "and");
                let more = word(3 + and)
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (1..60).contains(n));
                let named =
                    usize::from(["minutes", "minute", "min", "mins"].contains(&word(4 + and)));
                let of_an_hour = unit.starts_with('h') && (and == 1 || named == 1);
                match (draft.after, more) {
                    (Some(after), Some(more)) if of_an_hour => {
                        draft.after = Some(after + more);
                        4 + and + named
                    }
                    _ => 3,
                }
            }
            ("in", "half", "an") if word(3) == "hour" => {
                draft.after = Some(30);
                4
            }
            ("every", "day", _) | ("each", "day", _) => {
                draft.days = ALL_DAYS.to_vec();
                2
            }
            ("daily", ..) => {
                draft.days = ALL_DAYS.to_vec();
                1
            }
            ("every" | "each", part @ ("morning" | "evening" | "night" | "afternoon"), _) => {
                draft.days = ALL_DAYS.to_vec();
                half_unknown = false;
                if part != "morning" {
                    evening = true;
                }
                2
            }
            ("every" | "each", "weekday" | "workday", _) => {
                draft.days = WORK_DAYS.to_vec();
                2
            }
            ("every", "work", "day") => {
                draft.days = WORK_DAYS.to_vec();
                3
            }
            ("on", "weekdays" | "workdays", _) => {
                draft.days = WORK_DAYS.to_vec();
                2
            }
            ("weekdays", ..) => {
                draft.days = WORK_DAYS.to_vec();
                1
            }
            ("on", "weekends", _) | ("every", "weekend", _) => {
                draft.days = vec![Weekday::Sat, Weekday::Sun];
                2
            }
            ("every" | "each", "hour", _) => {
                draft.every = Some(60);
                2
            }
            ("every", count, unit) if minutes(count, unit).is_some() => {
                draft.every = minutes(count, unit);
                3
            }
            // "Monday to Friday", with or without "from" or "on" before it.
            (from, "to" | "through" | "till" | "until", to)
                if weekday(from).is_some() && weekday(to).is_some() =>
            {
                let (from, to) = (weekday(from)?, weekday(to)?);
                let mut day = from;
                draft.days.push(day);
                while day != to {
                    day = day.succ();
                    draft.days.push(day);
                }
                if i > 0 && ["from", "on", "every", "only"].contains(&low[i - 1].as_str()) {
                    used[i - 1] = true;
                }
                3
            }
            ("on" | "from" | "every", day, "to" | "through" | "till" | "until")
                if weekday(day).is_some() && weekday(word(3)).is_some() =>
            {
                1
            }
            ("every" | "each" | "on", day, _) if weekday(day).is_some() => {
                let named = weekday(day)?;
                let always = word(0) != "on" || day.ends_with('s');
                draft.days.push(named);
                let mut took = 2;
                // "every monday and thursday"
                while word(took) == "and" && weekday(word(took + 1)).is_some() {
                    draft.days.push(weekday(word(took + 1))?);
                    took += 2;
                }
                if !always && !signed_in {
                    // "on friday" is the next one, once.
                    let today = Local::now().weekday().num_days_from_monday();
                    let ahead = (7 + named.num_days_from_monday() - today) % 7;
                    draft.ahead = Some(u64::from(if ahead == 0 { 7 } else { ahead }));
                    draft.days.clear();
                }
                took
            }
            // "On June 13", "for the 13th of June", "on Christmas"
            ("on" | "for" | "the", ..) if a_date(&low[i..]).is_some() => {
                let (ahead, took) = a_date(&low[i..])?;
                draft.ahead = Some(ahead);
                took
            }
            ("tomorrow", part, _) => {
                draft.ahead = Some(1);
                if ["morning", "evening"].contains(&part) {
                    2
                } else {
                    1
                }
            }
            ("tonight", ..) => {
                evening = true;
                1
            }
            _ => 0,
        };
        if took == 0 {
            i += 1;
        } else {
            used[i..(i + took).min(low.len())].fill(true);
            i += took;
        }
    }
    let timed = when_away
        || signed_in
        || draft.at.is_some()
        || draft.after.is_some()
        || draft.every.is_some();
    // A part of the day with "at 8" settles which 8 it is.
    if evening {
        half_unknown = false;
        if let Some(at) = draft.at.filter(|t| t.hour() < 12) {
            draft.at = at.with_hour(at.hour() + 12);
        }
    }
    let morning = low.windows(2).any(|w| {
        ["every", "each", "tomorrow", "this"].contains(&w[0].as_str()) && w[1] == "morning"
    });
    half_unknown &= !morning;

    let rest: Vec<usize> = (0..low.len()).filter(|i| !used[*i]).collect();
    let mut words: Vec<&str> = rest.iter().map(|i| typed[*i]).collect();
    let said = |words: &[&str]| words.join(" ").to_lowercase();
    for start in ["please ", "can you ", "could you ", "and "] {
        if said(&words).starts_with(start) {
            words.drain(..start.split_whitespace().count());
        }
    }
    for start in [
        "set a reminder to ",
        "set a reminder for ",
        "set a reminder about ",
        "set a reminder of ",
        "set a reminder that ",
        "remind me to ",
        "remind me that ",
        "remind me about ",
        "remind me of ",
        "remind me ",
        "tell me to ",
        "set a reminder ",
        "set me a reminder ",
        "make a reminder ",
        "add a reminder ",
    ] {
        if said(&words).starts_with(start) || said(&words) == start.trim() {
            words.drain(..start.split_whitespace().count().min(words.len()));
            draft.remind = true;
            break;
        }
    }
    draft.request = words
        .join(" ")
        .trim_matches(|c: char| ",.!? ".contains(c))
        .to_string();
    let repeats = !draft.days.is_empty();
    let on_a_day = repeats || draft.ahead.is_some();
    let of_what = draft.request.is_empty() && draft.remind && (timed || on_a_day);
    if of_what {
        draft.unclear = Some(Unclear::OfWhat);
        return Some(draft);
    }
    if draft.request.is_empty()
        || !(timed || (on_a_day && draft.remind) || (repeats && is_order(&draft.request)))
    {
        return None;
    }
    // "meet me at 8" is talk. A reminder or something to do is a plan.
    let opens = signed_in && at_sign_in::things_to_open(&draft.request).is_some();
    if !draft.remind && !opens && !is_order(&draft.request) {
        return None;
    }
    let about_work = low
        .iter()
        .any(|w| ["work", "office", "job", "school", "class", "standup"].contains(&w.as_str()));
    draft.unclear = if !timed {
        Some(Unclear::NoTime)
    } else if half_unknown {
        Some(Unclear::HalfOfDay)
    } else if draft.days.len() == 7 && about_work {
        Some(Unclear::Weekend)
    } else {
        None
    };
    Some(draft)
}

/// A day of the year at the start of these words, as days from now, and how
/// many words it takes.
fn a_date(words: &[String]) -> Option<(u64, usize)> {
    let today = Local::now().date_naive();
    let skip = words
        .iter()
        .take_while(|w| ["on", "for", "the"].contains(&w.as_str()))
        .count();
    let words = words.get(skip..)?;
    // The longest that is a date: "June 13 2027" before "June 13".
    (1..=4.min(words.len())).rev().find_map(|count| {
        let said = words[..count].join(" ");
        // "On May" is no day, and a weekday is told from "every Friday" above.
        let is_one = count > 1 || said.starts_with("christmas") || said == "halloween";
        if !is_one || said.ends_with(" of") || said.ends_with(" the") {
            return None;
        }
        let day = super::everyday::day_named(&said, today)?;
        let ahead = u64::try_from((day - today).num_days()).ok()?;
        Some((ahead, skip + count))
    })
}

/// Reads a time that stands by itself: "in 2 hours", "tomorrow at 9", "every
/// weekday at 7:55". `now` is the moment it counts from.
///
/// Returns a draft with the time in it and nothing to do yet. None when there
/// is no hour in it, or when anything else stands there too.
pub(super) fn only_a_time(text: &str, now: DateTime<Local>) -> Option<Draft> {
    let (_, mut draft) = a_time_alone(text)?;
    if draft.unclear == Some(Unclear::HalfOfDay) {
        let hour = draft.at?;
        let evening = hour.with_hour(hour.hour() % 12 + 12)?;
        let once_today = draft.days.is_empty() && draft.ahead.unwrap_or(0) == 0;
        // "At 8" is the next eight o'clock there is. On another day nobody means
        // three at night.
        let is_evening = match once_today {
            true => (hour..evening).contains(&now.time()),
            false => hour.hour() < 6,
        };
        if is_evening {
            draft.at = Some(evening);
        }
        draft.unclear = None;
    }
    draft.unclear.is_none().then_some(draft)
}

/// Returns a time the way it stands in an order: "9 am" is "at 9 am". What can't
/// be read stays as it is.
pub(super) fn in_an_order(text: &str) -> String {
    a_time_alone(text).map_or_else(|| text.to_string(), |(said, _)| said)
}

/// The words as the reader above knows them, and what it read.
fn a_time_alone(text: &str) -> Option<(String, Draft)> {
    /// Stands for what has to be done, so that only the time is left over.
    const IT: &str = "wait";
    let text = text.trim().trim_end_matches(['.', '!']);
    let tries = ["", "at ", "in ", "on "];
    tries.iter().find_map(|start| {
        let said = [start, text].concat();
        let draft = understand(&["remind me to ", IT, " ", &said].concat())?;
        let timed = draft.at.is_some() || draft.after.is_some() || draft.every.is_some();
        let fits = draft.request == IT && !draft.when_away && (timed || draft.signed_in);
        fits.then_some((said, draft))
    })
}

fn is_order(request: &str) -> bool {
    if super::engine::is_known_exactly(request) {
        return true;
    }
    const VERBS: &[&str] = &[
        "open", "start", "launch", "turn", "make", "set", "run", "do", "close", "mute", "unmute",
        "switch", "show", "lock", "check", "update", "copy", "move", "play", "pause", "put",
        "minimize", "say", "read", "restart", "shut", "sleep", "delete", "empty", "back", "time",
    ];
    let first = request.split_whitespace().next().unwrap_or_default();
    VERBS.contains(&first.to_lowercase().as_str())
}

/// "8am", "8:30 pm", "17:00", "8", "noon": the time, whether it is sure, and
/// how many words it took.
pub(super) fn time_of_day(word: &str, next: &str) -> Option<(NaiveTime, bool, usize)> {
    match word {
        "noon" => return Some((NaiveTime::from_hms_opt(12, 0, 0)?, true, 1)),
        "midnight" => return Some((NaiveTime::from_hms_opt(0, 0, 0)?, true, 1)),
        _ => {}
    }
    let bare = word.replace('.', "");
    let (digits, joined) = if let Some(d) = bare.strip_suffix("am") {
        (d.to_string(), Some(false))
    } else if let Some(d) = bare.strip_suffix("pm") {
        (d.to_string(), Some(true))
    } else {
        (bare.clone(), None)
    };
    let next = next.replace('.', "");
    let (evening, took) = match (joined, next.as_str()) {
        (Some(pm), _) => (Some(pm), 1),
        (None, "am") => (Some(false), 2),
        (None, "pm") => (Some(true), 2),
        (None, "o'clock" | "oclock") => (None, 2),
        _ => (None, 1),
    };
    let (hour, minute) = digits.split_once(':').unwrap_or((&digits, "0"));
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    let written_24 = digits.starts_with('0') || hour > 12 || hour == 0;
    let hour = match evening {
        _ if hour > 23 => return None,
        Some(_) if hour > 12 => hour,
        Some(true) => hour % 12 + 12,
        Some(false) => hour % 12,
        None => hour,
    };
    let sure = evening.is_some() || written_24 || hour == 12;
    Some((NaiveTime::from_hms_opt(hour, minute, 0)?, sure, took))
}

fn minutes(count: &str, unit: &str) -> Option<i64> {
    let count: i64 = match count {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "five" => 5,
        "ten" => 10,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" => 30,
        number => number.parse().ok().filter(|n| (1..=10_000).contains(n))?,
    };
    match unit.trim_end_matches('s') {
        "minute" | "min" => Some(count),
        "hour" | "hr" => Some(count * 60),
        _ => None,
    }
}

fn weekday(word: &str) -> Option<Weekday> {
    let word = word.trim_end_matches('s');
    let full = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    full.contains(&word).then(|| word.parse().ok())?
}

impl super::engine::Assistant {}

impl Draft {
    /// The time again, in words this file can read.
    fn time_in_words(&self) -> String {
        let mut words = String::new();
        if let Some(at) = self.at {
            words += &at.format(" at %H:%M").to_string();
        }
        if let Some(minutes) = self.after {
            words += &format!(" in {minutes} minutes");
        }
        if let Some(minutes) = self.every {
            words += &format!(" every {minutes} minutes");
        }
        if self.days.len() == 7 {
            words += " every day";
        } else if self.days == WORK_DAYS {
            words += " every weekday";
        } else {
            let names: Vec<&str> = self.days.iter().map(|d| day_in_english(*d)).collect();
            if !names.is_empty() {
                words += &format!(" every {}", names.join(" and "));
            }
        }
        words
    }

    /// What has to be done at this time. `reminds` only says it then, and
    /// `rings` makes a sound until somebody stops it.
    pub(super) fn for_this(self, request: &str, reminds: bool, rings: bool) -> Self {
        Self {
            request: request.to_string(),
            remind: reminds,
            rings,
            from_blanks: true,
            ..self
        }
    }

    pub(super) fn sign_in(&self) -> When {
        let mut days = self.days.clone();
        days.sort_by_key(Weekday::num_days_from_monday);
        days.dedup();
        When::SignIn {
            days,
            from: self.from,
            until: self.until,
        }
    }

    /// The computer goes off by it, and the order for that was theirs: nobody
    /// fills in such a blank for a question.
    fn goes_off(&self) -> bool {
        use super::intent::Intent;
        let action = super::understand::understand(&self.request);
        self.from_blanks && matches!(action, Some(Intent::Power(_)))
    }

    /// More than one program that always starts, which is the desktop's to do.
    pub(super) fn is_more_than_one_app(&self) -> bool {
        self.signed_in
            && (!self.days.is_empty()
                || self.from.is_some()
                || self.until.is_some()
                || at_sign_in::things_to_open(&self.request).is_none_or(|things| {
                    things.len() > 1
                        || super::setups::understand(&format!("open {}", things[0])).is_some()
                }))
    }

    fn when(&self, now: DateTime<Local>) -> Option<When> {
        if let Some(minutes) = self.every {
            return Some(When::Every(minutes));
        }
        if let Some(minutes) = self.after {
            return Some(When::Once(now + Duration::minutes(minutes)));
        }
        let at = self.at?;
        if !self.days.is_empty() {
            let mut days = self.days.clone();
            days.sort_by_key(Weekday::num_days_from_monday);
            days.dedup();
            return Some(When::Days { at, days });
        }
        let day = now
            .date_naive()
            .checked_add_days(Days::new(self.ahead.unwrap_or(0)))?;
        let moment = Local.from_local_datetime(&day.and_time(at)).earliest()?;
        // "at 8am", said at noon, is tomorrow's.
        let moment = if moment <= now {
            moment.checked_add_days(Days::new(1))?
        } else {
            moment
        };
        Some(When::Once(moment))
    }

    /// The moment, for something that happens once.
    pub(super) fn once(&self, now: DateTime<Local>) -> Option<DateTime<Local>> {
        match self.when(now)? {
            When::Once(at) => Some(at),
            _ => None,
        }
    }

    /// Fill in what was asked. `false` when the answer says nothing about it.
    pub(super) fn settle(&mut self, answer: &str) -> bool {
        let low = answer.to_lowercase();
        let has = |any: &[&str]| any.iter().any(|w| low.contains(w));
        // "Not in the evening" leaves open when then.
        let no = super::yes_or_no::has_a_no(answer);
        if no && !(self.unclear == Some(Unclear::Weekend) && has(&["weekend"])) {
            return false;
        }
        match self.unclear {
            Some(Unclear::HalfOfDay) => {
                let evening = has(&["evening", "pm", "night", "afternoon"]);
                if !evening && !has(&["morning", "am"]) {
                    return false;
                }
                if let Some(at) = self.at.filter(|_| evening) {
                    self.at = at.with_hour(at.hour() % 12 + 12);
                }
            }
            Some(Unclear::Weekend) => {
                if no || has(&["weekday", "fri", "work day", "workday"]) {
                    self.days = WORK_DAYS.to_vec();
                } else if !has(&["every", "all", "seven", "weekend", "yes"]) {
                    return false;
                }
            }
            Some(Unclear::NoTime) => {
                let words: Vec<&str> = low.split_whitespace().filter(|w| *w != "at").collect();
                let found = words
                    .first()
                    .and_then(|w| time_of_day(w, words.get(1).copied().unwrap_or("")));
                let Some((at, ..)) = found else {
                    return false;
                };
                self.at = Some(at);
            }
            Some(Unclear::OfWhat) => {
                let what = answer.trim().trim_end_matches(['.', '!']);
                let what = ["to ", "of ", "about ", "that "]
                    .iter()
                    .find(|start| low.trim_start().starts_with(**start))
                    .map_or(what, |start| what[start.len()..].trim());
                if what.is_empty() || what.split_whitespace().count() > 20 {
                    return false;
                }
                self.request = what.to_string();
                let timed = self.at.is_some() || self.after.is_some() || self.every.is_some();
                self.unclear =
                    (!timed && !self.signed_in && !self.when_away).then_some(Unclear::NoTime);
                return true;
            }
            None => {}
        }
        self.unclear = None;
        true
    }
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

/// What is planned, in words: "open my mail, Monday to Friday at 8:30 AM".
pub(super) fn in_words(todo: &Todo) -> String {
    let what = match todo.kind {
        Kind::Remind if todo.origin == ALARM && todo.text.is_empty() => {
            t!("timer.alarm").to_string()
        }
        Kind::Remind if todo.origin == ALARM => t!("timer.alarm_named", name = todo.text),
        Kind::Remind => t!("schedule.remind_you", what = todo.text),
        _ => todo.text.clone(),
    };
    match when_in_words(todo) {
        when if when.is_empty() => what,
        when => t!("schedule.what_and_when", what = what, when = when),
    }
}

/// When it is planned for: "today at 6:00 PM". Empty when it has no time.
pub(super) fn when_in_words(todo: &Todo) -> String {
    match (&todo.repeat, todo.due) {
        (Some(repeat), _) => repeat.in_words(),
        (None, Some(due)) => When::Once(due).in_words(),
        (None, None) if todo.kind == Kind::Do => t!("schedule.when_youre_away").to_string(),
        (None, None) => String::new(),
    }
}

/// Whether it makes a sound when it is time.
pub(super) fn rings(todo: &Todo) -> bool {
    todo.origin == ALARM
}

/// How often something is tried before it is put to the person.
const TRIES: u32 = 3;
/// Asleep at eight and awake at nine: still worth it. A day later not.
const LATE: Duration = Duration::hours(2);

impl Assistant {
    pub(super) fn schedule(&mut self, session: &mut Session, mut draft: Draft) -> Reply {
        if let Some(ask) = self.ask_to_write(session, || Later::Plan(draft.clone())) {
            return ask;
        }
        // "do this at 8am" is about what was asked just before.
        let low = draft.request.to_lowercase();
        if [
            "do this",
            "do that",
            "do it",
            "do the same",
            "do this again",
        ]
        .contains(&low.as_str())
        {
            let before = self
                .turns
                .iter()
                .rev()
                .filter(|t| t.role == "user")
                .nth(1)
                .map(|t| t.text.clone());
            match before {
                Some(before) => draft.request = before,
                None => return Reply::say(t!("schedule.do_what_say_it_with_the")),
            }
        }
        if !draft.remind {
            if let Some(no) = self.cannot_do_alone(&draft) {
                return no;
            }
        }
        let asked = |text: &str, choices: &[(&str, &str)]| {
            choices.iter().fold(
                Reply {
                    asks: true,
                    ..Reply::say(text)
                },
                |reply, (label, say)| reply.choice(*label, *say),
            )
        };
        if let Some(unclear) = draft.unclear {
            let hour = draft.at.map_or(String::new(), |t| {
                t.format(if t.minute() == 0 { "%-I" } else { "%-I:%M" })
                    .to_string()
            });
            let reply = match unclear {
                Unclear::HalfOfDay => asked(
                    &t!("schedule.in_the_morning_or_in_the", hour = hour),
                    &[
                        (t!("schedule.morning"), "morning"),
                        (t!("schedule.evening"), "evening"),
                    ],
                ),
                Unclear::Weekend => asked(
                    t!("schedule.weekends_too_or_monday_to_friday"),
                    &[
                        (t!("schedule.monday_to_friday"), "monday to friday"),
                        (t!("schedule.every_day"), "every day"),
                    ],
                ),
                Unclear::NoTime => asked(
                    t!("schedule.at_what_time"),
                    &[
                        (t!("schedule.8_am"), "8 am"),
                        (t!("schedule.noon"), "noon"),
                        (t!("schedule.6_pm"), "6 pm"),
                    ],
                ),
                Unclear::OfWhat => Reply {
                    asks: true,
                    ..Reply::say(t!("schedule.of_what"))
                },
            };
            session.pending = Some(Pending::When(draft));
            return reply;
        }
        if draft.signed_in && !draft.remind {
            return self.open_at_sign_in(session, &draft);
        }
        let now = Local::now();
        let kind = if draft.remind { Kind::Remind } else { Kind::Do };
        let mut todo = Todo::new(kind, &draft.request);
        if draft.rings {
            todo.origin = ALARM.to_string();
        } else if kind == Kind::Do && (self.is_their_own(&draft.request) || draft.goes_off()) {
            todo.origin = THEIRS.to_string();
        }
        if draft.signed_in {
            todo.repeat = Some(draft.sign_in());
        } else if !draft.when_away {
            let Some((when, next)) = draft
                .when(now)
                .and_then(|w| Some((w.clone(), w.next(now)?)))
            else {
                return Reply::sorry(t!("schedule.i_couldnt_work_out_when_that"));
            };
            todo.due = Some(next);
            todo.repeat = Some(when).filter(|when| !matches!(when, When::Once(_)));
        }
        let when = match (&todo.repeat, todo.due) {
            (Some(repeat), _) => repeat.in_words(),
            (None, Some(due)) => When::Once(due).in_words(),
            (None, None) => t!("schedule.when_youre_away").to_string(),
        };
        let says = match kind {
            Kind::Remind if draft.rings => t!("timer.alarm_is_set", when = when),
            Kind::Remind => t!(
                "schedule.ill_remind_you",
                in_words = when,
                request = todo.text
            ),
            _ => t!("schedule.ill_do_that", in_words = when, request = todo.text),
        };
        let goes_off = matches!(
            super::understand::understand(&todo.text),
            Some(super::intent::Intent::Power(action)) if action.needs_confirmation()
        );
        let says = match goes_off && kind == Kind::Do {
            true => [&says, " ", t!("schedule.and_a_minute_before")].concat(),
            false => says,
        };
        let todo = match self.parts.todos.add(todo) {
            Ok(todo) => todo,
            Err(e) => return Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e)),
        };
        session.just_planned = Some(todo.id);
        self.made = Some(super::meant::Made::Plan(todo.id));
        let cancel = format!("cancel plan {}", todo.id);
        let reply = Reply::say(says).choice(t!("schedule.cancel_it"), cancel);
        match todo.repeat {
            None => reply,
            Some(_) => reply.choice(t!("schedule.whats_planned"), "what's planned"),
        }
    }

    /// The next thing said after a question about a time.
    pub(super) fn answer_when(
        &mut self,
        session: &mut Session,
        mut draft: Draft,
        said: &str,
    ) -> Option<Reply> {
        let again = draft.clone();
        if !draft.settle(said) {
            return None;
        }
        // "At 8 every day" for work has two things to ask, one at a time.
        if again.unclear == Some(Unclear::HalfOfDay)
            && draft.days.len() == 7
            && draft.request.to_lowercase().contains("work")
        {
            draft.unclear = Some(Unclear::Weekend);
        }
        Some(self.schedule(session, draft))
    }

    /// "Nobody else can touch it while I'm away" is about now. A plan for then
    /// is something I know how to do.
    pub(super) fn is_about_now(&self, draft: &Draft) -> bool {
        use super::intent::Intent;
        let request = draft.request.as_str();
        if !draft.when_away || draft.remind {
            return false;
        }
        match super::understand::understand(request) {
            Some(intent) => intent == Intent::Power(PowerAction::Lock),
            None => {
                let setup = super::setups::understand(request)
                    .is_some_and(|(name, _)| self.parts.setups.all().contains_key(&name));
                !setup && super::everyday::understand(request).is_none()
            }
        }
    }

    /// Nobody is there to say yes at that time, so what needs one is refused
    /// now rather than then.
    pub(super) fn cannot_do_alone(&self, draft: &Draft) -> Option<Reply> {
        let request = draft.request.as_str();
        let reminder = format!("remind me to {request}{}", draft.time_in_words());
        let reminder = |reply: Reply| match draft.when_away || draft.signed_in {
            true => reply,
            false => reply.choice(t!("schedule.remind_me"), reminder.clone()),
        };
        use super::intent::{FileChange, Intent};
        let known = super::setups::understand(request)
            .is_some_and(|(name, _)| self.parts.setups.all().contains_key(&name));
        if known || draft.signed_in && at_sign_in::things_to_open(request).is_some() {
            return None;
        }
        let understood = super::understand::understand(request);
        let has_a_time = !draft.when_away && !draft.signed_in;
        if let Some(Intent::Power(action)) = understood {
            if has_a_time && action != PowerAction::RestartToFirmware {
                return self.asks_before_a_plan_to_go_off(action, draft);
            }
        }
        match understood {
            Some(
                Intent::Power(_)
                | Intent::Boxes(_)
                | Intent::Forget(_)
                | Intent::ImproveSelf(_)
                | Intent::Files(FileChange::Trash { .. }),
            ) => Some(reminder(Reply::sorry(t!(
                "schedule.id_need_your_yes_for_that"
            )))),
            Some(Intent::Command(command)) => {
                let rating = crate::core::exec::safety::assess(&command);
                (rating.needs_confirmation() || rating.sudo)
                    .then(|| Reply::sorry(t!("schedule.i_only_run_commands_by_myself")))
            }
            Some(_) => None,
            None if super::everyday::understand(request).is_some() => None,
            None => Some(reminder(Reply::sorry(t!(
                "schedule.i_can_plan_apps_settings_your",
                request = request
            )))),
        }
    }

    /// Whether they said this, or just pressed a button or a yes that says it.
    /// What a plan does when its time comes is nobody's word.
    fn is_their_own(&self, words: &str) -> bool {
        let pressed = self.asked_for.to_lowercase();
        self.they_said(words) || !self.by_menu && pressed.contains(&words.to_lowercase())
    }

    /// "Shut down in two hours", from them: the order is the yes, and a minute
    /// before it he says so. Where a model came up with the words they are
    /// asked now, because nobody may be there later.
    fn asks_before_a_plan_to_go_off(&self, action: PowerAction, draft: &Draft) -> Option<Reply> {
        if draft.from_blanks || self.is_their_own(&draft.request) {
            return None;
        }
        let when = draft.time_in_words();
        let order = format!("{}{when}", draft.request);
        let what = action.describe();
        let asks = t!("schedule.should_it_go_off", what = what, when = when);
        let mut reply = Reply::ask(asks, &order);
        // No model answers this one in their place.
        reply.careful = true;
        Some(reply)
    }

    /// It is time for that. First they get a minute, and what is being put in
    /// just then is waited for: going off in the middle can leave a program
    /// half installed.
    fn goes_off_by_plan(
        &mut self,
        action: PowerAction,
        todo: &Todo,
        was_due: Option<DateTime<Local>>,
        now: DateTime<Local>,
    ) -> (State, String) {
        let what = action.describe();
        // Just awake again, nobody wants it to go off for what was hours ago.
        if was_due.is_some_and(|due| now - due > Duration::minutes(5)) {
            let missed = t!(
                "schedule.i_missed_this_while_the_computer",
                request = todo.text
            );
            self.notify(&missed, true);
            return (State::Done, missed);
        }
        let told = todo.origin == TOLD_THEM;
        let waits = told.then(|| self.what_installs()).flatten();
        if told && waits.is_none() {
            let reply = self.do_power(action);
            return (State::Done, reply.text);
        }
        let (says, minutes) = match waits {
            Some(why) => (
                t!("schedule.waits_for_an_update", why = why, what = what),
                10,
            ),
            None => (t!("schedule.a_minute_is_left", what = what), 1),
        };
        self.notify(&says, true);
        let next = Todo {
            origin: TOLD_THEM.to_string(),
            due: Some(now + Duration::minutes(minutes)),
            ..Todo::new(Kind::Do, what)
        };
        match self.parts.todos.add(next) {
            Ok(_) => (State::Done, says),
            Err(e) => (
                State::Waiting,
                t!("schedule.i_couldnt_write_that_down", e = e),
            ),
        }
    }

    pub(super) fn alarms(&self) -> Vec<Todo> {
        let mut all = self.plans();
        all.retain(|todo| todo.origin == ALARM);
        all
    }

    /// What I do at a set time or when nobody is there.
    pub(super) fn plans(&self) -> Vec<Todo> {
        let all = self.parts.todos.open().unwrap_or_default();
        let planned = |todo: &Todo| {
            todo.state == State::Open
                && (matches!(todo.kind, Kind::Do | Kind::Remind) || todo.due.is_some())
        };
        all.into_iter().filter(planned).collect()
    }

    pub(super) fn show_plans(&self) -> Reply {
        let all = self.plans();
        if all.is_empty() {
            return Reply::say(t!("schedule.nothing_is_planned_try_open_my"));
        }
        let list: Vec<String> = all.iter().map(in_words).collect();
        all.iter().take(6).fold(
            Reply::say(t!("schedule.this_is_whats_planned")).details(list.join("\n")),
            |reply, todo| {
                let what = crate::core::text::shorten(&todo.text, 30);
                reply.choice(
                    t!("schedule.cancel", what = what),
                    format!("cancel plan {}", todo.id),
                )
            },
        )
    }

    pub(super) fn has_a_plan(&self, which: &Which) -> bool {
        !self.plans_of(which).is_empty()
    }

    fn plans_of(&self, which: &Which) -> Vec<Todo> {
        match which {
            Which::All => self.plans(),
            Which::Number(id) => {
                let one = self.parts.todos.get(*id);
                one.into_iter().filter(|t| t.state.is_open()).collect()
            }
            Which::About(words) => {
                let words = content_words(words);
                let fits = |todo: &Todo| {
                    let text = content_words(&todo.text);
                    !words.is_empty() && words.iter().all(|w| text.iter().any(|t| same(t, w)))
                };
                self.plans().into_iter().filter(fits).collect()
            }
        }
    }

    /// Drop one by number, the ones with these words, or all of them.
    pub(super) fn cancel_plans(&mut self, which: &Which) -> Reply {
        let gone = self.plans_of(which);
        if gone.is_empty() {
            return Reply::say(t!("schedule.i_have_no_plan_like_that"))
                .choice(t!("schedule.whats_planned"), "what's planned");
        }
        for todo in &gone {
            if let Err(e) = self.parts.todos.change(todo.clone(), State::Dropped, "") {
                return Reply::sorry(t!("schedule.i_couldnt_cancel_it", e = e));
            }
        }
        let says: Vec<String> = gone.iter().map(in_words).collect();
        let says = t!("schedule.cancelled", gone = says.join("; "));
        let back = Back {
            rows: gone,
            ..Back::default()
        };
        self.with_a_way_back(&says, t!("schedule.the_plans"), &back)
    }

    /// Called every few seconds by the service.
    pub fn do_what_is_due_now(&mut self) -> usize {
        self.do_what_is_due(Local::now())
    }

    pub fn do_what_is_due(&mut self, now: DateTime<Local>) -> usize {
        let Ok(all) = self.parts.todos.open() else {
            return 0;
        };
        let due = |todo: &Todo| {
            matches!(todo.state, State::Open) && todo.due.is_some_and(|due| due <= now)
        };
        let due: Vec<Todo> = all.into_iter().filter(due).collect();
        let many = due.len();
        for todo in due {
            self.do_one(todo, now);
        }
        many
    }

    /// One thing for when nobody is there, that can wait. Returns whether
    /// there was one.
    pub fn do_one_while_away(&mut self) -> bool {
        let next = self.parts.todos.open().ok().and_then(|all| {
            let mut all = all.into_iter();
            all.find(|t| {
                t.kind == Kind::Do
                    && t.due.is_none()
                    && t.repeat.is_none()
                    && t.state == State::Open
            })
        });
        let Some(todo) = next else {
            return false;
        };
        self.do_one(todo, Local::now());
        true
    }

    fn do_one(&mut self, mut todo: Todo, now: DateTime<Local>) {
        let was_due = todo.due;
        let after = todo.repeat.as_ref().and_then(|when| when.next(now));
        // Written down first, so a crash can't make it happen twice.
        todo.due = after;
        let begun = self.parts.todos.change(todo, State::Doing, "");
        let mut todo = match begun {
            Ok(todo) => todo,
            Err(e) => {
                self.log(
                    "WARN",
                    &format!("a to-do can't be written, so it isn't done: {e}"),
                );
                return;
            }
        };
        let of_theirs = [THEIRS, TOLD_THEM].contains(&todo.origin.as_str());
        let goes_off = match super::understand::understand(&todo.text) {
            Some(super::intent::Intent::Power(action)) if of_theirs => Some(action),
            _ => None,
        };
        let (to, outcome) = match todo.kind {
            Kind::Do if goes_off.is_some() => {
                let action = goes_off.unwrap_or(PowerAction::Lock);
                self.goes_off_by_plan(action, &todo, was_due, now)
            }
            Kind::Remind if todo.origin == ALARM && was_due.is_some_and(|due| now - due > LATE) => {
                let missed = t!(
                    "timer.alarm_was_missed",
                    alarm = in_words(&Todo {
                        due: was_due,
                        ..todo.clone()
                    })
                );
                self.notify(&missed, true);
                (State::Done, missed)
            }
            Kind::Remind if todo.origin == ALARM => {
                if let Err(e) = self.parts.timers.ring(&todo.text) {
                    self.log("WARN", &format!("an alarm can't ring: {e}"));
                    self.notify(t!("timer.its_time"), true);
                }
                (State::Done, String::new())
            }
            Kind::Remind => {
                self.notify(&todo.text, true);
                (State::Done, String::new())
            }
            // On their list, it stays there until they did it.
            Kind::Item => {
                self.notify(&todo.text, true);
                (State::Open, String::new())
            }
            Kind::Later | Kind::Unfinished => {
                if todo.weight > 0 {
                    self.notify(&t!("to_do.you_said_later_to", what = todo.text), true);
                }
                (State::Waiting, String::new())
            }
            Kind::Do if was_due.is_some_and(|due| now - due > LATE) => {
                let missed = t!(
                    "schedule.i_missed_this_while_the_computer",
                    request = todo.text
                );
                self.notify(&missed, true);
                self.note_run(&todo, false, t!("to_do.the_computer_was_off"));
                (State::Waiting, missed)
            }
            Kind::Do => {
                let reply = self.do_alone(&todo);
                self.note_run(&todo, reply.ok && !reply.asks, &reply.text);
                if reply.asks {
                    let says = t!("schedule.it_was_time_for_but_that", request = todo.text);
                    self.notify(&says, false);
                    (State::Waiting, says)
                } else if reply.ok {
                    todo.tries = 0;
                    if was_due.is_some() {
                        self.notify(&reply.text, false);
                    }
                    (State::Done, reply.text)
                } else {
                    todo.tries += 1;
                    match todo.tries < TRIES {
                        true => {
                            let soon = now + Duration::minutes(10 * i64::from(todo.tries));
                            todo.due = Some(after.map_or(soon, |after| after.min(soon)));
                            (State::Open, reply.text)
                        }
                        false => {
                            todo.tries = 0;
                            self.notify(&reply.text, false);
                            let says = t!("to_do.didnt_work", what = todo.text, why = reply.text);
                            (State::Waiting, says)
                        }
                    }
                }
            }
        };
        // What comes back goes on, and what is open about this time is a
        // question of its own.
        let to = match (to, after) {
            (State::Waiting, Some(_)) if todo.kind == Kind::Do => {
                let asks = Todo {
                    state: State::Waiting,
                    outcome: outcome.clone(),
                    origin: format!("time {} of {}", now.timestamp_millis(), todo.id),
                    ..Todo::new(Kind::Later, &todo.text)
                };
                if let Err(e) = self.parts.todos.add(asks) {
                    self.log("WARN", &format!("a question wasn't kept: {e}"));
                }
                State::Open
            }
            (State::Done, Some(_)) => State::Open,
            (to, _) => to,
        };
        if let Err(e) = self.parts.todos.change(todo, to, &outcome) {
            self.log("WARN", &format!("what came of a to-do wasn't kept: {e}"));
        }
    }

    /// With the same rules as when they ask in person.
    /// What lets him do more is only done where they said it themselves, and
    /// not where an AI put it into a plan.
    pub(super) fn do_alone(&mut self, todo: &Todo) -> Reply {
        let was = self.as_it_is();
        let reply = self.do_as_planned(&todo.text);
        if todo.origin == THEIRS {
            return reply;
        }
        match self.opened_more_and_went_back(was) {
            Ok(false) => reply,
            Ok(true) => Reply::sorry(t!("schedule.only_you_say_that", request = todo.text)),
            Err(e) => Reply::sorry(e),
        }
    }

    fn do_as_planned(&mut self, request: &str) -> Reply {
        let mut session = Session::default();
        // It isn't typed, so it is no part of the chat.
        let by_menu = std::mem::replace(&mut self.by_menu, true);
        let before = self.before.take();
        let reply = self.handle(&mut session, request, &mut |_| {});
        self.before = before;
        self.by_menu = by_menu;
        reply
    }

    pub(super) fn note_run(&self, todo: &Todo, ok: bool, outcome: &str) {
        let run = Run {
            text: todo.text.clone(),
            at: Local::now(),
            ok,
            outcome: crate::core::text::shorten(outcome, 300),
        };
        if let Err(e) = self.parts.todos.note_run(&run) {
            self.log("WARN", &format!("what was done isn't noted: {e}"));
        }
    }

    /// After a start: what was cut off in the middle. A reminder comes again.
    /// Whether anything else got done can't be known, so the person decides.
    pub fn pick_up_to_dos(&mut self) {
        let Ok(all) = self.parts.todos.open() else {
            return;
        };
        for mut todo in all.into_iter().filter(|t| t.state == State::Doing) {
            let again = todo.repeat.is_some();
            if todo.kind == Kind::Do {
                self.note_run(&todo, false, t!("to_do.the_computer_stopped"));
            }
            let to = match todo.kind {
                Kind::Do if !again => State::Waiting,
                Kind::Remind if !again => {
                    todo.due = Some(Local::now());
                    State::Open
                }
                Kind::Later | Kind::Unfinished => State::Waiting,
                _ => State::Open,
            };
            let says = t!("to_do.was_cut_off", what = todo.text);
            if let Err(e) = self.parts.todos.change(todo, to, &says) {
                self.log("WARN", &format!("a to-do that was cut off stays so: {e}"));
            }
        }
    }

    /// A reminder stays until it is dismissed.
    pub(super) fn notify(&self, text: &str, stays: bool) {
        let shown = self.look_up(&notification(text, stays));
        if !shown.success() {
            self.log("WARN", &format!("no notification: {}", shown.stderr.trim()));
        }
    }
}

/// The words that say what something is about.
pub(super) fn content_words(text: &str) -> Vec<String> {
    const SMALL: &[&str] = &[
        "the", "a", "an", "my", "me", "to", "of", "on", "in", "at", "for", "and", "about", "that",
        "this", "it", "with", "every", "each", "day", "please", "up",
    ];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !SMALL.contains(w))
        .map(str::to_string)
        .collect()
}

/// "opening" is "open", and "timers" is "timer".
pub(super) fn same(a: &str, b: &str) -> bool {
    let stem = |word: &str| -> String {
        let word = ["ing", "ed", "s"]
            .iter()
            .find_map(|end| word.strip_suffix(end).filter(|rest| rest.len() > 2))
            .unwrap_or(word);
        word.trim_end_matches('e').to_string()
    };
    a == b || stem(a) == stem(b)
}

/// The command that shows a message from Paco.
pub fn notification(text: &str, stays: bool) -> String {
    format!(
        "gdbus call --session --timeout 5 --dest org.freedesktop.Notifications \
         --object-path /org/freedesktop/Notifications \
         --method org.freedesktop.Notifications.Notify -- TalkOS 0 talkos Paco {} '[]' \
         \"{{'urgency': <byte {}>}}\" -1",
        quote(&serde_json::Value::from(with_capital(text)).to_string()),
        if stays { 2 } else { 1 }
    )
}

pub(super) fn with_capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Which {
    All,
    Number(i64),
    About(String),
}

/// "what's planned", "cancel the reminder about the oven"
#[derive(Debug, Clone, PartialEq)]
pub enum Asks {
    Show,
    Cancel(Which),
}

pub fn about_plans(text: &str) -> Option<Asks> {
    let low = text.trim().trim_end_matches(['?', '.', '!']).to_lowercase();
    let show = [
        "what's planned",
        "whats planned",
        "what is planned",
        "what's scheduled",
        "whats scheduled",
        "what is scheduled",
        "show my schedule",
        "show my reminders",
        "my reminders",
        "list my reminders",
        "show my plans",
        "what reminders do i have",
        "show scheduled tasks",
        "my scheduled tasks",
        "show my scheduled tasks",
        "scheduled tasks",
    ];
    if show.contains(&low.as_str()) {
        return Some(Asks::Show);
    }
    let rest = ["cancel ", "stop ", "delete ", "remove "]
        .iter()
        .find_map(|v| low.strip_prefix(v))?;
    let all = [
        "my reminders",
        "the reminders",
        "my plans",
        "all my reminders",
        "all reminders",
        "all my plans",
        "all plans",
        "everything planned",
        "all scheduled tasks",
        "all my scheduled tasks",
    ];
    if all.contains(&rest) {
        return Some(Asks::Cancel(Which::All));
    }
    if let Some(id) = rest.strip_prefix("plan ") {
        return Some(Asks::Cancel(Which::Number(id.parse().ok()?)));
    }
    let about = [
        "the reminder about ",
        "the reminder to ",
        "my reminder to ",
        "my reminder about ",
        "the plan to ",
        "the scheduled task to ",
        "reminding me to ",
        "reminding me about ",
    ];
    if let Some(words) = about.iter().find_map(|a| rest.strip_prefix(a)) {
        return Some(Asks::Cancel(Which::About(words.to_string())));
    }
    // "Cancel the firefox plan", "delete the oven reminder"
    const NAMES: &[&str] = &[
        "plan",
        "plans",
        "reminder",
        "reminders",
        "schedule",
        "timer",
        "alarm",
    ];
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (last, others) = words.split_last()?;
    let others: Vec<&str> = others
        .iter()
        .filter(|w| !["the", "my", "that", "this", "scheduled"].contains(w))
        .copied()
        .collect();
    let named = NAMES.contains(last) && (1..=6).contains(&others.len());
    named.then(|| Asks::Cancel(Which::About(others.join(" "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Local> {
        let time = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap();
        Local.from_local_datetime(&time).earliest().unwrap()
    }

    fn read(text: &str) -> Draft {
        understand(text).unwrap_or_else(|| panic!("not read: {text}"))
    }

    /// Noon on a Wednesday.
    fn now() -> DateTime<Local> {
        at("2026-12-23 12:00")
    }

    /// A day of the year works like "tomorrow", and nobody guesses the time.
    #[test]
    fn a_reminder_can_be_for_a_date() {
        let day = Local::now().date_naive() + chrono::Duration::days(150);
        let named = [
            day.format("on %B %-d"),
            day.format("for the %-dth of %B"),
            day.format("on %-d %B"),
            day.format("on %B %-d, %Y"),
        ];
        for on in &named {
            for said in [
                format!("remind me of the tax form {on} at 9 am"),
                format!("set a reminder {on} at 9 am about the tax form"),
                format!("remind me {on} at 9 am about the tax form"),
            ] {
                let draft = understand(&said).unwrap_or_else(|| panic!("{said}"));
                assert_eq!(draft.ahead, Some(150), "{said}");
                assert_eq!(draft.unclear, None, "{said}");
                assert!(
                    draft.remind && draft.request.contains("tax form"),
                    "{draft:?}"
                );
            }
            let draft = understand(&format!("remind me of the tax form {on}")).unwrap();
            assert_eq!(draft.unclear, Some(Unclear::NoTime), "{draft:?}");
        }
        assert!(understand("play the song from june 13 by low tide").is_none());

        // First of what, and then when.
        let mut draft = understand(&format!("set a reminder {}", named[0])).unwrap();
        assert_eq!(draft.unclear, Some(Unclear::OfWhat), "{draft:?}");
        assert!(draft.settle("to pay the rent"));
        assert_eq!(draft.request, "pay the rent");
        assert_eq!(draft.unclear, Some(Unclear::NoTime));
        assert!(draft.settle("noon") && draft.unclear.is_none());
    }

    #[test]
    fn times_that_nobody_looked_at() {
        let day = |name: &str| weekday(DAYS.iter().find(|d| d.starts_with(name)).unwrap());
        let (mut all, mut right) = (0, 0);
        for line in include_str!("../../../tests/times_unseen.tsv").lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [said, at, days, what] = parts[..] else {
                continue;
            };
            let days: Vec<Weekday> = match days {
                "w" => WORK_DAYS.to_vec(),
                "d" => ALL_DAYS.to_vec(),
                "e" => vec![Weekday::Sat, Weekday::Sun],
                "1" => Vec::new(),
                named => named.split(' ').filter_map(day).collect(),
            };
            let at = NaiveTime::parse_from_str(at, "%H:%M").ok();
            let ring = ["wake me ", "set an alarm "];
            let read = match ring.iter().find_map(|start| said.strip_prefix(start)) {
                Some(rest) => alarm(rest, said.starts_with("wake")),
                None => understand(said),
            };
            let fits = read.is_some_and(|draft| {
                let unclear = draft.unclear.is_some_and(|u| u != Unclear::HalfOfDay);
                draft.at == at && draft.days == days && draft.request == what && !unclear
            });
            all += 1;
            right += i32::from(fits);
        }
        println!("times: {right} of {all}");
        assert!(right >= 1, "{right} of {all}");
    }

    const DAYS: &[&str] = &[
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];

    #[test]
    fn reads_what_and_when() {
        for (text, request, when) in [
            (
                "open my mail every weekday at 8:30 am",
                "open my mail",
                "Monday to Friday at 8:30 AM",
            ),
            (
                "every day at 9pm turn on night light",
                "turn on night light",
                "every day at 9:00 PM",
            ),
            (
                "every monday and thursday at 17:00 open the budget",
                "open the budget",
                "every Monday and Thursday at 5:00 PM",
            ),
            (
                "remind me to call Sam every evening at 7",
                "call Sam",
                "every day at 7:00 PM",
            ),
            (
                "check my computer every 2 hours",
                "check my computer",
                "every 2 hours",
            ),
        ] {
            let draft = read(text);
            assert_eq!(draft.unclear, None, "{text}");
            assert_eq!(draft.request, request);
            assert_eq!(draft.when(now()).unwrap().in_words(), when);
        }
        let draft = read("remind me in 20 minutes to check the oven");
        assert_eq!(
            (draft.request.as_str(), draft.remind),
            ("check the oven", true)
        );
        assert_eq!(draft.when(now()), Some(When::Once(at("2026-12-23 12:20"))));
        // Said at noon, 8 am is tomorrow's.
        let draft = read("open firefox at 8am");
        assert_eq!(draft.when(now()), Some(When::Once(at("2026-12-24 08:00"))));
    }

    #[test]
    fn asks_about_what_can_mean_two_things() {
        let mut draft = read("open my work apps every day at 8 am");
        assert_eq!(draft.unclear, Some(Unclear::Weekend));
        assert!(!draft.settle("banana"));
        assert!(draft.settle("monday to friday"));
        assert_eq!(
            draft.when(now()).unwrap().in_words(),
            "Monday to Friday at 8:00 AM"
        );

        let mut draft = read("turn on do not disturb every day at 8");
        assert_eq!(draft.unclear, Some(Unclear::HalfOfDay));
        assert!(draft.settle("evening"));
        assert_eq!(
            draft.when(now()).unwrap().in_words(),
            "every day at 8:00 PM"
        );

        assert_eq!(
            read("remind me every day to stretch").unclear,
            Some(Unclear::NoTime)
        );
    }

    #[test]
    fn talk_and_questions_are_no_plans() {
        for text in [
            "what happened at 8am",
            "i woke up at 6",
            "meet me at 8",
            "every day is a new start",
            "open firefox",
            "find the photos from friday",
            "look at this",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }

    #[test]
    fn finds_the_next_time() {
        let days = |days: &[Weekday]| When::Days {
            at: NaiveTime::from_hms_opt(8, 0, 0).unwrap(),
            days: days.to_vec(),
        };
        // Wednesday noon, so the next working morning is Thursday.
        assert_eq!(days(&WORK_DAYS).next(now()), Some(at("2026-12-24 08:00")));
        // And from Friday noon it is Monday.
        assert_eq!(
            days(&WORK_DAYS).next(at("2026-12-25 12:00")),
            Some(at("2026-12-28 08:00"))
        );
        assert_eq!(
            days(&[Weekday::Wed]).next(now()),
            Some(at("2026-12-30 08:00"))
        );
    }
}
