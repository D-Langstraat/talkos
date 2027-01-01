//! The weather, the way someone who just looked outside would say it.
//!
//! What is asked is read here from single words, not whole sentences: what
//! belongs to the weather, what names a day, and what is left is the town.
//! The numbers come from the weather skill, which knows sixteen days ahead.

use crate::t;
use chrono::{Datelike, Days, Local, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use super::engine::{Assistant, Pending, Session};
use super::reply::Reply;
use crate::core::settings::LookUp;
use crate::core::skills::builtin::system_weather::{self, Day, Outlook, AHEAD};

/// What someone wants to know about the weather.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Ask {
    /// Empty when none was named.
    pub town: String,
    pub when: When,
    /// Whether it is about getting wet, and by what.
    pub wet: Option<Wet>,
    /// "Is it humid", "how windy".
    pub damp: bool,
    pub wind: bool,
    /// "In celsius." None when it wasn't said.
    pub metric: Option<bool>,
    /// The town is to be kept, and nothing else was asked.
    pub keep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum When {
    #[default]
    Now,
    /// So many days from today.
    Day(u64),
    /// Tonight: what counts is how cold it gets.
    Tonight,
    /// The first and the last of several days.
    Days(u64, u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Wet {
    Rain,
    Snow,
}

pub(super) fn understand(text: &str) -> Option<Ask> {
    understand_on(text, Local::now().date_naive())
}

/// Reads only a day, like "tomorrow", "sunday" or "this weekend". None when it
/// is none.
pub(super) fn only_a_day(day: &str) -> Option<When> {
    understand(&["weather ", day].concat())
        .filter(|ask| ask.town.is_empty() && !ask.keep)
        .map(|ask| ask.when)
}

fn understand_on(text: &str, today: NaiveDate) -> Option<Ask> {
    let text = text.trim().replace('\u{2019}', "'");
    let low = text.to_lowercase();
    if [
        "forget my town",
        "forget my weather town",
        "forget the town",
    ]
    .contains(&low.trim_end_matches(['.', '!']))
    {
        return Some(Ask {
            keep: true,
            ..Ask::default()
        });
    }
    for keep in [
        "my weather town is ",
        "my town is ",
        "use this town for the weather: ",
        "change my weather town to ",
        "set my weather town to ",
        "remember my weather town: ",
    ] {
        if low.starts_with(keep) {
            let town = text[keep.len()..].trim_matches([' ', '.', '!']).to_string();
            return (!town.is_empty() && town.len() < 60).then_some(Ask {
                town,
                keep: true,
                ..Ask::default()
            });
        }
    }

    const ABOUT: &[&str] = &["weather", "forecast", "forecasts"];
    const HEAT: &[&str] = &["temperature", "temperatures", "temp", "temps"];
    const RAIN: &[&str] = &["rain", "raining", "rainy", "umbrella", "raincoat", "wet"];
    const SNOW: &[&str] = &["snow", "snowing", "snowy"];
    const FEEL: &[&str] = &[
        "cold", "hot", "warm", "sunny", "cloudy", "windy", "wind", "humid", "humidity", "storm",
        "stormy", "freezing", "chilly", "nice", "foggy",
    ];
    const SMALL: &[&str] = &[
        "what",
        "what's",
        "whats",
        "is",
        "the",
        "it",
        "it'll",
        "will",
        "be",
        "like",
        "how",
        "how's",
        "hows",
        "give",
        "me",
        "tell",
        "show",
        "get",
        "going",
        "to",
        "gonna",
        "do",
        "does",
        "i",
        "need",
        "should",
        "take",
        "bring",
        "wear",
        "a",
        "an",
        "any",
        "chance",
        "chances",
        "of",
        "there",
        "look",
        "looks",
        "looking",
        "can",
        "could",
        "you",
        "please",
        "us",
        "about",
        "are",
        "we",
        "have",
        "right",
        "so",
        "and",
        "high",
        "low",
        "full",
        "whole",
        "entire",
        "outside",
        "out",
        "check",
        "want",
        "know",
        "see",
        "expect",
        "expected",
        "hey",
        "paco",
        "ok",
        "report",
        "update",
        "current",
        "currently",
        "when",
        "on",
        "over",
        "for",
        "in",
        "at",
        "near",
        "next",
        "this",
        "coming",
        "days",
        "day",
        "degrees",
        "jacket",
        "coat",
        "if",
        "during",
        "just",
        "much",
        "or",
        "would",
        "i'd",
        "way",
        "later",
        "then",
        "again",
        "stop",
        "early",
        "due",
        "morning",
        "afternoon",
        "evening",
        "night",
        "local",
        "daily",
        "ahead",
        "some",
        "upcoming",
        "got",
        "today's",
        "tomorrow's",
        "week's",
        "tonight's",
    ];

    // Each word as it was typed, and to compare.
    let words: Vec<(&str, String)> = text
        .split_whitespace()
        .map(|w| {
            let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
            (w, bare.to_lowercase())
        })
        .filter(|(_, low)| !low.is_empty())
        .collect();
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|(_, w)| any.contains(&w.as_str()));

    let mut ask = Ask::default();
    let mut left: Vec<usize> = Vec::new();
    let mut named: Option<When> = None;
    for (i, (_, word)) in words.iter().enumerate() {
        let word = word.as_str();
        let plain = word.strip_suffix("'s").unwrap_or(word);
        let before = |n: usize| i.checked_sub(n).map_or("", |at| words[at].1.as_str());
        let after = words.get(i + 1).map_or("", |(_, w)| w.as_str());
        match plain {
            "now" => {}
            "today" => named = named.or(Some(When::Day(0))),
            "tonight" => named = Some(When::Tonight),
            // "The day after tomorrow."
            "tomorrow" if before(1) == "after" => named = Some(When::Day(2)),
            "tomorrow" => named = Some(When::Day(1)),
            "after" if after == "tomorrow" => {}
            "week" if before(1) == "next" => {
                let monday = u64::from(7 - today.weekday().num_days_from_monday());
                named = Some(When::Days(monday, monday + 6));
            }
            "week" | "weekly" => named = Some(When::Days(0, 6)),
            "weeks" => named = Some(When::Days(0, 13)),
            "weekend" => {
                let saturday = until(today, Weekday::Sat);
                named = Some(match today.weekday() {
                    Weekday::Sun if before(1) != "next" => When::Day(0),
                    _ => When::Days(saturday, saturday + 1),
                });
            }
            "few" | "couple" => named = Some(When::Days(0, 2)),
            "celsius" | "centigrade" | "metric" => ask.metric = Some(true),
            "fahrenheit" => ask.metric = Some(false),
            "c" if before(1) == "in" || before(1) == "degrees" => ask.metric = Some(true),
            "f" if before(1) == "in" || before(1) == "degrees" => ask.metric = Some(false),
            _ => {
                if let Ok(day) = plain.parse::<Weekday>() {
                    let ahead = until(today, day);
                    // "Friday through Sunday."
                    named = Some(match named {
                        Some(When::Day(from)) if from < ahead && !left.contains(&(i - 1)) => {
                            When::Days(from, ahead)
                        }
                        _ => When::Day(ahead),
                    });
                } else if let Some(count) = number(plain) {
                    // "The next 5 days", "in 3 days", "a 10-day forecast".
                    let days = plain.contains("day") || ["day", "days"].contains(&after);
                    if !days || count == 0 {
                        return None;
                    }
                    named = Some(match before(1) {
                        "in" => When::Day(count),
                        _ => When::Days(0, count - 1),
                    });
                } else if let Some(day) = day_of_month(plain) {
                    named = Some(When::Day(until_date(today, day)));
                } else if (plain == "through" || plain == "till" || plain == "until")
                    && matches!(named, Some(When::Day(_)))
                {
                    // What comes next ends the span.
                } else if ![ABOUT, HEAT, RAIN, SNOW, FEEL, SMALL]
                    .iter()
                    .any(|known| known.contains(&plain) || known.contains(&word))
                {
                    left.push(i);
                }
            }
        }
    }

    let asks = words.first().is_some_and(|(_, first)| {
        [
            "will", "is", "when", "how", "how's", "do", "should", "any", "what", "what's", "going",
            "gonna", "does", "are", "tell", "can",
        ]
        .contains(&first.as_str())
    }) || text.ends_with('?');
    let outside = has(&["it", "outside", "out", "there", "gonna"]) || named.is_some();
    let raining = has(RAIN) || has(SNOW);
    let is_it = has(ABOUT)
        || (has(HEAT) && (outside || has(&["in"]) || words.len() <= 3))
        || (raining && asks && (outside || has(&["need", "chance", "chances"])))
        || (raining && named.is_some() && words.len() <= 3)
        || (has(FEEL) && asks && outside && !has(&["nice", "way"]));
    if !is_it {
        return None;
    }
    if raining {
        ask.wet = Some(if has(SNOW) { Wet::Snow } else { Wet::Rain });
    }
    ask.damp = has(&["humid", "humidity"]);
    ask.wind = has(&["wind", "windy"]);
    // "When will it rain" looks as far as anyone can see.
    ask.when = match named {
        Some(when) => when,
        None if has(&["when"]) && ask.wet.is_some() => When::Days(0, AHEAD - 1),
        None if ask.wet.is_some() && has(&["will", "going", "gonna", "chance", "need"]) => {
            When::Day(0)
        }
        None if has(&["days"]) => When::Days(0, 6),
        None => When::Now,
    };

    // What is left is the town, when it stands where a town would.
    if let (Some(&first), Some(&last)) = (left.first(), left.last()) {
        let together = last - first + 1 == left.len() && left.len() <= 4;
        let next_to = |i: Option<usize>| {
            i.and_then(|i| words.get(i))
                .is_some_and(|(_, w)| ABOUT.contains(&w.as_str()) || HEAT.contains(&w.as_str()))
        };
        let introduced = first
            .checked_sub(1)
            .is_some_and(|i| ["in", "for", "at", "near"].contains(&words[i].1.as_str()));
        let fits = introduced || next_to(first.checked_sub(1)) || next_to(Some(last + 1));
        let odd = [
            "my", "your", "cpu", "gpu", "computer", "pc", "laptop", "app", "apps", "station",
            "widget", "api", "file", "folder", "remind", "every", "alert", "alerts", "website",
        ];
        if !together || !fits || left.iter().any(|&i| odd.contains(&words[i].1.as_str())) {
            return None;
        }
        ask.town = words[first..=last]
            .iter()
            .map(|(typed, _)| *typed)
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_string();
        if ask.town.ends_with("'s") && next_to(Some(last + 1)) {
            ask.town.truncate(ask.town.len() - 2);
        }
    }
    Some(ask)
}

/// Days until the next such day, today counting as one.
fn until(today: NaiveDate, day: Weekday) -> u64 {
    let (from, to) = (
        today.weekday().num_days_from_monday(),
        day.num_days_from_monday(),
    );
    u64::from((7 + to - from) % 7)
}

fn until_date(today: NaiveDate, day: u32) -> u64 {
    (0..62)
        .find(|ahead| {
            today
                .checked_add_days(Days::new(*ahead))
                .is_some_and(|date| date.day() == day)
        })
        .unwrap_or(0)
}

/// "5", "five", "10-day".
fn number(word: &str) -> Option<u64> {
    let word = word
        .trim_end_matches("days")
        .trim_end_matches("day")
        .trim_end_matches('-');
    let names = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    names
        .iter()
        .position(|name| *name == word)
        .map(|i| i as u64 + 1)
        .or_else(|| word.parse().ok())
}

/// "28th"
fn day_of_month(word: &str) -> Option<u32> {
    let day = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end))?;
    day.parse().ok().filter(|day| (1..=31).contains(day))
}

