// ============================================================================
// File: talkos-core/src/core/assistant/timer.rs
// Module: Timers, Stopwatches and Alarms (wishes and answers)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what people say about timers and does it: "set a pasta timer for 8
// minutes", "pause it", "two more minutes", "how long is left?", "start a
// stopwatch", "wake me at 7".
//
//   - Where they are kept: core/timers.rs keeps the timers and knows when
//     they end. This file understands the sentences and says how it stands.
//   - Alarms are planned with the reminders in schedule.rs, and ring like a
//     timer.
//   - What runs changes what is understood: "stop" means the timer while one
//     rings, and nothing here when none does. So `understand` gets the list of
//     those that are there.
//   - Limit: the sentences it understands are English.
// ============================================================================

use super::engine::{Assistant, Session};
use super::reply::Reply;
use super::said_at;
use super::schedule::{self, Draft};
use crate::core::timers::{Kind, State, Timer, Timers};
use crate::t;
use chrono::{DateTime, Duration, Local};

// ============================================================================
// Wishes
// ============================================================================

/// Which timer is meant.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Which {
    /// The one there is, or the one they just talked about.
    It,
    All,
    /// The one with this number. The buttons use it.
    Number(i64),
    /// The one with this name.
    Named(String),
    /// "The 5 minute timer"
    Length(i64),
    /// Any of this kind, for example "the stopwatch".
    Kind(Kind),
}

/// What someone wants with a timer, a stopwatch or an alarm.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Wish {
    Start {
        kind: Kind,
        /// Seconds. Nothing when they didn't say.
        length: Option<i64>,
        name: String,
    },
    Pause(Which),
    GoOn(Which),
    Stop(Which),
    /// Seconds more, or less.
    Add(Which, i64),
    /// From the start.
    Again(Which),
    Left(Which),
    /// An alarm for a time of day.
    Alarm(Draft),
    ShowAlarms,
    /// Alarms whose words hold this text. An empty text means all of them.
    CancelAlarms(String),
}

// ============================================================================
// Understanding Lengths of Time
// ============================================================================

/// Returns the number that a word stands for, in letters or in digits, or None
/// when it is no number.
fn number(word: &str) -> Option<f64> {
    const WORDS: &[(&str, f64)] = &[
        ("a", 1.0),
        ("an", 1.0),
        ("one", 1.0),
        ("another", 1.0),
        ("two", 2.0),
        ("couple", 2.0),
        ("three", 3.0),
        ("four", 4.0),
        ("five", 5.0),
        ("six", 6.0),
        ("seven", 7.0),
        ("eight", 8.0),
        ("nine", 9.0),
        ("ten", 10.0),
        ("eleven", 11.0),
        ("twelve", 12.0),
        ("thirteen", 13.0),
        ("fourteen", 14.0),
        ("fifteen", 15.0),
        ("sixteen", 16.0),
        ("seventeen", 17.0),
        ("eighteen", 18.0),
        ("nineteen", 19.0),
        ("twenty", 20.0),
        ("thirty", 30.0),
        ("forty", 40.0),
        ("fifty", 50.0),
        ("sixty", 60.0),
        ("ninety", 90.0),
    ];
    let found = WORDS.iter().find(|(w, _)| *w == word).map(|(_, n)| *n);
    found.or_else(|| {
        let digits = word.starts_with(|c: char| c.is_ascii_digit());
        digits.then(|| word.replace(',', ".").parse().ok())?
    })
}

/// Returns how many seconds one of this unit has, or None when the word is no
/// unit.
fn unit(word: &str) -> Option<f64> {
    match word.trim_end_matches('s') {
        "" if word == "s" => Some(1.0),
        "sec" | "second" => Some(1.0),
        "m" | "min" | "minute" => Some(60.0),
        "h" | "hr" | "hour" => Some(3600.0),
        "day" => Some(86_400.0),
        _ => None,
    }
}

/// Returns the seconds in a length that is written as one word: "1h30m", "90s",
/// "5min" or "5:30". None for any other word.
fn joined(word: &str) -> Option<f64> {
    if !word.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if word.contains(':') {
        let parts: Option<Vec<f64>> = word.split(':').map(|p| p.parse().ok()).collect();
        return match parts?.as_slice() {
            [minutes, seconds] => Some(minutes * 60.0 + seconds),
            [hours, minutes, seconds] => Some(hours * 3600.0 + minutes * 60.0 + seconds),
            _ => None,
        };
    }
    let (mut all, mut last, mut rest) = (0.0, None, word);
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
        let count: f64 = rest[..digits.unwrap_or(rest.len())].parse().ok()?;
        rest = &rest[digits.unwrap_or(rest.len())..];
        let letters = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let each = match (&rest[..letters], last) {
            // "1h30" goes on with the next smaller one.
            ("", Some(before)) if before > 1.0 => before / 60.0,
            (name, _) => unit(name)?,
        };
        rest = &rest[letters..];
        all += count * each;
        last = Some(each);
    }
    Some(all)
}

