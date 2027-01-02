// ============================================================================
// File: talkos-core/src/core/assistant/back_then.rs
// Module: Back Then (how it was at one moment)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers "what was my screen timeout last Tuesday?" and "how hot is my PC?",
// and carries out "put my settings back like they were in March".
//
//   - Where it comes from: the record of the days (core/day_by_day) has the
//     settings and readings since it began. Here is how to ask for one moment
//     of it, and how to go back there.
//   - Honest: what the record does not know is said, and never made up.
//   - How it fits in: the engine calls understand() and about_back_then().
//     old_talk.rs uses Span for the time of old chats, and health.rs uses
//     where_it_is_warm().
//   - Going back is a change like any other, so "undo" takes it back.
//   - Limit: the words for a time are English.
// ============================================================================

use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone};
use std::path::Path;

use super::engine::{Assistant, Pending, Session};
use super::everyday::{day_before, month};
use super::reply::Reply;
use super::said_at;
use crate::core::day_by_day::{reads, words, Area, Then};
use crate::core::desktop::preferences;
use crate::core::text::shorten;
use crate::core::undo::{Hand, Place};
use crate::t;

/// A day, a week or a month that is over, or the part of it that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Span {
    from: DateTime<Local>,
    to: DateTime<Local>,
}

/// What the question is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Of {
    /// One setting, by its name in the list.
    One(String),
    Settings,
    /// How warm the parts of the computer are.
    Warm,
    /// How full the drives are.
    Full,
}

/// What they want to know, or to have back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// How it was at that time.
    Was(Of, Span),
    /// Go back there.
    Back(Of, Span),
    /// Who changed it last, and when.
    Who(String),
    /// How it is now, beside how it usually is.
    Now(Of),
}

// Dark mode is kept in these two settings. These are their names in the record.
const COLORS: &str = "org/gnome/desktop/interface/color-scheme";
const THEME: &str = "org/gnome/desktop/interface/gtk-theme";
/// More of them than this is a list that nobody reads.
const MOST: usize = 12;

// ============================================================================
// Internal Helpers: Reading a Time
// ============================================================================

/// Returns the first moment of a day here. That is not always midnight, where
/// the clocks change at night.
fn start_of(day: NaiveDate) -> Option<DateTime<Local>> {
    Local
        .from_local_datetime(&day.and_time(NaiveTime::MIN))
        .earliest()
}

/// The time that these words name, and which of them did.
///
/// `now` is the present moment, so that a test can choose it. Returns the time
/// and the range in `words` that named it. None when there is none, or when it
/// lies ahead.
fn span_in(words: &[&str], now: DateTime<Local>) -> Option<(Span, std::ops::Range<usize>)> {
    let today = now.date_naive();
    // From the start of one day to the start of another, but never past now,
    // and nothing that has not begun.
    let whole = |from: NaiveDate, to: NaiveDate| {
        let [from, to] = [start_of(from)?, start_of(to)?];
        (from <= now).then_some(Span {
            from,
            to: to.min(now),
        })
    };
    let word = |i: usize| words.get(i).copied().unwrap_or_default();
    let monday = today.checked_sub_days(Days::new(today.weekday().num_days_from_monday().into()));
    let first = today.with_day(1);
    // Each word may be the first of a time. The first one that fits wins.
    for i in 0..words.len() {
        // "Two weeks ago", "a month ago".
        let count = match word(i) {
            "a" | "an" | "one" => Some(1),
            "couple" => Some(2),
            other => super::commands::number(other),
        };
        // "A couple of weeks ago" has one word more than "two weeks ago".
        let unit = i + 1 + usize::from(word(i + 1) == "of");
        if let (Some(n), "ago" | "back" | "earlier") = (count, word(unit + 1)) {
            let n = u64::from(n);
            let day = match word(unit) {
                "day" | "days" => today.checked_sub_days(Days::new(n)),
                "week" | "weeks" => today.checked_sub_days(Days::new(7 * n)),
                "month" | "months" => today.checked_sub_months(Months::new(n as u32)),
                "year" | "years" => today.checked_sub_months(Months::new(12 * n as u32)),
                _ => None,
            };
            if let Some(span) = day.and_then(|day| whole(day, day.succ_opt()?)) {
                return Some((span, i..unit + 2));
            }
        }
        let named = match (word(i), word(i + 1)) {
            ("last", "week") => monday
                .and_then(|to| Some((to.checked_sub_days(Days::new(7))?, to)))
                .map(|(from, to)| (from, to, 2)),
            ("this", "week") => monday.and_then(|from| Some((from, today.succ_opt()?, 2))),
            ("last", "month") => first
                .and_then(|to| Some((to.checked_sub_months(Months::new(1))?, to)))
                .map(|(from, to)| (from, to, 2)),
            ("last", "year") => NaiveDate::from_ymd_opt(today.year() - 1, 1, 1)
                .and_then(|from| Some((from, from.checked_add_months(Months::new(12))?, 2))),
            _ => None,
        };
        if let Some((from, to, len)) = named {
            return Some((whole(from, to)?, i..i + len));
        }
        // "On March 26 2025", "last Tuesday", "yesterday". The longest one
        // wins, and a month alone is all of it.
        let day = (1..=4).rev().find_map(|len| {
            let said = words.get(i..i + len)?;
            let alone = said.iter().filter(|w| month(w).is_some()).count() == 1
                && said.len() - usize::from(said.len() == 2 && is_a_year(said[1])) == 1;
            if alone {
                return None;
            }
            // "May" is a word of its own in "what may I change".
            let says = said.join(" ");
            let has_a_number = says.contains(|c: char| c.is_ascii_digit());
            let one = len == 1 && !has_a_number || has_a_number && len > 1;
            let day = (one || says.starts_with("last ") || says.starts_with("the day"))
                .then(|| day_before(&says, today))??;
            Some((day, len))
        });
        if let Some((day, len)) = day {
            return Some((whole(day, day.succ_opt()?)?, i..i + len));
        }
        // A month alone needs a word like "in" before it, because "may" and
        // "march" are other words too.
        let before = ["in", "during", "since", "last", "around", "from"];
        if let Some(number) = month(word(i)).filter(|_| i > 0 && before.contains(&word(i - 1))) {
            let year = word(i + 1).parse().ok().filter(|_| is_a_year(word(i + 1)));
            let len = 1 + usize::from(year.is_some());
            let this = NaiveDate::from_ymd_opt(year.unwrap_or(today.year()), number, 1)?;
            // A month that is still ahead means the one of last year.
            let from = match this > today && year.is_none() {
                true => this.with_year(today.year() - 1)?,
                false => this,
            };
            let to = from.checked_add_months(Months::new(1))?;
            return Some((whole(from, to)?, i - 1..i + len));
        }
    }
    None
}