impl Assistant {
    pub(super) fn weather(&mut self, session: &mut Session, ask: Ask) -> Reply {
        if ask.keep {
            return self.keep_town(&ask.town);
        }
        // Someone who wants nothing looked up on the web means this too.
        if self.settings.web.look_up == LookUp::Never {
            return Reply::sorry(t!("weather.comes_from_the_web")).choice(
                t!("weather.ask_me_before"),
                "ask me before you look things up",
            );
        }
        let own = &self.settings.weather.town;
        let named = !ask.town.is_empty();
        let town = if named { ask.town.clone() } else { own.clone() };
        if town.is_empty() {
            session.pending = Some(Pending::Town(ask));
            return Reply::ask_back(match self.is_private() {
                true => t!("weather.for_which_town"),
                false => t!("weather.for_which_town_ill_remember_it"),
            });
        }
        let nothing_kept = own.is_empty();
        let mut reply = self.look_outside(&town, &ask);
        // Once is enough to say where you are.
        if reply.ok && named && nothing_kept {
            reply = reply.choice(
                t!("weather.remember_for_the_weather", town = town),
                format!("my weather town is {town}"),
            );
        }
        reply
    }

    /// The answer to "for which town?"
    pub(super) fn town(&mut self, session: &mut Session, said: &str, ask: Ask) -> Reply {
        let town = said
            .trim()
            .trim_end_matches(['.', '!'])
            .trim_start_matches("in ")
            .trim_start_matches("for ");
        let mut reply = self.look_outside(town, &ask);
        if !reply.ok {
            session.pending = Some(Pending::Town(ask));
            reply.asks = true;
            return reply;
        }
        // It was only asked for, so nothing of it stays.
        if self.is_private() {
            return reply;
        }
        self.settings.weather.town = town.to_string();
        if let Err(e) = self.settings.save() {
            self.log("WARN", &format!("town not kept: {e}"));
        }
        reply
    }