/// Returns the length in these words, in seconds, and the words that aren't
/// about it.
///
/// `words` have to be in small letters. The parts are added up, so "1 hour and
/// 20 minutes" is one length. Anything under a second or over 30 days gives no
/// length.
pub(super) fn length_in(words: &[String]) -> (Option<i64>, Vec<String>) {
    let at = |i: usize| words.get(i).map_or("", String::as_str);
    let (mut all, mut rest) = (None::<f64>, Vec::new());
    let mut i = 0;
    while i < words.len() {
        // Reads "and a half" or "and a quarter" at place `i`: how much it adds,
        // and how many words it takes.
        let half = |i: usize| match (at(i), at(i + 1), at(i + 2)) {
            ("and", "a", "half") => Some((0.5, 3)),
            ("and", "a", "quarter") => Some((0.25, 3)),
            _ => None,
        };
        // "half an hour", "a quarter of an hour", "half a minute"
        // One word more when an "a" stands in front: "a quarter".
        let start = usize::from(at(i) == "a" && ["half", "quarter"].contains(&at(i + 1)));
        let part = match at(i + start) {
            "half" => Some(0.5),
            "quarter" => Some(0.25),
            _ => None,
        };
        if let Some(part) = part {
            let mut next = i + start + 1;
            while ["of", "an", "a"].contains(&at(next)) {
                next += 1;
            }
            if let Some(each) = unit(at(next)) {
                all = Some(all.unwrap_or(0.0) + part * each);
                i = next + 1;
                continue;
            }
        }
        if let Some(mut count) = number(at(i)) {
            let mut next = i + 1;
            // "twenty five", "a couple of"
            if count >= 20.0 && count % 10.0 == 0.0 {
                if let Some(ones) = number(at(next)).filter(|n| *n < 10.0 && *n > 0.0) {
                    if !["a", "an"].contains(&at(next)) {
                        count += ones;
                        next += 1;
                    }
                }
            }
            while ["of", "more", "extra", "couple"].contains(&at(next)) {
                if at(next) == "couple" {
                    count = 2.0;
                }
                next += 1;
            }
            // "two and a half minutes"
            if let Some((more, took)) = half(next) {
                if unit(at(next + took)).is_some() {
                    count += more;
                    next += took;
                }
            }
            // "A second timer" is one more.
            let another = at(i) == "a" && at(next) == "second" && at(next + 1) == "timer";
            if let Some(each) = unit(at(next)).filter(|_| !another) {
                next += 1;
                // "an hour and a half"
                if let Some((more, took)) = half(next) {
                    count += more;
                    next += took;
                }
                all = Some(all.unwrap_or(0.0) + count * each);
                // "1 hour 20" and "an hour and fifteen" leave out "minutes".
                // It counts only after hours, and only when no unit follows.
                let skip = usize::from(at(next) == "and");
                let bare = number(at(next + skip)).filter(|n| *n >= 2.0);
                if let Some(minutes) =
                    bare.filter(|_| each >= 3600.0 && unit(at(next + skip + 1)).is_none())
                {
                    all = all.map(|all| all + minutes * each / 60.0);
                    next += skip + 1;
                }
                if at(next) == "and" && (number(at(next + 1)).is_some()) {
                    next += 1;
                }
                i = next;
                continue;
            }
        }
        if let Some(seconds) = joined(at(i)) {
            all = Some(all.unwrap_or(0.0) + seconds);
        } else {
            rest.push(at(i).to_string());
        }
        i += 1;
    }
    #[allow(clippy::cast_possible_truncation)]
    let all = all.map(|s| s.round() as i64);
    (all.filter(|s| (1..=30 * 86_400).contains(s)), rest)
}

// ============================================================================
// Understanding What Is Said
// ============================================================================

/// Words around a request that name nothing.
const AROUND: &[&str] = &[
    "a",
    "an",
    "the",
    "my",
    "me",
    "please",
    "can",
    "could",
    "you",
    "would",
    "will",
    "i",
    "i'd",
    "like",
    "want",
    "need",
    "to",
    "for",
    "of",
    "on",
    "in",
    "with",
    "and",
    "set",
    "start",
    "make",
    "give",
    "create",
    "put",
    "run",
    "begin",
    "new",
    "another",
    "called",
    "named",
    "that",
    "it",
    "is",
    "at",
    "from",
    "up",
    "timer",
    "timers",
    "countdown",
    "count",
    "down",
    "kitchen",
    "egg",
    "just",
    "quick",
    "one",
    "second",
    "paco",
    "hey",
    "ok",
    "okay",
    "now",
    "do",
    "go",
    "length",
    "let's",
    "lets",
    "clock",
    "time",
    "going",
    "add",
    "by",
    "off",
    "take",
    "left",
    "still",
    "stop",
    "cancel",
    "pause",
    "resume",
    "restart",
    "reset",
    "how",
    "much",
    "long",
    "what's",
    "what",
    "there",
    "remaining",
    "more",
    "less",
    "until",
    "till",
    "done",
    "over",
    "some",
    "delete",
    "remove",
    "end",
    "kill",
    "turn",
    "dismiss",
    "clear",
    "get",
    "rid",
    "hold",
    "continue",
    "unpause",
    "again",
    "same",
    "extend",
    "shorten",
    "are",
    "does",
    "have",
    "has",
    "show",
    "when",
    "which",
    "which's",
    "goes",
    "ring",
    "rings",
    "stopwatch",
    "stopwatches",
    "watch",
    "minute",
    "minutes",
    "running",
    "wait",
    "back",
    "this",
    "i've",
    "got",
    "please",
];

/// More words that name nothing, for a sentence that says the timer's name but
/// not the word "timer".
const MORE_AROUND: &[&str] = &[
    "how's", "hows", "doing", "coming", "along", "longer", "shorter", "extra", "keep", "let",
    "many", "needs", "gets", "get", "ready", "finished", "freeze", "forget", "never", "mind",
    "all", "should", "be", "getting", "look", "looking", "far", "knock", "shave",
];

/// Returns the name for a timer in the words that are left after the length. It
/// is empty when there is none, and None when the words hold another request or
/// are too many for a name.
fn name_in(rest: &[String]) -> Option<String> {
    // "25 min timer, call it break": they say what its name is.
    let calls = |two: &[String]| {
        matches!(two[0].as_str(), "call" | "name")
            && matches!(two[1].as_str(), "it" | "this" | "that")
    };
    if let Some(at) = rest.windows(2).position(calls) {
        let name: Vec<&str> = rest[at + 2..].iter().map(String::as_str).collect();
        if (1..=4).contains(&name.len()) {
            return Some(name.join(" "));
        }
    }
    let mut words: Vec<&str> = rest.iter().map(String::as_str).collect();
    while words.first().is_some_and(|w| AROUND.contains(w)) {
        words.remove(0);
    }
    while words.last().is_some_and(|w| AROUND.contains(w)) {
        words.pop();
    }
    // "eggs timer that I" and "pasta timer for" leave holes.
    let words: Vec<&str> = words
        .into_iter()
        .filter(|w| !["timer", "timers", "set", "start", "for", "a", "the", "my"].contains(w))
        .collect();
    // Another request, after "and".
    let more = [
        "open", "play", "turn", "show", "then", "tell", "close", "search", "find", "launch", "say",
        "not", "too", "loud",
    ];
    (words.len() <= 4 && !words.iter().any(|w| more.contains(w))).then(|| words.join(" "))
}