impl Span {
    /// The time that is meant by a few words: "yesterday", "October", "2024",
    /// "2026-12-24".
    pub(super) fn named(text: &str) -> Option<Self> {
        Self::named_at(text, Local::now())
    }

    /// Does the work of named() for a given present moment. A day, year or
    /// "today" is taken as a whole here, also the part that is still ahead.
    fn named_at(text: &str, now: DateTime<Local>) -> Option<Self> {
        let low = text.trim().to_lowercase();
        let until = |from: NaiveDate, to: NaiveDate| {
            Some(Self {
                from: start_of(from)?,
                to: start_of(to)?,
            })
        };
        if let Ok(day) = NaiveDate::parse_from_str(&low, "%Y-%m-%d") {
            return until(day, day.succ_opt()?);
        }
        if is_a_year(&low) {
            let from = NaiveDate::from_ymd_opt(low.parse().ok()?, 1, 1)?;
            return until(from, from.checked_add_months(Months::new(12))?);
        }
        if low == "today" {
            return until(now.date_naive(), now.date_naive().succ_opt()?);
        }
        // A month alone is only read as one after a word like this.
        ["", "in "].iter().find_map(|before| {
            let low = [before, low.as_str()].concat();
            let words = low.split(|c: char| c.is_whitespace() || c == ',');
            let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
            span_in(&words, now).map(|(span, _)| span)
        })
    }

    /// Returns the beginning and the end in milliseconds, which is how the
    /// record counts.
    pub(super) fn in_ms(&self) -> (i64, i64) {
        (self.from.timestamp_millis(), self.to.timestamp_millis())
    }

    /// Whether a moment, in milliseconds, lies in it. The end does not belong
    /// to it.
    pub(super) fn has(&self, at: i64) -> bool {
        let (from, to) = self.in_ms();
        (from..to).contains(&at)
    }
}

/// Whether a word is a year from 2000 to 2199.
fn is_a_year(word: &str) -> bool {
    word.len() == 4 && word.parse::<i32>().is_ok_and(|y| (2000..2200).contains(&y))
}

// ============================================================================
// Internal Helpers: Reading a Question
// ============================================================================

/// Reads a question about an earlier time, or returns None when the message is
/// about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    understand_at(text, Local::now())
}