    fn keep_town(&mut self, town: &str) -> Reply {
        self.settings.weather.town = town.to_string();
        match self.settings.save() {
            Ok(()) if town.is_empty() => Reply::say(t!("weather.forgotten_ill_ask_when_you_want")),
            Ok(()) => Reply::say(t!("weather.got_it_the_weather_is_about", town = town)),
            Err(e) => Reply::sorry(t!("weather.i_couldnt_keep_that", e = e)),
        }
    }

    fn look_outside(&mut self, town: &str, ask: &Ask) -> Reply {
        if let Some(metric) = ask.metric.filter(|_| !self.is_private()) {
            self.settings.weather.unit = if metric { "c" } else { "f" }.to_string();
            if let Err(e) = self.settings.save() {
                self.log("WARN", &format!("unit not kept: {e}"));
            }
        }
        let metric = match self.settings.weather.unit.as_str() {
            "c" => true,
            "f" => false,
            _ => !counts_in_fahrenheit(),
        };
        let metric = ask.metric.unwrap_or(metric);
        match system_weather::outlook(town, metric) {
            Ok(seen) => Reply::say(in_words(&seen, ask)),
            Err(sorry) => Reply::sorry(sorry),
        }
    }
}

/// Whether people here say Fahrenheit, going by how this system is set up.
fn counts_in_fahrenheit() -> bool {
    let set = ["LC_ALL", "LC_MEASUREMENT", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let place = set
        .split(['.', '@'])
        .next()
        .and_then(|lang| lang.split('_').nth(1))
        .unwrap_or("US");
    ["US", "PR", "BS", "BZ", "KY", "PW", "LR"].contains(&place)
}

/// From this chance on, it is worth a word.
const WORTH_SAYING: i32 = 25;
/// From this chance on, "yes, take the umbrella" is right.
const LIKELY: i32 = 50;

fn in_words(seen: &Outlook, ask: &Ask) -> String {
    let unit = if seen.metric { "°C" } else { "°F" };
    let place = seen.place.split(',').next().unwrap_or(&seen.place).trim();
    let last = seen.days.len().saturating_sub(1) as u64;
    let too_far = || {
        let end = seen.days.last().map_or(String::new(), |day| {
            t!("weather.it_reaches", format = day.date.format("%A, %B %-d"))
        });
        t!("weather.the_forecast_doesnt_go_that_far", end = end)
    };
    let mut text = match (ask.when, ask.wet) {
        (When::Now, wet) => {
            let now = &seen.now;
            let sky = sky(&now.conditions);
            let mut text = match wet {
                Some(wet) if is_wet(&now.conditions, wet) => {
                    t!("weather.yes_its_in", sky = sky, place = place)
                }
                Some(wet) => t!(
                    "weather.it_isnt_ing_in_right_now",
                    name = wet.name(),
                    place = place
                ),
                None => t!(
                    "weather.its_and_in",
                    degrees = whole(now.degrees),
                    unit = unit,
                    sky = sky,
                    place = place
                ),
            };
            if ask.damp {
                text.push_str(&t!("weather.humidity_is", humidity = whole(now.humidity)));
            }
            if ask.wind || now.wind >= seen.strong_wind() {
                text.push_str(&t!(
                    "weather.the_wind_is_at",
                    wind = whole(now.wind),
                    speed = seen.speed()
                ));
            }
            return text;
        }
        (When::Day(n), _) | (When::Days(n, _), _) if n > last => return too_far(),
        (When::Tonight, None) => {
            let Some(day) = seen.days.first() else {
                return too_far();
            };
            t!(
                "weather.tonight_it_goes_down_to_in",
                low = whole(day.low),
                unit = unit,
                place = place
            ) + &chance(day, seen.metric)
        }
        (When::Day(_) | When::Tonight | When::Days(..), Some(wet)) => {
            let (from, to) = match ask.when {
                When::Day(n) => (n, n),
                When::Days(from, to) => (from, to.min(last)),
                _ => (0, 0),
            };
            return wet_days(seen, wet, from as usize, to as usize, place);
        }
        (When::Day(n), None) => {
            let Some(day) = seen.days.get(n as usize) else {
                return too_far();
            };
            let mut text = t!("weather.its_in_between_and", as = name_of(day, n as usize, true), conditions = sky(&day.conditions), place = place, low = whole(day.low), high = whole(day.high), unit = unit);
            text.push_str(&chance(day, seen.metric));
            if ask.wind || day.wind >= seen.strong_wind() {
                text.push_str(&t!(
                    "weather.the_wind_reaches",
                    wind = whole(day.wind),
                    speed = seen.speed()
                ));
            }
            text
        }
        (When::Days(from, to), None) => {
            let days = seen
                .days
                .iter()
                .enumerate()
                .skip(from as usize)
                .take((to.min(last) - from + 1) as usize);
            let lines: Vec<String> = days
                .map(|(n, day)| {
                    let wet = day.chance.filter(|c| *c >= WORTH_SAYING);
                    let wet = wet.map_or(String::new(), |c| format!(", {c}%"));
                    t!(
                        "weather.to",
                        day = name_of(day, n, false),
                        conditions = sky_name(&day.conditions),
                        wet = wet,
                        low = whole(day.low),
                        high = whole(day.high)
                    )
                })
                .collect();
            let mut text = t!(
                "weather.in",
                place = place,
                unit = unit,
                lines = lines.join("\n")
            );
            if to > last {
                text.push_str(&format!("\n{}", too_far()));
            }
            text
        }
    };
    if ask.damp && matches!(ask.when, When::Day(_)) {
        text.push_str(t!("weather.the_forecast_has_no_humidity_for"));
    }
    text
}

impl Wet {
    fn name(self) -> &'static str {
        match self {
            Wet::Rain => "rain",
            Wet::Snow => "snow",
        }
    }
}