/// Reads a wish about timers, or returns None when the sentence is about
/// something else.
///
/// `there` holds what runs or rings now. `talked` is true when the last thing
/// said was about that, so that "pause it" is clear.
///
/// The order of the checks matters. What rings comes first, because then short
/// words like "ok" are about that. Questions come before orders, and starting a
/// new one comes last.
pub(super) fn understand(text: &str, there: &[Timer], talked: bool) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<String> = low
        .replace("stop watch", "stopwatch")
        .replace("count down", "countdown")
        .replace("counting down", "countdown")
        .replace("get me up", "wake me")
        .replace("time me", "start the stopwatch")
        .split(|c: char| c.is_whitespace() || c == '-')
        .map(|w| {
            w.trim_matches(|c: char| ",.!?\"'()".contains(c))
                .to_string()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let word = |i: usize| words.get(i).map_or("", String::as_str);
    // "What is an egg timer?"
    let what_is = match (word(0), word(1)) {
        ("what", "is" | "are") => ["a", "an"].contains(&word(2)) || word(1) == "are",
        ("what's" | "whats", "a" | "an") => true,
        _ => false,
    };
    if words.is_empty() || words.len() > 16 || what_is && !has(&["left", "running", "on"]) {
        return None;
    }
    // About a program or a piece of code, and not a kitchen.
    if has(&[
        "app",
        "script",
        "code",
        "function",
        "systemd",
        "service",
        "python",
        "cron",
        "bash",
        "program",
        "write",
        "javascript",
        "remind",
        "calendar",
        "shortcut",
    ]) {
        return None;
    }
    let alarm = has(&["alarm", "alarms"]);
    let wakes = has(&["wake", "woken", "waking"]);
    if alarm || wakes {
        if let Some(wish) = about_alarms(&words, there, wakes) {
            return Some(wish);
        }
    }
    let stopwatch = has(&["stopwatch", "stopwatches"]);
    let named = has(&["timer", "timers", "countdown", "ticking"]) || stopwatch;
    let rings = there.iter().any(|t| t.state == State::Rings);
    let (length, rest) = length_in(&words);
    // "Put 12 minutes on the clock"
    let named = named || length.is_some() && has(&["clock"]) && has(&["put", "set", "start"]);
    // A timer whose whole name was said. That is enough to know what the
    // sentence is about, also without the word "timer".
    let one_there = there.iter().find(|t| {
        !t.name.is_empty()
            && t.name
                .split(' ')
                .all(|part| rest.iter().any(|w| schedule::same(w, part)))
    });
    let asks = [
        "how", "what", "what's", "which", "when", "is", "are", "show", "list", "any", "do",
    ];
    let asks = words.first().is_some_and(|w| asks.contains(&w.as_str()));
    // "How fast am I? Start a stopwatch"
    let asks = asks && !(stopwatch && has(&["start"]));
    let about_time = named || one_there.is_some() || talked || rings;

    let short = words.len() <= 4;
    if rings && short {
        let enough = [
            "stop", "coming", "hear", "know", "yes", "yep", "alright", "quiet", "enough", "ok",
            "okay", "off", "thanks", "thank", "shush", "silence", "dismiss", "shut", "heard",
            "got", "done", "mute", "hush",
        ];
        if has(&["snooze", "later"]) {
            return Some(Wish::Add(Which::It, length.unwrap_or(5 * 60)));
        }
        if has(&enough) && length.is_none() && !asks {
            return Some(Wish::Stop(match has(&["all", "everything"]) {
                true => Which::All,
                false => Which::It,
            }));
        }
    }
    if let Some(length) = length.filter(|_| rings && short || rings && has(&["again"])) {
        return Some(Wish::Add(Which::It, length));
    }
    if rings && has(&["snooze"]) {
        return Some(Wish::Add(Which::It, length.unwrap_or(5 * 60)));
    }
    // "How much time is left?" needs no other word when something runs.
    let left = has(&["left", "remaining", "remains"]) && has(&["how", "time", "what's", "much"]);
    // "Delete the pasta recipe" isn't about the pasta that cooks.
    let only_by_name = !named && !talked && !rings;
    if let Some(one) = one_there.filter(|_| only_by_name) {
        let known = |w: &String| {
            AROUND.contains(&w.as_str())
                || MORE_AROUND.contains(&w.as_str())
                || one.name.split(' ').any(|part| schedule::same(w, part))
        };
        if !rest.iter().all(known) {
            return None;
        }
    }
    // "How much battery is left?" is about the battery.
    let only_time = rest.iter().all(|w| AROUND.contains(&w.as_str()));
    if !about_time && !(left && !there.is_empty() && only_time) {
        return None;
    }

    let after_word = |word: &str| {
        let at = words.iter().position(|w| w == word)?;
        words.get(at + 1)?.parse::<i64>().ok()
    };
    // Finds which one is meant: all, a number, a name, a length, a kind, and
    // else simply "it".
    let which = |length: Option<i64>| {
        if has(&["all", "every", "both"]) || has(&["timers", "stopwatches"]) && !asks {
            return Which::All;
        }
        let number = after_word("timer").or_else(|| after_word("stopwatch"));
        if let Some(id) = number.filter(|id| there.iter().any(|t| t.id == *id)) {
            return Which::Number(id);
        }
        if let Some(one) = one_there {
            return Which::Named(one.name.clone());
        }
        match length {
            Some(length) if named && there.iter().any(|t| t.length_ms == length * 1000) => {
                Which::Length(length)
            }
            _ if stopwatch => Which::Kind(Kind::Stopwatch),
            // "The bread timer" is not the one for the pasta.
            _ => match name_in(&rest).filter(|name| named && !name.is_empty()) {
                Some(name) => Which::Named(name),
                None => Which::It,
            },
        }
    };

    let asks = asks || words[0] == "how's" || words[0] == "hows";
    if asks || left {
        // "How do I set a timer" is a question about how.
        let how_to = has(&["set", "make", "use", "work"]);
        // "What's a timer relay?" is about something else.
        let other = one_there.is_none()
            && !name_in(&rest).is_some_and(|name| name.is_empty() || !there.is_empty());
        return (!how_to
            && !other
            && (named || left || one_there.is_some() || talked && has(&["long"])))
        .then(|| Wish::Left(which(length)));
    }
    let more = has(&["add", "more", "extend", "longer", "extra", "plus"])
        || one_there.is_some() && has(&["another", "give"]);
    let less = has(&["less", "shorter", "shorten", "subtract", "minus"])
        || has(&["take", "remove", "knock"]) && has(&["off", "from"]);
    if let Some(length) = length.filter(|_| (more || less) && !there.is_empty()) {
        return Some(Wish::Add(which(None), if less { -length } else { length }));
    }
    let known = !there.is_empty();
    let runs_on = [
        "go on",
        "run on",
        "keep going",
        "keep running",
        "carry on",
        "start it again",
    ];
    if has(&["unpause", "resume", "continue"]) || runs_on.iter().any(|w| low.contains(w)) {
        return known.then(|| Wish::GoOn(which(length)));
    }
    if has(&["pause", "hold", "freeze"]) {
        return known.then(|| Wish::Pause(which(length)));
    }
    if has(&["restart", "reset"]) || has(&["again", "over"]) && has(&["start", "same", "set"]) {
        return Some(Wish::Again(which(length)));
    }
    let ends = has(&[
        "stop", "cancel", "delete", "remove", "end", "kill", "dismiss", "clear", "forget", "scrap",
        "drop", "abort", "quit",
    ]) || has(&["don't", "dont", "no", "not"])
        && has(&["need", "want", "longer", "anymore"])
        || has(&["turn", "switch", "shut"]) && has(&["off"])
        || has(&["rid", "undo", "nevermind"])
        || low.starts_with("never mind");
    if ends {
        return (known || named).then(|| Wish::Stop(which(length)));
    }
    if !named {
        return None;
    }
    if stopwatch {
        let name = name_in(&rest)?;
        return length.is_none().then_some(Wish::Start {
            kind: Kind::Stopwatch,
            length: None,
            name,
        });
    }
    // "Start a timer", and not "the timer is too loud".
    let starts = length.is_some()
        || has(&[
            "set", "start", "need", "want", "new", "make", "another", "begin", "give",
        ])
        || words.len() == 1;
    let name = name_in(&rest)?;
    let clear = length.is_some() || name.split(' ').count() <= 2;
    (starts && clear && !has(&["at"])).then_some(Wish::Start {
        kind: Kind::Timer,
        length,
        name,
    })
}

/// Reads a wish about alarms: "set an alarm for 6:30 every weekday", "wake me
/// at 7". Returns None when nothing is to be done.
///
/// `wakes` is true when it was said with "wake". `there` holds what runs or
/// rings now, because "turn off the alarm" means the one that rings.
fn about_alarms(words: &[String], there: &[Timer], wakes: bool) -> Option<Wish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let first = words.first()?.as_str();
    let rings = there.iter().any(|t| t.state == State::Rings);
    let what = |words: &[String]| {
        let small = ["alarm", "alarms", "that", "all", "of", "off", "turn"];
        let name = name_in(words).unwrap_or_default();
        let kept: Vec<&str> = name.split(' ').filter(|w| !small.contains(w)).collect();
        kept.join(" ")
    };
    if [
        "what", "what's", "which", "show", "list", "when", "is", "are", "do", "any", "how",
    ]
    .contains(&first)
    {
        let how_to = first == "how" || has(&["mean", "means"]);
        return (!how_to && !wakes).then_some(Wish::ShowAlarms);
    }
    if has(&["snooze"]) && rings {
        let (length, _) = length_in(words);
        return Some(Wish::Add(Which::It, length.unwrap_or(9 * 60)));
    }
    let gone = has(&[
        "stop", "cancel", "delete", "remove", "clear", "dismiss", "kill",
    ]) || has(&["turn", "switch", "shut"]) && has(&["off"])
        || has(&["don't", "dont"]);
    if gone {
        return Some(match rings {
            true => Wish::Stop(Which::It),
            false => Wish::CancelAlarms(what(words)),
        });
    }
    // "Wake me in 20 minutes" is a timer with that sound.
    let (length, rest) = length_in(words);
    if let Some(length) = length.filter(|_| has(&["in", "after"]) && !has(&["at"])) {
        let name = what(&rest);
        let name = name.replace("wake", "").trim().to_string();
        return Some(Wish::Start {
            kind: Kind::Timer,
            length: Some(length),
            name,
        });
    }
    let around = [
        "set", "an", "a", "the", "my", "alarm", "wake", "me", "up", "please", "can", "could",
        "you", "i", "need", "to", "be", "want", "woken", "make", "new", "add", "create", "i'd",
        "like", "get", "for", "at", "waking",
    ];
    // schedule.rs reads the time, and wants an "at" in front of it. So the
    // words around it go, and each time gets one.
    let mut plain: Vec<String> = Vec::new();
    let said = schedule::with_digits(&words.join(" "));
    let words: Vec<String> = said.split(' ').map(str::to_string).collect();
    for word in words.iter().filter(|w| !around.contains(&w.as_str())) {
        let time = word.starts_with(|c: char| c.is_ascii_digit())
            || ["noon", "midnight"].contains(&word.as_str());
        if time {
            plain.push("at".into());
        }
        plain.push(word.clone());
    }
    // "My alarm clock is ugly" sets nothing.
    let sets = wakes
        || first.starts_with("alarm")
        || has(&[
            "set", "put", "need", "want", "new", "make", "create", "add", "get", "give",
        ]);
    if !sets {
        return None;
    }
    let draft = schedule::alarm(&plain.join(" "), wakes)?;
    Some(Wish::Alarm(draft))
}