/// The same for a given present moment, so that a test does not depend on the
/// day.
fn understand_at(text: &str, now: DateTime<Local>) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.?!\"".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    if words.len() > 24 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let span = span_in(&words, now);
    // Without the words for the time, "march" is no setting.
    let rest: Vec<String> = match &span {
        Some((_, at)) => [&words[..at.start], &words[at.end..]].concat(),
        None => words.clone(),
    }
    .into_iter()
    .map(str::to_string)
    .collect();
    let one = preferences::asked_about(&rest).map(|name| Of::One(name.to_string()));
    let all = has(&["settings", "preferences"]).then_some(Of::Settings);
    let span = span.map(|(span, _)| span);

    let goes_back = has(&[
        "put", "set", "bring", "restore", "change", "turn", "make", "go",
    ]) && (has(&["back", "restore"])
        || low.contains("like it was")
        || low.contains("like they were"));
    let asks_for = |first: &[&str]| words.first().is_some_and(|w| first.contains(w));
    if goes_back && !asks_for(&["what", "did", "was", "were", "who", "why", "when", "how"]) {
        // The ? at the end of `one.or(all)?` leaves the function with None when
        // there is nothing to go back to, and span? does so without a time.
        return Some(Wish::Back(one.or(all)?, span?));
    }
    if low.starts_with("who ") && has(&["changed", "turned", "set", "switched", "messed"]) {
        if let Some(Of::One(name)) = one {
            return Some(Wish::Who(name));
        }
        return None;
    }
    let past = has(&["was", "were", "did", "had", "been"]);
    let machine = has(&[
        "pc",
        "computer",
        "laptop",
        "machine",
        "cpu",
        "processor",
        "gpu",
        "chip",
        "desktop",
    ]);
    let warm = has(&[
        "hot",
        "warm",
        "temperature",
        "temperatures",
        "temp",
        "temps",
        "overheating",
    ]);
    if warm && machine && !has(&["outside", "weather", "city", "room"]) && !has(&["why"]) {
        return Some(match span.filter(|_| past) {
            Some(span) => Wish::Was(Of::Warm, span),
            None => Wish::Now(Of::Warm),
        });
    }
    let drive = has(&[
        "disk", "drive", "drives", "disks", "space", "storage", "ssd",
    ]);
    if let (true, true, Some(span)) = (drive, past, span) {
        let how = has(&["full", "free", "left", "much", "used", "space"]);
        return how.then_some(Wish::Was(Of::Full, span));
    }
    if !past || has(&["changed", "change", "changes", "happened", "different"]) {
        return None;
    }
    Some(Wish::Was(one.or(all)?, span?))
}

/// "warm k10temp" for people.
///
/// Returns the part of the computer that a sensor belongs to, or None for one
/// that says nothing to people.
pub(super) fn where_it_is_warm(name: &str) -> Option<&'static str> {
    let sensor = name.strip_prefix("warm ")?;
    let any = |all: &[&str]| all.iter().any(|one| sensor.starts_with(one));
    Some(match () {
        () if any(&["coretemp", "k10temp", "zenpower", "cpu_thermal", "cpu"]) => {
            t!("back_then.processor")
        }
        () if any(&["nvme", "drivetemp"]) => t!("back_then.drive"),
        () if any(&["amdgpu", "nouveau", "radeon", "nvidia", "i915", "xe"]) => {
            t!("back_then.graphics")
        }
        () if any(&["acpitz"]) => t!("back_then.case"),
        () => return None,
    })
}

