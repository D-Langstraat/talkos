//! Things at a set time: "open my work apps every weekday at 8".
//!
//! What is kept is the request in the user's own words and when it is due. At
//! that time it goes through the same door as something they type, with the
//! same rules, except that nobody is there to say yes: what needs a yes isn't
//! done, and the user is told so.

use crate::t;
use std::path::PathBuf;

use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveTime, TimeZone, Timelike, Weekday};
use serde::{Deserialize, Serialize};

use super::engine::{Assistant, Pending, Session};
use super::private_chat::Later;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::paths;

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
    fn next(&self, after: DateTime<Local>) -> Option<DateTime<Local>> {
        match self {
            When::Once(at) => (*at > after).then_some(*at),
            When::Every(minutes) => Some(after + Duration::minutes(*minutes)),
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
                    0 => "today".to_string(),
                    1 => "tomorrow".to_string(),
                    _ => at.format("on %A, %B %-d").to_string(),
                };
                t!("schedule.at", day = day, time = clock(at.time()))
            }
            When::Every(60) => "every hour".to_string(),
            When::Every(minutes) if minutes % 60 == 0 => format!("every {} hours", minutes / 60),
            When::Every(minutes) => format!("every {minutes} minutes"),
            When::Days { at, days } => {
                let days = if days.len() == 7 {
                    "every day".to_string()
                } else if days.as_slice() == WORK_DAYS {
                    t!("schedule.monday_to_friday").to_string()
                } else {
                    let names: Vec<String> = days.iter().map(|d| day_name(*d)).collect();
                    format!("every {}", names.join(" and "))
                };
                t!("schedule.at_2", days = days, at = clock(*at))
            }
        }
    }
}

fn clock(at: NaiveTime) -> String {
    at.format("%-I:%M %p").to_string()
}

fn day_name(day: Weekday) -> String {
    const NAMES: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    NAMES[day.num_days_from_monday() as usize].to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub id: u32,
    /// What to do, in the user's words.
    pub request: String,
    /// Only say it, don't do anything.
    pub remind: bool,
    pub when: When,
    /// When it is due next.
    pub next: DateTime<Local>,
}

impl Plan {
    fn in_words(&self) -> String {
        let what = if self.remind {
            format!("remind you: {}", self.request)
        } else {
            self.request.clone()
        };
        format!("{what}, {}", self.when.in_words())
    }
}

/// All of them, in one file the user can read.
#[derive(Debug, Clone)]
pub struct Schedules {
    path: PathBuf,
}

impl Schedules {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn all(&self) -> Vec<Plan> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save(&self, all: &[Plan]) -> Result<(), String> {
        let text = serde_json::to_string_pretty(all).map_err(|e| e.to_string())?;
        if let Some(folder) = self.path.parent() {
            paths::create_private_dir(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, text).map_err(|e| e.to_string())
    }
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
}

#[derive(Debug, Clone, PartialEq)]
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
    pub unclear: Option<Unclear>,
}