// ============================================================================
// Public API
// ============================================================================

/// Returns a length in words: "1 hour 5 minutes", "4 minutes 32 seconds". It is
/// rounded to whole seconds.
pub(super) fn in_words(length: Duration) -> String {
    let all = (length.num_milliseconds() + 500) / 1000;
    let (days, hours, minutes, seconds) = (all / 86_400, all / 3600 % 24, all / 60 % 60, all % 60);
    let mut said = Vec::new();
    if days > 0 {
        said.push(t!("timer.days", count = days));
    }
    if hours > 0 {
        said.push(t!("timer.hours", count = hours));
    }
    if minutes > 0 {
        said.push(t!("timer.minutes", count = minutes));
    }
    // Nobody needs the seconds of an hour.
    if all < 60 || seconds > 0 && all < 3600 {
        said.push(t!("timer.seconds", count = seconds));
    }
    said.join(" ")
}

/// Returns what a timer is called in a sentence: "the pasta timer", "your
/// timer", "the stopwatch".
pub(super) fn called(timer: &Timer) -> String {
    match (timer.kind, timer.name.as_str()) {
        (Kind::Timer, "") => t!("timer.your_timer").to_string(),
        (Kind::Timer, name) => t!("timer.the_named_timer", name = name),
        (Kind::Alarm, "") => t!("timer.your_alarm").to_string(),
        (Kind::Alarm, name) => t!("timer.the_named_alarm", name = name),
        (Kind::Stopwatch, "") => t!("timer.the_stopwatch").to_string(),
        (Kind::Stopwatch, name) => t!("timer.the_named_stopwatch", name = name),
    }
}