/// Whether, and when, it rains or snows in these days.
fn wet_days(seen: &Outlook, wet: Wet, from: usize, to: usize, place: &str) -> String {
    let likely = |day: &Day| {
        is_wet(&day.conditions, wet) && day.chance.is_none_or(|chance| chance >= WORTH_SAYING)
    };
    let percent = |day: &Day| day.chance.map_or(String::new(), |c| format!(" ({c}%)"));
    let what = wet.name();
    let hits: Vec<(usize, &Day)> = seen
        .days
        .iter()
        .enumerate()
        .filter(|(n, day)| (from..=to).contains(n) && likely(day))
        .collect();
    if from == to {
        let Some(day) = seen.days.get(from) else {
            return String::new();
        };
        let when = name_of(day, from, false).to_lowercase_first();
        if likely(day) {
            let sure = day.chance.is_none_or(|c| c >= LIKELY);
            let how = if sure {
                t!("weather.yes_it_looks_like")
            } else {
                t!("weather.maybe_theres_a_chance_of")
            };
            return t!(
                "weather.in_2",
                how = how,
                what = what,
                when = on(&when),
                place = place,
                day = percent(day)
            );
        }
        let next = seen
            .days
            .iter()
            .enumerate()
            .skip(from + 1)
            .find(|(_, d)| likely(d));
        let next = next.map_or(String::new(), |(n, day)| {
            t!(
                "weather.the_next_may_come",
                what = what,
                trim_end = on(&name_of(day, n, false).to_lowercase_first()).trim_end(),
                day = percent(day)
            )
        });
        return t!(
            "weather.no_in",
            what = what,
            when = on(&when),
            place = place,
            next = next
        );
    }
    if hits.is_empty() {
        let until = seen.days.get(to.min(seen.days.len().saturating_sub(1)));
        let until = until.map_or(String::new(), |day| {
            format!(" up to {}", day.date.format("%A, %B %-d"))
        });
        return t!("weather.no_in_2", what = what, place = place, until = until);
    }
    let named: Vec<String> = hits
        .iter()
        .take(4)
        .map(|(n, day)| name_of(day, *n, false).to_lowercase_first() + &percent(day))
        .collect();
    let list = match named.as_slice() {
        [one] => one.clone(),
        [first @ .., last] => t!("weather.and", first = first.join(", "), last = last),
        [] => String::new(),
    };
    let mut what = what.to_string();
    if let Some(first) = what.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    t!(
        "weather.looks_likely_in",
        what = what,
        place = place,
        trim_end = on(&list).trim_end()
    )
}