/// Read "do this at that time". `None` when no time is set, or it is a
/// question.
pub fn understand(text: &str) -> Option<Draft> {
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
    let mut used = vec![false; low.len()];
    let mut draft = Draft {
        request: String::new(),
        remind: false,
        at: None,
        days: Vec::new(),
        ahead: None,
        every: None,
        after: None,
        unclear: None,
    };
    let mut half_unknown = false;
    let mut i = 0;
    while i < low.len() {
        let word = |n: usize| low.get(i + n).map_or("", String::as_str);
        let took = match (word(0), word(1), word(2)) {
            ("at", w, half) if time_of_day(w, half).is_some() => {
                let (at, sure, took) = time_of_day(w, half)?;
                draft.at = Some(at);
                half_unknown = !sure;
                1 + took
            }
            ("in", count, unit) if minutes(count, unit).is_some() => {
                draft.after = minutes(count, unit);
                3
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
                    draft.ahead = Some(100);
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
                if !always {
                    // "on friday" is the next one, once.
                    let today = Local::now().weekday().num_days_from_monday();
                    let ahead = (7 + named.num_days_from_monday() - today) % 7;
                    draft.ahead = Some(u64::from(if ahead == 0 { 7 } else { ahead }));
                    draft.days.clear();
                }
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
                draft.ahead = Some(100);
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
    let timed = draft.at.is_some() || draft.after.is_some() || draft.every.is_some();
    // A part of the day with "at 8" settles which 8 it is.
    let evening = draft.ahead == Some(100);
    if evening {
        draft.ahead = None;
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
        "remind me to ",
        "remind me that ",
        "remind me about ",
        "remind me ",
        "tell me to ",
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
    if draft.request.is_empty()
        || !(timed || (repeats && draft.remind) || (repeats && is_order(&draft.request)))
    {
        return None;
    }
    // "meet me at 8" is talk. A reminder or something to do is a plan.
    if !draft.remind && !is_order(&draft.request) {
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

fn is_order(request: &str) -> bool {
    if super::understand::understand(request).is_some() {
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
fn time_of_day(word: &str, next: &str) -> Option<(NaiveTime, bool, usize)> {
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
            let names: Vec<String> = self.days.iter().map(|d| day_name(*d)).collect();
            if !names.is_empty() {
                words += &format!(" every {}", names.join(" and "));
            }
        }
        words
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

    /// Fill in what was asked. `false` when the answer says nothing about it.
    fn settle(&mut self, answer: &str) -> bool {
        let low = answer.to_lowercase();
        let has = |any: &[&str]| any.iter().any(|w| low.contains(w));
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
                if has(&["weekday", "fri", "work day", "workday", "no weekend"]) {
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
            None => {}
        }
        self.unclear = None;
        true
    }
}

// ---------------------------------------------------------------------------
// Doing it
// ---------------------------------------------------------------------------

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
        let asked = |text: &str, choices: &[&str]| {
            choices.iter().fold(
                Reply {
                    asks: true,
                    ..Reply::say(text)
                },
                |reply, choice| reply.choice(*choice, choice.to_lowercase()),
            )
        };
        if let Some(unclear) = draft.unclear {
            let hour = draft
                .at
                .map_or(String::new(), |t| t.format("%-I").to_string());
            let reply = match unclear {
                Unclear::HalfOfDay => asked(
                    &t!("schedule.in_the_morning_or_in_the", hour = hour),
                    &["Morning", "Evening"],
                ),
                Unclear::Weekend => asked(
                    t!("schedule.weekends_too_or_monday_to_friday"),
                    &[t!("schedule.monday_to_friday"), t!("schedule.every_day")],
                ),
                Unclear::NoTime => asked(t!("schedule.at_what_time"), &["8 AM", "Noon", "6 PM"]),
            };
            session.pending = Some(Pending::When(draft));
            return reply;
        }
        let now = Local::now();
        let Some((when, next)) = draft
            .when(now)
            .and_then(|w| Some((w.clone(), w.next(now)?)))
        else {
            return Reply::sorry(t!("schedule.i_couldnt_work_out_when_that"));
        };
        let mut all = self.parts.schedules.all();
        let id = all.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let plan = Plan {
            id,
            request: draft.request,
            remind: draft.remind,
            when,
            next,
        };
        let says = if plan.remind {
            t!(
                "schedule.ill_remind_you",
                in_words = plan.when.in_words(),
                request = plan.request
            )
        } else {
            t!(
                "schedule.ill_do_that",
                in_words = plan.when.in_words(),
                request = plan.request
            )
        };
        let once = matches!(plan.when, When::Once(_));
        all.push(plan);
        if let Err(e) = self.parts.schedules.save(&all) {
            return Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e));
        }
        session.just_planned = Some(id);
        let reply = Reply::say(says).choice(t!("schedule.cancel_it"), format!("cancel plan {id}"));
        if once {
            reply
        } else {
            reply.choice(t!("schedule.whats_planned"), "what's planned")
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

    /// Nobody is there to say yes at that time, so what needs one is refused
    /// now rather than then.
    fn cannot_do_alone(&self, draft: &Draft) -> Option<Reply> {
        let request = draft.request.as_str();
        let reminder = format!("remind me to {request}{}", draft.time_in_words());
        use super::intent::{FileChange, Intent};
        let known = super::setups::understand(request)
            .is_some_and(|(name, _)| self.parts.setups.all().contains_key(&name));
        if known {
            return None;
        }
        match super::understand::understand(request) {
            Some(
                Intent::Power(_)
                | Intent::Nuke
                | Intent::Forget(_)
                | Intent::ImproveSelf(_)
                | Intent::Files(FileChange::Trash { .. }),
            ) => Some(
                Reply::sorry(t!("schedule.id_need_your_yes_for_that"))
                    .choice(t!("schedule.remind_me"), reminder),
            ),
            Some(Intent::Command(command)) => {
                let rating = crate::core::exec::safety::assess(&command);
                (rating.needs_confirmation() || rating.sudo)
                    .then(|| Reply::sorry(t!("schedule.i_only_run_commands_by_myself")))
            }
            Some(_) => None,
            None => Some(
                Reply::sorry(t!(
                    "schedule.i_can_plan_apps_settings_your",
                    request = request
                ))
                .choice(t!("schedule.remind_me"), reminder),
            ),
        }
    }

    pub(super) fn show_plans(&self) -> Reply {
        let all = self.parts.schedules.all();
        if all.is_empty() {
            return Reply::say(t!("schedule.nothing_is_planned_try_open_my"));
        }
        let list: Vec<String> = all.iter().map(Plan::in_words).collect();
        all.iter().take(6).fold(
            Reply::say(t!("schedule.this_is_whats_planned")).details(list.join("\n")),
            |reply, plan| {
                let what = crate::core::text::shorten(&plan.request, 30);
                reply.choice(
                    t!("schedule.cancel", what = what),
                    format!("cancel plan {}", plan.id),
                )
            },
        )
    }

    /// Drop one by number, the ones with these words, or all of them.
    pub(super) fn cancel_plans(&mut self, which: &Which) -> Reply {
        let mut all = self.parts.schedules.all();
        let before = all.len();
        let mut gone = Vec::new();
        all.retain(|plan| {
            let out = match which {
                Which::All => true,
                Which::Number(id) => plan.id == *id,
                Which::About(words) => {
                    let request = plan.request.to_lowercase();
                    words.split_whitespace().all(|w| request.contains(w))
                }
            };
            if out {
                gone.push(plan.in_words());
            }
            !out
        });
        if all.len() == before {
            return Reply::say(t!("schedule.i_have_no_plan_like_that"))
                .choice(t!("schedule.whats_planned"), "what's planned");
        }
        match self.parts.schedules.save(&all) {
            Ok(()) => Reply::say(t!("schedule.cancelled", gone = gone.join("; "))),
            Err(e) => Reply::sorry(t!("schedule.i_couldnt_cancel_it", e = e)),
        }
    }

    /// Called every few seconds by the service.
    pub fn do_what_is_due_now(&mut self) -> usize {
        self.do_what_is_due(Local::now())
    }

    pub fn do_what_is_due(&mut self, now: DateTime<Local>) -> usize {
        // Asleep at eight and awake at nine: still worth it. A day later not.
        const LATE: Duration = Duration::hours(2);
        let mut all = self.parts.schedules.all();
        let due: Vec<Plan> = all.iter().filter(|p| p.next <= now).cloned().collect();
        if due.is_empty() {
            return 0;
        }
        // Written down first, so a crash can't make it happen twice.
        for plan in &mut all {
            if plan.next <= now {
                if let Some(next) = plan.when.next(now) {
                    plan.next = next;
                }
            }
        }
        all.retain(|p| p.next > now);
        if let Err(e) = self.parts.schedules.save(&all) {
            self.log(
                "WARN",
                &format!("plans not saved, so nothing was done: {e}"),
            );
            return 0;
        }
        let mut done = 0;
        for plan in due {
            let late = now - plan.next > LATE;
            if plan.remind {
                self.notify(&plan.request, true);
            } else if late {
                self.notify(
                    &t!(
                        "schedule.i_missed_this_while_the_computer",
                        request = plan.request
                    ),
                    true,
                );
            } else {
                let mut session = Session::default();
                let reply = self.handle(&mut session, &plan.request, &mut |_| {});
                let text = if reply.asks {
                    t!("schedule.it_was_time_for_but_that", request = plan.request)
                } else {
                    reply.text
                };
                self.notify(&text, false);
            }
            done += 1;
        }
        done
    }

    /// A reminder stays until it is dismissed.
    fn notify(&self, text: &str, stays: bool) {
        let shown = self.look_up(&notification(text, stays));
        if !shown.success() {
            self.log("WARN", &format!("no notification: {}", shown.stderr.trim()));
        }
    }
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

fn with_capital(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Which {
    All,
    Number(u32),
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
    let words = about.iter().find_map(|a| rest.strip_prefix(a))?;
    Some(Asks::Cancel(Which::About(words.to_string())))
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