/// Returns the length in a text that holds nothing else, in seconds: "10
/// minutes", "in half an hour". None when there is anything else in it.
pub(super) fn only_a_length(text: &str) -> Option<i64> {
    let low = text.to_lowercase();
    let words = low.split_whitespace();
    let words = words.map(|word| word.trim_matches([',', '.', '!']).to_string());
    let words: Vec<String> = words.filter(|word| !word.is_empty()).collect();
    let (length, rest) = length_in(&words);
    let around = ["in", "for", "from", "now"];
    let alone = rest.iter().all(|word| around.contains(&word.as_str()));
    length.filter(|_| alone)
}

/// Returns what kind of timer it is, for the line under an answer: "Timer for
/// pasta", "Stopwatch".
pub(super) fn kind_in_words(timer: &Timer) -> String {
    match (timer.kind, timer.name.as_str()) {
        (Kind::Stopwatch, _) => t!("folders.stopwatch").to_string(),
        (Kind::Alarm, _) => t!("folders.alarm").to_string(),
        (Kind::Timer, "") => t!("folders.timer").to_string(),
        (Kind::Timer, name) => t!("folders.timer_for", name = name),
    }
}

/// Returns how long it is set for. A stopwatch has no length, and runs.
pub(super) fn length_in_words(timer: &Timer) -> String {
    match timer.kind {
        Kind::Timer => in_words(Duration::milliseconds(timer.length_ms)),
        Kind::Stopwatch | Kind::Alarm => t!("folders.it_runs").to_string(),
    }
}

/// Returns what was just set: "pasta, 10 minutes", "stopwatch".
pub(super) fn as_it_was_set(timer: &Timer) -> String {
    match (timer.kind, timer.name.as_str()) {
        (Kind::Timer, "") => length_in_words(timer),
        (Kind::Timer, name) => [name, &length_in_words(timer)].join(", "),
        _ => kind_in_words(timer).to_lowercase(),
    }
}

/// Returns how it stands now, for a list: "pasta, 4 minutes left", "stopwatch,
/// 2 minutes".
pub(super) fn in_the_list(timer: &Timer, now: DateTime<Local>) -> String {
    let shown = in_words(timer.shows(now));
    let name = match (timer.kind, timer.name.as_str()) {
        (Kind::Timer, name) => name.to_string(),
        _ => kind_in_words(timer).to_lowercase(),
    };
    let stands = match (timer.kind, timer.state) {
        (_, State::Rings) => t!("folders.ringing").to_string(),
        (Kind::Stopwatch, State::Paused) => [&shown, t!("folders.paused")].join(", "),
        (Kind::Stopwatch, _) => shown,
        (_, State::Paused) => {
            let left = t!("folders.time_left", length = shown);
            [left.as_str(), t!("folders.paused")].join(", ")
        }
        _ => t!("folders.time_left", length = shown),
    };
    match name.is_empty() {
        true => stands,
        false => [name, stands].join(", "),
    }
}

/// Returns the text of the message on the desktop when a timer or an alarm
/// rings.
pub fn says_it_is_over(timer: &Timer) -> String {
    let after = in_words(Duration::milliseconds(timer.length_ms));
    match (timer.kind, timer.name.as_str()) {
        (Kind::Alarm, "") => t!("timer.its_time").to_string(),
        (Kind::Alarm, name) => t!("timer.its_time_for", name = name),
        (_, "") => t!("timer.is_over", length = after),
        (_, name) => t!("timer.is_over_named", name = name, length = after),
    }
}