/// "on Friday ", but "today " and "tomorrow ".
fn on(day: &str) -> String {
    if day.starts_with("today") || day.starts_with("tomorrow") {
        format!("{day} ")
    } else {
        format!("on {day} ")
    }
}

trait LowerFirst {
    fn to_lowercase_first(&self) -> String;
}

impl LowerFirst for String {
    /// "Today" inside a sentence. Names of days stay as they are.
    fn to_lowercase_first(&self) -> String {
        match self.as_str() {
            "Today" => "today".into(),
            "Tomorrow" => "tomorrow".into(),
            other => other.into(),
        }
    }
}

/// "Today", "Friday", and from a week on "Friday, January 1".
fn name_of(day: &Day, ahead: usize, starts: bool) -> String {
    match ahead {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 if starts => t!("weather.on", format = day.date.format("%A")),
        2..=6 => day.date.format("%A").to_string(),
        _ if starts => t!("weather.on", format = day.date.format("%A, %B %-d,")),
        _ => day.date.format("%a, %b %-d").to_string(),
    }
}

/// How likely it is to get wet, when the sky doesn't say so already.
fn chance(day: &Day, metric: bool) -> String {
    let Some(chance) = day.chance.filter(|c| *c >= WORTH_SAYING) else {
        return String::new();
    };
    let freezing = if metric { 0.0 } else { 32.0 };
    let what = if is_wet(&day.conditions, Wet::Snow) || day.high <= freezing {
        "snow"
    } else if is_wet(&day.conditions, Wet::Rain) || day.low > freezing {
        "rain"
    } else {
        "rain or snow"
    };
    t!("weather.the_chance_of_is", what = what, chance = chance)
}