/// Returns the average, or None for an empty list.
fn mean(all: &[f64]) -> Option<f64> {
    (!all.is_empty()).then(|| all.iter().sum::<f64>() / all.len() as f64)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Answers what understand() read.
    pub(super) fn about_back_then(&mut self, session: &mut Session, wish: &Wish) -> Reply {
        match wish {
            Wish::Was(Of::One(name), span) => self.one_was(name, *span),
            Wish::Was(Of::Settings, span) => self.all_were(session, *span, false),
            Wish::Back(Of::One(name), span) => self.one_goes_back(name, *span),
            Wish::Back(_, span) => self.all_were(session, *span, true),
            Wish::Who(name) => self.who_changed(name),
            Wish::Was(Of::Warm, span) => self.numbers_were("warm ", *span),
            Wish::Was(Of::Full, span) => self.numbers_were("full ", *span),
            Wish::Now(_) => self.how_warm(),
        }
    }

    /// Looked at now, so that the last hours are in it as well.
    ///
    /// A look that fails is only logged. The answer then comes from what the
    /// record had before.
    fn look_at_the_settings(&self) {
        let ask = |command: &str| {
            let said = self.look_up(command);
            said.success().then_some(said.stdout)
        };
        if let Err(e) = self.parts.system.look_at_area(Area::Settings, &ask) {
            self.log("WARN", &["the record of the days failed:", &e].join(" "));
        }
    }

    /// Returns a moment, in milliseconds, in words that fit inside a sentence.
    fn day(&self, ms: i64) -> String {
        let when = Local.timestamp_millis_opt(ms).single();
        when.map_or(String::new(), |when| self.at_in_a_sentence(when))
    }

    /// "on December 22", "last week", and nothing longer than it was said.
    fn span_in_words(&self, span: Span) -> String {
        let days = (span.to.date_naive() - span.from.date_naive()).num_days();
        let ago = (said_at::now().date_naive() - span.from.date_naive()).num_days();
        let other_year = span.from.year() != said_at::now().year();
        let far = if other_year { "%B %-d, %Y" } else { "%B %-d" };
        match days {
            0 | 1 => match ago {
                0 => t!("back_then.today").to_string(),
                1 => t!("back_then.yesterday").to_string(),
                2..=6 => t!("back_then.on", day = span.from.format("%A")),
                _ => t!("back_then.on", day = span.from.format(far)),
            },
            28..=31 if span.from.day() == 1 => {
                let month = if other_year { "%B %Y" } else { "%B" };
                t!("back_then.in_month", month = span.from.format(month))
            }
            _ => t!("back_then.from_on", day = span.from.format(far)),
        }
    }

    /// The same for a button, so that it is understood again.
    fn span_to_say(span: Span) -> String {
        span.from.format("%B %-d %Y").to_string().to_lowercase()
    }

    /// Returns the sentence that says since when the record knows anything.
    fn since_when_i_know(&self, begins_ms: i64) -> String {
        t!("back_then.i_know_since", day = self.day(begins_ms))
    }

    /// What it is when nobody set it.
    ///
    /// Returns the default of a setting, or None when the system does not tell.
    fn as_it_comes(&self, name: &str) -> Option<String> {
        words::default_of(name, Path::new(words::TOLD_IN))
    }

    /// Tells how one setting was at the end of that time, and how it is now,
    /// with a button that brings the old value back when it is another.
    fn one_was(&mut self, name: &str, span: Span) -> Reply {
        self.look_at_the_settings();
        let Some((schema, key)) = preferences::place_of(name) else {
            return Reply::sorry(t!("back_then.not_in_the_record", name = name));
        };
        let place = in_the_record(schema, key);
        let says = |value: Option<String>| {
            let value = value.or_else(|| self.as_it_comes(&place));
            value.map(|value| {
                preferences::value_in_words(name, &value)
                    .unwrap_or_else(|| words::plain(&value).to_string())
            })
        };
        // The last millisecond of it, because the end does not belong to a
        // span.
        let end = span.to.timestamp_millis() - 1;
        let system = &self.parts.system;
        let was = match system.then(Area::Settings, &place, end) {
            None => return Reply::sorry(t!("back_then.nothing_yet")),
            // The record begins later. The oldest value it has is still worth
            // telling.
            Some(Then::BeforeTheRecord { begins_ms }) => {
                let first = system.then(Area::Settings, &place, begins_ms);
                let first = match first {
                    Some(Then::Was(value)) => says(value),
                    _ => None,
                };
                let mut text = self.since_when_i_know(begins_ms);
                if let Some(first) = first {
                    text.push(' ');
                    text.push_str(&t!("back_then.then_it_was", name = name, value = first));
                }
                return Reply::say(text);
            }
            Some(Then::Was(value) | Then::One(value, _)) => value,
        };
        let begin = span.from.timestamp_millis();
        let turned: Vec<_> = system
            .turned(begin, end)
            .into_iter()
            .filter(|one| one.area == Area::Settings && one.name == place)
            .collect();
        let now = system
            .then(Area::Settings, &place, i64::MAX)
            .and_then(|then| match then {
                Then::Was(value) => says(value),
                _ => None,
            });
        let Some(was) = says(was) else {
            return Reply::sorry(t!("back_then.not_in_the_record", name = name));
        };
        let when = self.span_in_words(span);
        let mut text = match turned.last() {
            // It became another in the middle of that time.
            Some(first) => t!(
                "back_then.was_until",
                name = name,
                old = says(first.old.clone()).unwrap_or_default(),
                when = self.day(first.at_ms),
                new = was
            ),
            None => t!("back_then.was", name = name, value = was, when = when),
        };
        let Some(now) = now else {
            return Reply::say(capital(&text));
        };
        text.push(' ');
        if now == was {
            text.push_str(t!("back_then.still_is"));
            return Reply::say(capital(&text));
        }
        text.push_str(&t!("back_then.now_it_is", value = now));
        let back = [
            "put the",
            name,
            "back like it was on",
            &Self::span_to_say(span),
        ]
        .join(" ");
        Reply::say(capital(&text)).choice(t!("back_then.put_it_back"), back)
    }

    /// Sets one setting to what it was at the end of that time. Says so when
    /// the record does not go back that far.
    fn one_goes_back(&mut self, name: &str, span: Span) -> Reply {
        self.look_at_the_settings();
        let place = preferences::place_of(name);
        let Some((schema, key)) = place else {
            return Reply::sorry(t!("back_then.not_in_the_record", name = name));
        };
        let known = in_the_record(schema, key);
        let at = span.to.timestamp_millis() - 1;
        let value = match self.parts.system.then(Area::Settings, &known, at) {
            None => return Reply::sorry(t!("back_then.nothing_yet")),
            Some(Then::BeforeTheRecord { begins_ms }) => {
                return Reply::sorry(self.since_when_i_know(begins_ms))
            }
            Some(Then::Was(value) | Then::One(value, _)) => value,
        };
        let Some(value) = value.or_else(|| self.as_it_comes(&known)) else {
            return Reply::sorry(t!("back_then.not_in_the_record", name = name));
        };
        self.set_like_then(name, vec![(known, value)])
    }

    /// What is different between that moment and now. With `back` it is asked
    /// whether all of it should be like that again.
    ///
    /// The answer lists up to MOST differences. To go back needs a yes, so the
    /// values wait in `session.pending`.
    fn all_were(&mut self, session: &mut Session, span: Span, back: bool) -> Reply {
        self.look_at_the_settings();
        let system = &self.parts.system;
        let Some((begins_ms, _)) = system.known(Area::Settings) else {
            return Reply::sorry(t!("back_then.nothing_yet"));
        };
        let at = span.to.timestamp_millis() - 1;
        let Some(then) = system.picture_of(Area::Settings, at) else {
            return Reply::sorry(self.since_when_i_know(begins_ms));
        };
        let now = system
            .picture_of(Area::Settings, i64::MAX)
            .unwrap_or_default();
        let mut names: Vec<&String> = then.keys().chain(now.keys()).collect();
        names.sort();
        names.dedup();
        let mut lines = Vec::new();
        let mut to_set = Vec::new();
        // Dark mode is one thing for people and two settings for Ubuntu.
        let dark = then.get(COLORS) != now.get(COLORS);
        for name in names {
            let [was, is] = [then.get(name), now.get(name)];
            let either = was.or(is).map_or("", String::as_str);
            if was == is || !is_theirs(name, either) {
                continue;
            }
            if dark && name == THEME {
                to_set.extend(was.map(|value| (name.clone(), value.clone())));
                continue;
            }
            let usual = self.as_it_comes(name);
            let shown = |value: Option<&String>| match value.or(usual.as_ref()) {
                Some(value) => self.setting_value(name, value),
                None => t!("changed.as_it_comes").to_string(),
            };
            let line = t!(
                "back_then.line",
                name = capital(&self.setting_name(name)),
                old = shown(was),
                new = shown(is)
            );
            // Set to what it is anyway.
            if shown(was) == shown(is) {
                continue;
            }
            lines.push(line);
            if let Some(value) = was.or(usual.as_ref()) {
                to_set.push((name.clone(), value.clone()));
            }
        }
        let when = self.span_in_words(span);
        if lines.is_empty() {
            return Reply::say(t!("back_then.all_the_same", when = when));
        }
        let more = lines.len().saturating_sub(MOST);
        let count = lines.len();
        lines.truncate(MOST);
        let mut list = lines.join("\n");
        if more > 0 {
            list.push('\n');
            list.push_str(&t!("back_then.and_more", count = more));
        }
        if to_set.is_empty() {
            return Reply::say(t!("back_then.differ", count = count, when = when)).details(list);
        }
        if back {
            session.pending = Some(Pending::SettingsBack(to_set));
            let asks = t!("back_then.should_they_go_back", count = count, when = when);
            return Reply::ask(asks, "yes").details(list);
        }
        let back = ["put my settings back like on", &Self::span_to_say(span)].join(" ");
        Reply::say(t!("back_then.differ", count = count, when = when))
            .details(list)
            .choice(t!("back_then.put_them_back"), back)
    }

    /// Returns what people call a setting: its name in our list, or what the
    /// system says it does, or else its key with spaces.
    fn setting_name(&self, name: &str) -> String {
        if name == COLORS {
            return t!("back_then.dark_mode").to_string();
        }
        let known = name
            .rsplit_once('/')
            .and_then(|(group, key)| preferences::name_of(&group.replace('/', "."), key));
        known.map(str::to_string).unwrap_or_else(|| {
            let told = words::what_it_does(name, Path::new(words::TOLD_IN));
            told.unwrap_or_else(|| {
                let key = name.rsplit('/').next().unwrap_or(name);
                key.replace('-', " ")
            })
        })
    }

    /// Returns a value in words that fit the setting, or the plain value, cut
    /// at 60 characters.
    fn setting_value(&self, name: &str, value: &str) -> String {
        if name == COLORS {
            return match value.contains("dark") {
                true => t!("back_then.dark_is_on").to_string(),
                false => t!("back_then.dark_is_off").to_string(),
            };
        }
        let known = name
            .rsplit_once('/')
            .and_then(|(group, key)| preferences::name_of(&group.replace('/', "."), key));
        known
            .and_then(|known| preferences::value_in_words(known, value))
            .unwrap_or_else(|| shorten(words::plain(value), 60))
    }

    // ============================================================================
    // Integration Points: Going Back
    // ============================================================================

    /// Sets each one, and writes down how it was, so that "undo" takes all of
    /// it back again.
    ///
    /// `about` is the name for the undo list, and `all` holds pairs of a name
    /// in the record and the value. Returns the answer, which names what could
    /// not be set.
    pub(super) fn set_like_then(&mut self, about: &str, all: Vec<(String, String)>) -> Reply {
        let places: Vec<(String, Place, String)> = all
            .into_iter()
            .filter_map(|(name, value)| {
                let (group, key) = name.rsplit_once('/')?;
                let place = Place::Setting {
                    schema: group.replace('/', "."),
                    key: key.to_string(),
                };
                Some((self.setting_name(&name), place, value))
            })
            .collect();
        // Dark mode was one line in the list, so it counts once.
        let twice = |all: &mut dyn Iterator<Item = &str>| {
            // 1 when both settings of dark mode are in the list, and else 0. A
            // count minus this is the count that people see.
            let mut dark = all.filter(|key| ["color-scheme", "gtk-theme"].contains(key));
            usize::from(dark.next().is_some() && dark.next().is_some())
        };
        let key = |place: &Place| match place {
            Place::Setting { key, .. } => key.clone(),
            _ => String::new(),
        };
        let keys: Vec<String> = places.iter().map(|(_, place, _)| key(place)).collect();
        let count = places.len() - twice(&mut keys.iter().map(String::as_str));
        let first = places.first().map(|(name, _, value)| {
            let said = preferences::value_in_words(name, value);
            let said = said.unwrap_or_else(|| words::plain(value).to_string());
            t!("back_then.is_again", name = name, value = said)
        });
        let hand = Hand {
            runner: self.parts.runner.as_ref(),
            home: &self.parts.home,
            copies: &self.parts.copies,
        };
        let mut outcome = hand.set_all(&places);
        let keys: Vec<String> = outcome.set.iter().map(|set| key(&set.place)).collect();
        let twice = twice(&mut keys.iter().map(String::as_str));
        let (went, failed) = (outcome.set.len() - twice, outcome.failed.len());
        outcome.says = match (count, went) {
            (_, 0) if failed == 0 => t!("back_then.is_like_that").to_string(),
            (_, 0) => return Reply::sorry(t!("back_then.none_went_back")),
            (1, _) => capital(&first.unwrap_or_default()),
            _ => t!("back_then.went_back", count = went),
        };
        if failed > 0 {
            let names: Vec<&str> = outcome
                .failed
                .iter()
                .map(|why| why.split(':').next().unwrap_or(why))
                .collect();
            outcome.says.push(' ');
            outcome
                .says
                .push_str(&t!("back_then.not_these", names = names.join(", ")));
        }
        self.changed(about, Ok(outcome))
    }

    /// Mine is what they asked me for. For the rest only the time is known.
    ///
    /// It compares the time of the change with the undo list. TalkOS is named
    /// when a change to the same setting is there with the same time, give or
    /// take five seconds.
    fn who_changed(&mut self, name: &str) -> Reply {
        self.look_at_the_settings();
        let place = preferences::place_of(name);
        let Some((schema, key)) = place else {
            return Reply::sorry(t!("back_then.not_in_the_record", name = name));
        };
        let known = in_the_record(schema, key);
        let system = &self.parts.system;
        let Some((begins_ms, _)) = system.known(Area::Settings) else {
            return Reply::sorry(t!("back_then.nothing_yet"));
        };
        let turned = system.turned(0, i64::MAX);
        let mut turned = turned
            .into_iter()
            .filter(|one| one.area == Area::Settings && one.name == known);
        let Some(last) = turned.next() else {
            return Reply::say(t!(
                "back_then.nobody",
                name = name,
                day = self.day(begins_ms)
            ));
        };
        let value = |value: &Option<String>| {
            let value = value.clone().or_else(|| self.as_it_comes(&known));
            value.map_or(String::new(), |value| self.setting_value(&known, &value))
        };
        let what = t!(
            "back_then.went_from",
            name = name,
            old = value(&last.old),
            new = value(&last.new),
            when = self.day(last.at_ms)
        );
        // Mine are written down with the time to the second.
        let early = last.after_ms.unwrap_or(last.at_ms - 60_000);
        let asked = self.parts.undo.all().into_iter().rev().find(|change| {
            let at = change.when.timestamp_millis();
            let there = (early - 5_000..=last.at_ms + 5_000).contains(&at);
            there
                && change.set.iter().any(|set| {
                    matches!(&set.place, Place::Setting { schema: s, key: k } if s == schema && k == key)
                })
        });
        let who = match asked {
            Some(change) if !change.asked.is_empty() => {
                t!("back_then.you_asked_me", asked = shorten(&change.asked, 80))
            }
            Some(_) => t!("back_then.it_was_me").to_string(),
            None => t!("back_then.not_me").to_string(),
        };
        Reply::say([capital(&what), who].join(" "))
    }

    /// Tells the average of some readings over a time. `kind` is how their
    /// names begin: "warm " or "full ".
    fn numbers_were(&mut self, kind: &str, span: Span) -> Reply {
        let system = &self.parts.system;
        let (from, to) = (span.from.timestamp_millis(), span.to.timestamp_millis());
        let names = system.names_of_readings(kind);
        let mut lines = Vec::new();
        for name in &names {
            let all: Vec<f64> = system
                .readings(name, from, to)
                .iter()
                .map(|one| one.value)
                .collect();
            let Some(about) = mean(&all) else { continue };
            if let Some(place) = name.strip_prefix("full ") {
                lines.push(t!(
                    "back_then.was_full",
                    place = place,
                    full = about.round()
                ));
            } else if let Some(part) = where_it_is_warm(name) {
                lines.push(t!("back_then.was_warm", part = part, warm = about.round()));
            }
        }
        lines.dedup();
        if lines.is_empty() {
            let last = system.last_reading().map(|at| self.day(at));
            return Reply::say(match last {
                Some(last) => t!(
                    "back_then.no_number",
                    when = self.span_in_words(span),
                    last = last
                ),
                None => t!("back_then.no_number_yet").to_string(),
            });
        }
        let when = capital(&self.span_in_words(span));
        Reply::say([when, ": ".into(), lines.join(", "), ".".into()].concat())
    }

    /// Read right now, and beside it what it is when nobody works here.
    fn how_warm(&mut self) -> Reply {
        let system = &self.parts.system;
        let now = said_at::now().timestamp_millis();
        let all = reads::numbers(system.places().0);
        let warm: Vec<&(String, f64)> = all
            .iter()
            .filter(|(name, _)| where_it_is_warm(name).is_some())
            .collect();
        if warm.is_empty() {
            return Reply::say(t!("back_then.no_sensor"));
        }
        let mut lines = Vec::new();
        for (name, value) in &warm {
            let part = where_it_is_warm(name).unwrap_or_default();
            let usual: Vec<f64> = system
                .readings(name, now - 30 * 86_400_000, now)
                .iter()
                .filter(|one| !one.asked)
                .map(|one| one.value)
                .collect();
            let line = t!("back_then.is_warm", part = part, warm = value.round());
            lines.push(match mean(&usual) {
                Some(usual) => {
                    let usual = t!("back_then.at_rest", warm = usual.round());
                    [line, usual].join(", ")
                }
                None => line,
            });
        }
        // What was asked for is worth keeping, only not from a private chat.
        if !self.is_private() {
            let _ = system.read_off(&all, now, true);
        }
        let hot = warm
            .iter()
            .any(|(name, value)| *value >= 90.0 && !name.contains("nvme") || *value >= 100.0);
        let mut text = capital(&lines.join(". "));
        text.push('.');
        text.push(' ');
        text.push_str(match hot {
            true => t!("back_then.too_hot"),
            false => t!("back_then.fine"),
        });
        Reply::say(text)
    }
}