/// Returns the text of the message about one that rang while nobody could hear
/// it. `counts_to_24` says how the user reads the clock.
pub fn says_it_was_missed(timer: &Timer, counts_to_24: bool) -> String {
    let at = timer.ends().unwrap_or_else(Local::now);
    let at = at.format(if counts_to_24 { "%H:%M" } else { "%-I:%M %p" });
    let start = called(timer);
    // The name of the timer stands in front, so its first letter has to be big.
    let mut letters = start.chars();
    let start: String = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    t!("timer.was_missed", timer = start, at = at)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns the timers for the part of the program that makes them ring. It
    /// is a second handle on the same list, and no copy of it.
    pub fn kept_timers(&self) -> Timers {
        self.parts.timers.clone()
    }

    /// Reads a wish about timers with what is there now in mind. "Pause it"
    /// counts for one message after the last one about timers.
    pub(super) fn timer_wish(&self, text: &str) -> Option<Wish> {
        let there = self.parts.timers.all();
        let talked = self
            .about_timers
            .is_some_and(|at| self.asked_so_far - at <= 1);
        understand(text, &there, talked)
    }

    /// Returns the timers that are meant, or the sentence that says that there
    /// is none.
    ///
    /// With "it" and several timers, the one that rings or the last one spoken
    /// of is returned. When neither is there, all of them come back and the
    /// caller has to ask.
    fn the_one(&self, which: &Which) -> Result<Vec<Timer>, String> {
        let all = self.parts.timers.all();
        let fits = |t: &Timer| match which {
            Which::It | Which::All => true,
            Which::Number(id) => t.id == *id,
            Which::Named(name) => {
                !t.name.is_empty()
                    && t.name
                        .split(' ')
                        .any(|a| name.split(' ').any(|b| schedule::same(a, b)))
            }
            Which::Length(length) => t.length_ms == length * 1000,
            Which::Kind(kind) => t.kind == *kind,
        };
        let mut found: Vec<Timer> = all.iter().filter(|t| fits(t)).cloned().collect();
        if found.is_empty() {
            return Err(match (all.is_empty(), which) {
                (true, Which::Kind(Kind::Stopwatch)) => t!("timer.no_stopwatch").to_string(),
                (true, _) => t!("timer.none_runs").to_string(),
                (false, Which::Named(name)) => t!("timer.none_for", name = name),
                (false, _) => t!("timer.not_that_one").to_string(),
            });
        }
        if *which == Which::It && found.len() > 1 {
            // What rings is what anyone means, and then the last one spoken of.
            if let Some(ringing) = found.iter().position(|t| t.state == State::Rings) {
                return Ok(vec![found.swap_remove(ringing)]);
            }
            if let Some(last) = found.iter().position(|t| Some(t.id) == self.last_timer) {
                return Ok(vec![found.swap_remove(last)]);
            }
        }
        Ok(found)
    }

    /// Asks which one is meant, because several fit and only one can be. Each
    /// button says `doing` with the number of a timer: "pause timer 3".
    fn which_timer(&self, all: &[Timer], doing: &str) -> Reply {
        let ask = Reply::ask_back(t!("timer.which_one"));
        all.iter().fold(ask, |ask, timer| {
            let label = match timer.name.is_empty() {
                true => in_words(Duration::milliseconds(timer.length_ms)),
                false => timer.name.clone(),
            };
            ask.choice(label, [doing, " timer ", &timer.id.to_string()].concat())
        })
    }

    /// Does what `wish` says, and returns the reply. It also notes that timers
    /// were spoken of just now.
    pub(super) fn timers(&mut self, session: &mut Session, wish: Wish) -> Reply {
        self.about_timers = Some(self.asked_so_far);
        let now = Local::now();
        match wish {
            Wish::Start { kind, length, name } => self.start_timer(kind, length, &name),
            Wish::Alarm(draft) => self.schedule(session, draft),
            Wish::ShowAlarms => self.show_alarms(),
            Wish::CancelAlarms(name) => self.cancel_alarms(&name),
            Wish::Left(which) => self.what_is_left(&which, now),
            Wish::Pause(which) => self.change_timer(&which, "pause", |t| t.pause(now), now),
            Wish::GoOn(which) => self.change_timer(&which, "continue", |t| t.go_on(now), now),
            Wish::Add(which, seconds) => {
                let doing = match seconds < 0 {
                    true => format!("take {} seconds off", -seconds),
                    false => format!("add {seconds} seconds to"),
                };
                let more = Duration::seconds(seconds);
                self.change_timer(&which, &doing, |t| t.add(more, now), now)
            }
            Wish::Again(which) => match self.the_one(&which) {
                // Nothing runs, so "again" means the one that was over last.
                Err(_) => match self.parts.timers.last_over() {
                    Some(last) => {
                        let length = (last.length_ms > 0).then_some(last.length_ms / 1000);
                        self.start_timer(last.kind, length, &last.name)
                    }
                    None => Reply::say(t!("timer.none_runs")),
                },
                Ok(_) => self.change_timer(&which, "restart", |t| t.over_again(now), now),
            },
            Wish::Stop(which) => self.stop_timer(&which, now),
        }
    }

    /// Starts a timer or a stopwatch, with buttons for what is often said next.
    /// Without a length for a timer it asks how long.
    pub(super) fn start_timer(&mut self, kind: Kind, length: Option<i64>, name: &str) -> Reply {
        if kind == Kind::Timer && length.is_none() {
            let of = |minutes: i64| match name {
                "" => format!("set a timer for {minutes} minutes"),
                name => format!("set a {name} timer for {minutes} minutes"),
            };
            return [5, 10, 30]
                .into_iter()
                .fold(Reply::ask_back(t!("timer.how_long")), |ask, minutes| {
                    ask.choice(in_words(Duration::minutes(minutes)), of(minutes))
                });
        }
        let timer = Timer::new(kind, name, Duration::seconds(length.unwrap_or(0)));
        let timer = match self.parts.timers.start(timer, !self.is_private()) {
            Ok(timer) => timer,
            Err(e) => return Reply::sorry(t!("timer.i_couldnt_start_it", e = e)),
        };
        self.last_timer = Some(timer.id);
        self.made = Some(super::meant::Made::Timer(timer.id));
        let id = timer.id;
        let says = match (kind, name) {
            (Kind::Stopwatch, _) => t!("timer.the_stopwatch_runs").to_string(),
            (_, "") => t!(
                "timer.is_set",
                length = in_words(Duration::milliseconds(timer.length_ms))
            ),
            (_, name) => t!(
                "timer.is_set_named",
                name = name,
                length = in_words(Duration::milliseconds(timer.length_ms))
            ),
        };
        let reply = Reply::say(says).choice(t!("timer.pause"), format!("pause timer {id}"));
        match kind {
            Kind::Stopwatch => reply,
            _ => reply.choice(
                t!("timer.one_more_minute"),
                format!("add 1 minute to timer {id}"),
            ),
        }
        .choice(t!("timer.stop"), format!("stop timer {id}"))
    }

    /// Does `change` to each timer that is meant, and says how they stand after
    /// it. `doing` is the same in words, for the buttons when it has to ask
    /// which one.
    fn change_timer(
        &mut self,
        which: &Which,
        doing: &str,
        change: impl Fn(&mut Timer),
        now: DateTime<Local>,
    ) -> Reply {
        let found = match self.the_one(which) {
            Ok(found) => found,
            Err(says) => return Reply::say(says),
        };
        if found.len() > 1 && *which != Which::All {
            return self.which_timer(&found, doing);
        }
        let mut says = Vec::new();
        for one in found {
            let Some(timer) = self.parts.timers.change(one.id, &change) else {
                return Reply::sorry(t!("timer.i_couldnt_change_it"));
            };
            self.last_timer = Some(timer.id);
            says.push(standing(&timer, now));
        }
        Reply::say(says.join(" "))
    }

    /// Stops what is meant. For a stopwatch the reply says how long it ran.
    pub(super) fn stop_timer(&mut self, which: &Which, now: DateTime<Local>) -> Reply {
        let found = match self.the_one(which) {
            Ok(found) => found,
            Err(says) => return Reply::say(says),
        };
        if found.len() > 1 && *which != Which::All {
            return self.which_timer(&found, "stop");
        }
        let many = found.len();
        let mut says = String::new();
        for timer in &found {
            self.parts.timers.stop(timer.id);
            says = match (timer.kind, timer.state) {
                (Kind::Stopwatch, _) => {
                    t!("timer.it_ran", length = in_words(timer.shows(now)))
                }
                (_, State::Rings) => t!("timer.quiet_now").to_string(),
                _ => t!("timer.is_stopped", timer = called(timer)),
            };
        }
        match many {
            1 => Reply::say(says),
            _ => Reply::say(t!("timer.all_stopped", count = many)),
        }
    }

    /// Says how the timers that are meant stand. A single one becomes the one
    /// that "it" means.
    fn what_is_left(&mut self, which: &Which, now: DateTime<Local>) -> Reply {
        match self.the_one(which) {
            Ok(found) => {
                if let [one] = found.as_slice() {
                    self.last_timer = Some(one.id);
                }
                let says: Vec<String> = found.iter().map(|t| standing(t, now)).collect();
                Reply::say(says.join("\n"))
            }
            Err(says) => Reply::say(says),
        }
    }

    /// Lists the alarms, with a button to cancel each of the first six.
    fn show_alarms(&self) -> Reply {
        let all = self.alarms();
        if all.is_empty() {
            return Reply::say(t!("timer.no_alarms"));
        }
        let lines: Vec<String> = all.iter().map(schedule::in_words).collect();
        all.iter()
            .take(6)
            .fold(Reply::say(lines.join("\n")), |reply, todo| {
                let what = match (todo.text.as_str(), todo.due) {
                    ("", Some(due)) => due.format(&said_at::by_the_clock("%-I:%M %p")).to_string(),
                    (text, _) => text.to_string(),
                };
                reply.choice(
                    t!("schedule.cancel", what = what),
                    format!("cancel plan {}", todo.id),
                )
            })
    }

    /// Cancels the alarm whose words hold `name`. When several fit, it lists
    /// the alarms and cancels none.
    fn cancel_alarms(&mut self, name: &str) -> Reply {
        let mut all = self.alarms();
        if !name.is_empty() {
            all.retain(|todo| schedule::in_words(todo).to_lowercase().contains(name));
        }
        match all.as_slice() {
            [] => Reply::say(t!("timer.no_alarms")),
            [one] => self.cancel_plans(&schedule::Which::Number(one.id)),
            _ => self.show_alarms(),
        }
    }
}