fn is_wet(conditions: &str, wet: Wet) -> bool {
    let low = conditions.to_lowercase();
    match wet {
        Wet::Snow => low.contains("snow"),
        Wet::Rain => ["rain", "drizzle", "thunderstorm"]
            .iter()
            .any(|word| low.contains(word)),
    }
}

fn whole(number: f64) -> i64 {
    number.round() as i64
}

/// Fits in a list: "light snow".
fn sky_name(conditions: &str) -> String {
    let low = conditions.to_lowercase();
    let much = if low.starts_with("light") || low.starts_with("slight") {
        "light "
    } else if ["heavy", "dense", "violent"]
        .iter()
        .any(|word| low.starts_with(word))
    {
        "heavy "
    } else {
        ""
    };
    match low.as_str() {
        "clear sky" => "clear".into(),
        "mainly clear" => "mostly clear".into(),
        "overcast" => "cloudy".into(),
        "depositing rime fog" => "fog".into(),
        "unknown conditions" => "unclear".into(),
        _ if low.contains("thunderstorm") => "thunderstorms".into(),
        _ if low.contains("freezing") => t!("weather.freezing_rain", much = much),
        _ if low.contains("snow") => format!("{much}snow"),
        _ if low.contains("drizzle") => "drizzle".into(),
        _ if low.contains("rain") => format!("{much}rain"),
        _ => low,
    }
}