// ============================================================================
// Internal Helpers: Names
// ============================================================================

/// Whether a person sets this. What programs write down for themselves, like
/// which desktop is for what, is nothing to tell, and nothing to put back
/// without a word about it. `value` helps to tell: a list is hardly set by hand.
fn is_theirs(name: &str, value: &str) -> bool {
    let Some((group, key)) = name.rsplit_once('/') else {
        return false;
    };
    if preferences::name_of(&group.replace('/', "."), key).is_some() {
        return true;
    }
    let is_a_list = value.trim_start().starts_with(['[', '(', '{', '@', '<']);
    // How many desktops there are is up to who keeps them.
    !group.starts_with("org/talkos/") && !is_a_list && !key.ends_with("workspaces")
}

/// Returns the name of a setting as the record writes it: the schema with
/// slashes, and then the key.
fn in_the_record(schema: &str, key: &str) -> String {
    [&schema.replace('.', "/"), key].join("/")
}

/// Returns the text with a capital first letter.
fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the moment that these tests take for now.
    fn monday() -> DateTime<Local> {
        // December 28, 2026.
        Local.with_ymd_and_hms(2026, 12, 28, 9, 0, 0).unwrap()
    }

    /// Checks which days a few words stand for, and that other words name no
    /// time.
    #[test]
    fn a_time_is_named_in_a_few_words() {
        let now = Local.with_ymd_and_hms(2026, 12, 23, 9, 30, 0).unwrap();
        for (text, from, to) in [
            ("yesterday", "2026-12-22", "2026-12-23"),
            ("today", "2026-12-23", "2026-12-24"),
            ("2026-12-01", "2026-12-01", "2026-12-02"),
            ("October", "2026-10-01", "2026-11-01"),
            ("last week", "2026-12-14", "2026-12-21"),
            ("2025", "2025-01-01", "2026-01-01"),
        ] {
            let span = Span::named_at(text, now).unwrap_or_else(|| panic!("{text}"));
            let day = |at: DateTime<Local>| at.format("%Y-%m-%d").to_string();
            assert_eq!(
                (day(span.from).as_str(), day(span.to).as_str()),
                (from, to),
                "{text}"
            );
        }
        assert_eq!(Span::named_at("the boat", now), None);
    }

    /// Returns the first day and the day after the last one of the time in a
    /// text.
    fn days(text: &str) -> Option<(String, String)> {
        let words: Vec<&str> = text.split(' ').collect();
        let (span, _) = span_in(&words, monday())?;
        let day = |at: DateTime<Local>| at.format("%Y-%m-%d").to_string();
        Some((day(span.from), day(span.to)))
    }

    /// Checks the times that people name when they look back.
    #[test]
    fn a_time_that_is_over() {
        for (text, from, to) in [
            ("on march 26", "2026-03-26", "2026-03-27"),
            ("on march 26th 2025", "2025-03-26", "2025-03-27"),
            ("in march", "2026-03-01", "2026-04-01"),
            ("in march 2025", "2025-03-01", "2025-04-01"),
            ("last tuesday", "2026-12-22", "2026-12-23"),
            ("on tuesday", "2026-12-22", "2026-12-23"),
            ("yesterday", "2026-12-27", "2026-12-28"),
            ("last week", "2026-12-21", "2026-12-28"),
            ("last month", "2026-11-01", "2026-12-01"),
            ("two weeks ago", "2026-12-14", "2026-12-15"),
            ("a month ago", "2026-11-28", "2026-11-29"),
        ] {
            let is = days(text);
            assert_eq!(is, Some((from.into(), to.into())), "{text}");
        }
        assert_eq!(days("what may i change"), None);
    }

    /// Checks which settings are told, and which ones programs keep for
    /// themselves.
    #[test]
    fn only_what_people_set_is_told() {
        for (name, value) in [
            ("org/gnome/desktop/interface/text-scaling-factor", "1.25"),
            ("org/gnome/desktop/interface/color-scheme", "'prefer-dark'"),
            (
                "org/gnome/desktop/interface/show-battery-percentage",
                "true",
            ),
            ("org/talkos/desktop/time-opens", "'calendar'"),
        ] {
            assert!(is_theirs(name, value), "{name}");
        }
        for (name, value) in [
            (
                "org/talkos/desktop/desktop-roles",
                "[(uint32 2, 'web', true)]",
            ),
            ("org/talkos/desktop/carried-over", "true"),
            ("org/gnome/shell/enabled-extensions", "['one', 'other']"),
            ("org/gnome/desktop/wm/preferences/num-workspaces", "3"),
        ] {
            assert!(!is_theirs(name, value), "{name}");
        }
    }

    /// Checks what each question is about, and that other messages are left
    /// alone.
    #[test]
    fn what_was_is_asked_in_many_ways() {
        let one = |name: &str| Of::One(name.to_string());
        let of = |text: &str| match understand_at(text, monday()) {
            Some(Wish::Was(of, _)) => Some(("was", of)),
            Some(Wish::Back(of, _)) => Some(("back", of)),
            Some(Wish::Who(name)) => Some(("who", Of::One(name))),
            Some(Wish::Now(of)) => Some(("now", of)),
            None => None,
        };
        for (text, is) in [
            (
                "what were my settings on march 26th 2025?",
                ("was", Of::Settings),
            ),
            (
                "what was my text size last tuesday",
                ("was", one("text size")),
            ),
            (
                "put my settings back like they were last week",
                ("back", Of::Settings),
            ),
            (
                "set the text size back to what it was yesterday",
                ("back", one("text size")),
            ),
            ("who changed my text size?", ("who", one("text size"))),
            ("how hot is my pc", ("now", Of::Warm)),
            ("was my computer hot last week?", ("was", Of::Warm)),
            ("how full was my disk last month", ("was", Of::Full)),
        ] {
            assert_eq!(of(text), Some(is), "{text}");
        }
        for text in [
            "what was the weather yesterday",
            "how hot is it outside",
            "what changed since tuesday",
            "remind me on march 26 to call the bank",
            "put the meeting back to tuesday",
            "who changed the plan",
            "make the text bigger",
            "why is my computer so hot",
        ] {
            assert_eq!(of(text), None, "{text}");
        }
    }
}

// END OF FILE