/// Returns a sentence about how one is doing right now: what is left, how long
/// it ran, or that it is paused or over.
fn standing(timer: &Timer, now: DateTime<Local>) -> String {
    let shown = in_words(timer.shows(now));
    let named = match timer.name.is_empty() {
        true => String::new(),
        false => t!("timer.for_name", name = timer.name),
    };
    match (timer.kind, timer.state) {
        (Kind::Stopwatch, State::Paused) => t!("timer.stopwatch_paused", shown = shown),
        (Kind::Stopwatch, _) => t!("timer.stopwatch_runs", shown = shown),
        (_, State::Rings) => says_it_is_over(timer),
        (_, State::Paused) => t!("timer.paused_with", shown = shown, named = named),
        _ => t!("timer.left", shown = shown, named = named),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the seconds that `length_in` reads in a text.
    fn seconds(text: &str) -> Option<i64> {
        let words: Vec<String> = text.split(' ').map(str::to_string).collect();
        length_in(&words).0
    }

    /// Lengths in digits, in letters and in short forms give the right number
    /// of seconds.
    #[test]
    fn lengths_the_way_people_say_them() {
        for (text, length) in [
            ("5 minutes", 300),
            ("five minutes", 300),
            ("an hour and a half", 5400),
            ("half an hour", 1800),
            ("a quarter of an hour", 900),
            ("two and a half minutes", 150),
            ("1 hour and 20 minutes", 4800),
            ("1 hour 20", 4800),
            ("1h30", 5400),
            ("1h30m", 5400),
            ("90s", 90),
            ("5:30", 330),
            ("twenty five minutes", 1500),
            ("a couple of minutes", 120),
            ("1.5 hours", 5400),
            ("a minute 30 seconds", 90),
        ] {
            assert_eq!(seconds(text), Some(length), "{text}");
        }
        assert_eq!(seconds("the pasta"), None);
    }

    /// Returns the wish that starts a timer like this.
    fn start(length: Option<i64>, name: &str) -> Option<Wish> {
        Some(Wish::Start {
            kind: Kind::Timer,
            length,
            name: name.to_string(),
        })
    }

    /// A timer is started with and without a length or a name. Sentences about
    /// apps, code or meetings start none.
    #[test]
    fn a_timer_is_started_with_or_without_a_name() {
        for (text, wish) in [
            ("set a timer for 5 minutes", start(Some(300), "")),
            ("timer 10 min", start(Some(600), "")),
            ("set a pasta timer for 8 minutes", start(Some(480), "pasta")),
            (
                "set a timer for 8 minutes for the pasta",
                start(Some(480), "pasta"),
            ),
            (
                "start a 20-minute timer called green tea",
                start(Some(1200), "green tea"),
            ),
            ("count down from 3 minutes", start(Some(180), "")),
            ("I need a timer", start(None, "")),
            ("set a timer", start(None, "")),
            ("wake me in 20 minutes", start(Some(1200), "")),
            ("open the timer app", None),
            ("write a timer in python", None),
            ("how do I set a timer?", None),
            ("remind me in 5 minutes to call", None),
            ("the meeting takes 5 minutes", None),
        ] {
            assert_eq!(understand(text, &[], false), wish, "{text}");
        }
    }

    /// With a timer there, short sentences are about it. How short depends on
    /// whether it was spoken of or rings.
    #[test]
    fn what_runs_is_spoken_of_in_short() {
        let mut pasta = Timer::new(Kind::Timer, "pasta", Duration::minutes(8));
        pasta.id = 3;
        let there = [pasta.clone()];
        let pasta_named = || Which::Named("pasta".into());
        for (text, wish) in [
            ("how much time is left?", Some(Wish::Left(Which::It))),
            ("how long for the pasta", Some(Wish::Left(pasta_named()))),
            ("pause the timer", Some(Wish::Pause(Which::It))),
            ("pause timer 3", Some(Wish::Pause(Which::Number(3)))),
            (
                "add 2 minutes to the pasta",
                Some(Wish::Add(pasta_named(), 120)),
            ),
            (
                "take a minute off the pasta timer",
                Some(Wish::Add(pasta_named(), -60)),
            ),
            ("stop the timer", Some(Wish::Stop(Which::It))),
            ("cancel all timers", Some(Wish::Stop(Which::All))),
            ("stop", None),
            ("open firefox", None),
            ("make some space", None),
        ] {
            assert_eq!(understand(text, &there, false), wish, "{text}");
        }
        for (text, wish) in [
            ("pause it", Some(Wish::Pause(Which::It))),
            ("two more minutes", Some(Wish::Add(Which::It, 120))),
            ("resume", Some(Wish::GoOn(Which::It))),
            ("never mind", Some(Wish::Stop(Which::It))),
            ("undo that", Some(Wish::Stop(Which::It))),
        ] {
            assert_eq!(understand(text, &there, true), wish, "{text}");
        }
        pasta.state = State::Rings;
        for (text, wish) in [
            ("stop", Some(Wish::Stop(Which::It))),
            ("ok thanks", Some(Wish::Stop(Which::It))),
            ("5 more minutes", Some(Wish::Add(Which::It, 300))),
            ("snooze", Some(Wish::Add(Which::It, 300))),
            ("stop all timers", Some(Wish::Stop(Which::All))),
        ] {
            assert_eq!(
                understand(text, std::slice::from_ref(&pasta), false),
                wish,
                "{text}"
            );
        }
    }

    /// A time of day makes an alarm. One that leaves open which half of the
    /// day, or has no time, says what is missing.
    #[test]
    fn an_alarm_is_for_a_time_of_day() {
        let draft = |text: &str| match understand(text, &[], false) {
            Some(Wish::Alarm(draft)) => draft,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(draft("wake me at 7").unclear, None);
        assert_eq!(draft("wake me up at 6:30 tomorrow").unclear, None);
        assert_eq!(draft("set an alarm for 9 pm").unclear, None);
        assert_eq!(
            draft("set an alarm for 7").unclear,
            Some(schedule::Unclear::HalfOfDay)
        );
        assert_eq!(
            draft("set an alarm").unclear,
            Some(schedule::Unclear::NoTime)
        );
        assert_eq!(
            draft("alarm for the gym at 6:15 am every weekday").request,
            "gym"
        );
        assert_eq!(
            understand("what alarms do I have", &[], false),
            Some(Wish::ShowAlarms)
        );
    }

    /// Returns a wish in the short form that the tables of sentences use.
    fn in_short(wish: Option<Wish>) -> String {
        match wish {
            None => "none".to_string(),
            Some(Wish::Start {
                kind: Kind::Stopwatch,
                ..
            }) => "watch".to_string(),
            Some(Wish::Start { length, name, .. }) => {
                let said = format!("start {} {name}", length.unwrap_or(0));
                said.trim().to_string()
            }
            Some(Wish::Pause(_)) => "pause".to_string(),
            Some(Wish::GoOn(_)) => "goon".to_string(),
            Some(Wish::Stop(_)) => "stop".to_string(),
            Some(Wish::Add(_, seconds)) => format!("add {seconds}"),
            Some(Wish::Again(_)) => "again".to_string(),
            Some(Wish::Left(_)) => "left".to_string(),
            Some(Wish::Alarm(_)) => "alarm".to_string(),
            Some(Wish::ShowAlarms | Wish::CancelAlarms(_)) => "alarms".to_string(),
        }
    }

    /// At least 95 of 100 sentences in the table are read right.
    #[test]
    fn ways_to_say_it() {
        let (many, wrong) = right_of(include_str!("../../../tests/people/timers.tsv"));
        assert!(wrong.len() * 20 <= many, "{}", wrong.join("\n"));
    }

    /// At least 80 of 100 of these are read right. They were written before the
    /// code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let (many, wrong) = right_of(include_str!("../../../tests/people/timers_unseen.tsv"));
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 5 <= many, "only {} right", many - wrong.len());
    }

    /// Reads a table with what is there ("-" nothing, "!" a ringing timer, or
    /// else a running one), a sentence, and what it should be read as. Returns
    /// how many there are, and a line for each one that is wrong.
    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut pasta = Timer::new(Kind::Timer, "pasta", Duration::minutes(8));
        let mut wrong = Vec::new();
        let all = all.lines();
        let many = all.clone().count();
        for line in all {
            let [there, text, wanted] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            pasta.state = match there {
                "!" => State::Rings,
                _ => State::Runs,
            };
            let there: &[Timer] = match there {
                "-" => &[],
                _ => std::slice::from_ref(&pasta),
            };
            let got = in_short(understand(text, there, false));
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (many, wrong)
    }

    /// Lengths are said in words, and the seconds are left out from an hour on.
    #[test]
    fn a_length_in_words() {
        for (seconds, words) in [
            (60, "1 minute"),
            (272, "4 minutes 32 seconds"),
            (3900, "1 hour 5 minutes"),
            (5, "5 seconds"),
        ] {
            assert_eq!(in_words(Duration::seconds(seconds)), words);
        }
    }
}

// END OF FILE