/// Fits after "it's 17 and".
fn sky(conditions: &str) -> String {
    let low = conditions.to_lowercase();
    match low.as_str() {
        "clear sky" => "clear".into(),
        "mainly clear" => "mostly clear".into(),
        "fog" | "depositing rime fog" => "foggy".into(),
        "unknown conditions" => "hard to read".into(),
        _ if low.contains("thunderstorm") => "stormy".into(),
        _ => {
            let much = if low.starts_with("light") || low.starts_with("slight") {
                " lightly"
            } else if low.starts_with("heavy")
                || low.starts_with("dense")
                || low.starts_with("violent")
            {
                " hard"
            } else {
                ""
            };
            if low.contains("freezing") {
                "raining ice".into()
            } else if low.contains("snow") {
                format!("snowing{much}")
            } else if low.contains("drizzle") {
                "drizzling".into()
            } else if low.contains("rain") {
                format!("raining{much}")
            } else {
                low
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::skills::builtin::system_weather::Now;

    /// A Wednesday.
    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
    }

    fn asked(text: &str) -> Ask {
        understand_on(text, today()).unwrap_or_else(|| panic!("not understood: {text}"))
    }

    #[test]
    fn a_span_of_days_is_never_a_town() {
        for (said, town, when) in [
            ("weather", "", When::Now),
            ("what's the weather", "", When::Now),
            ("weather tomorrow", "", When::Day(1)),
            ("weather in Denver tomorrow", "Denver", When::Day(1)),
            (
                "what's the weather tomorrow in new york",
                "new york",
                When::Day(1),
            ),
            ("Denver weather", "Denver", When::Now),
            ("what's Denver's weather today?", "Denver", When::Day(0)),
            ("weather in Paris right now", "Paris", When::Now),
            (
                "weather in Denver, CO this week",
                "Denver, CO",
                When::Days(0, 6),
            ),
            ("give me the weather for the week", "", When::Days(0, 6)),
            ("weather this week", "", When::Days(0, 6)),
            (
                "what's the weather for the next 5 days",
                "",
                When::Days(0, 4),
            ),
            ("10-day forecast", "", When::Days(0, 9)),
            ("five day forecast for oslo", "oslo", When::Days(0, 4)),
            ("what's the weather this weekend", "", When::Days(3, 4)),
            ("weather friday", "", When::Day(2)),
            ("how cold will it be on saturday", "", When::Day(3)),
            ("weather next week", "", When::Days(5, 11)),
            ("weather in 3 days", "", When::Day(3)),
            ("weather on the 28th", "", When::Day(5)),
            (
                "the day after tomorrow, how's the weather",
                "",
                When::Day(2),
            ),
            ("weather friday through sunday", "", When::Days(2, 4)),
            ("temperature tonight", "", When::Tonight),
            ("temperature in Oslo", "Oslo", When::Now),
            ("how cold is it outside", "", When::Now),
        ] {
            let ask = asked(said);
            assert_eq!((ask.town.as_str(), ask.when), (town, when), "{said}");
        }
    }

    #[test]
    fn rain_and_snow_are_asked_about_in_many_ways() {
        for (said, wet, when) in [
            ("will it snow this week", Wet::Snow, When::Days(0, 6)),
            ("when will it rain", Wet::Rain, When::Days(0, AHEAD - 1)),
            ("will it rain", Wet::Rain, When::Day(0)),
            ("will it rain in Seattle tomorrow?", Wet::Rain, When::Day(1)),
            ("is it raining", Wet::Rain, When::Now),
            ("do i need an umbrella", Wet::Rain, When::Day(0)),
            ("any chance of snow on friday", Wet::Snow, When::Day(2)),
        ] {
            let ask = asked(said);
            assert_eq!((ask.wet, ask.when), (Some(wet), when), "{said}");
        }
    }

    #[test]
    fn other_things_are_not_the_weather() {
        for said in [
            "open the weather app",
            "what's the temperature of my cpu",
            "how hot is my computer",
            "remind me to check the weather every day",
            "is it hard to learn python",
            "play purple rain",
            "how's it going",
            "what is it",
            "find the file about snow",
            "make a folder called weather reports",
            "what is a nice way to say no",
        ] {
            assert_eq!(understand_on(said, today()), None, "{said}");
        }
    }

    fn day(ahead: u64, conditions: &str, low: f64, high: f64, chance: i32) -> Day {
        Day {
            date: today() + Days::new(ahead),
            conditions: conditions.into(),
            low,
            high,
            chance: Some(chance),
            wind: 5.0,
        }
    }

    fn denver() -> Outlook {
        Outlook {
            place: "Denver, Colorado, United States".into(),
            metric: false,
            now: Now {
                degrees: 21.4,
                conditions: "Clear sky".into(),
                humidity: 45.0,
                wind: 3.8,
            },
            days: vec![
                day(0, "Clear sky", 14.2, 45.0, 0),
                day(1, "Overcast", 20.0, 41.0, 30),
                day(2, "Slight snowfall", 12.0, 30.0, 70),
                day(3, "Partly cloudy", 10.0, 35.0, 5),
            ],
        }
    }

    #[test]
    fn said_like_a_person() {
        let seen = denver();
        for (said, answer) in [
            ("weather", "It's 21°F and clear in Denver."),
            (
                "how humid is it",
                "It's 21°F and clear in Denver. Humidity is 45%.",
            ),
            (
                "weather tomorrow",
                "Tomorrow it's overcast in Denver, between 20 and 41°F. The chance of rain or \
                 snow is 30%.",
            ),
            ("weather tonight", "Tonight it goes down to 14°F in Denver."),
            (
                "weather for the next 4 days",
                "Denver, in °F:\nToday: clear, 14 to 45\nTomorrow: cloudy, 30%, 20 to 41\n\
                 Friday: light snow, 70%, 12 to 30\nSaturday: partly cloudy, 10 to 35",
            ),
            (
                "will it snow",
                "No snow today in Denver. The next snow may come on Friday (70%).",
            ),
            (
                "will it snow friday",
                "Yes, it looks like snow on Friday in Denver (70%).",
            ),
            (
                "will it snow this week",
                "Snow looks likely in Denver on Friday (70%).",
            ),
            (
                "when will it rain",
                "No rain in Denver up to Saturday, December 26.",
            ),
            (
                "weather in 9 days",
                "The forecast doesn't go that far. It reaches Saturday, December 26.",
            ),
        ] {
            assert_eq!(in_words(&seen, &asked(said)), answer, "{said}");
        }
    }
}
