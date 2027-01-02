// ============================================================================
// File: talkos-core/src/core/assistant/changed.rs
// Module: What Changed (assistant answers)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Answers "What changed on this computer since Tuesday?".
//
//   - Why causes: every change has a cause, and that is what someone wants
//     to know. The package tools, the commands that ran and TalkOS itself
//     write down what they did, so each file that is newer gets the cause
//     that fits its time.
//   - Honest about the rest: a file that fits nothing comes first and is
//     called unknown. Nobody has to find it in a long list, and nothing gets
//     a cause that is only a guess.
//   - How it fits in: `understand` reads the sentence into a Wish, the
//     assistant hands that to `what_changed`, and the facts come from the
//     record of the system (system_record), the package log (upkeep), the
//     list of commands, the log of sudo and the list of undoable changes.
//   - Limits: only English sentences are understood. The record can only
//     tell what happened after it began, and the answer says so.
// ============================================================================

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveTime, TimeDelta, TimeZone};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::engine::{Assistant, OnProgress};
use super::everyday::day_before;
use super::reply::{Progress, Reply};
use super::upkeep::{self, Act, Run};
use super::{commands, said_at};
use crate::core::day_by_day::{words, Area, Turned};
use crate::core::exec::journal::{redact, Record};
use crate::core::lang;
use crate::core::system_record::{difference, Changed};
use crate::core::text::shorten;
use crate::core::undo::Change;
use crate::t;

// ============================================================================
// Public API: The Request
// ============================================================================

/// The moment from which changes count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum From {
    At(DateTime<Local>),
    LastUpdate,
    /// Since someone was here before this.
    Away,
}

/// What the question is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum About {
    All,
    /// The files that run the system.
    Core,
    Programs,
    /// What starts by itself.
    Startup,
    /// "/etc/hosts", or only "hosts".
    File(String),
}

/// One understood question about changes: what it is about and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    pub about: About,
    pub from: From,
    /// They said since when.
    pub said_when: bool,
}

// ============================================================================
// Internal Helpers: Reading the Question
// ============================================================================

/// Asked without a time, this is how far back it goes.
const USUAL_DAYS: u64 = 7;

/// Words for something that became different.
const CHANGE: &[&str] = &[
    "changed",
    "change",
    "changes",
    "changing",
    "different",
    "differ",
    "modified",
    "modify",
    "modifications",
    "altered",
    "edited",
    "edit",
    "edits",
    "touched",
    "replaced",
    "tampered",
    "messed",
    "messing",
    "fiddled",
    "fiddling",
    "happened",
];
/// Words for something that wasn't there before.
const NEW: &[&str] = &["new", "newer", "added", "newly"];
/// Words for programs that came, went or got a newer version.
const PUT_ON: &[&str] = &[
    "installed",
    "install",
    "updated",
    "upgraded",
    "removed",
    "uninstalled",
    "added",
    "new",
    "deleted",
    "changed",
    "changes",
    "updates",
];
/// It asks, or wants to be shown.
const ASKS: &[&str] = &[
    "what",
    "whats",
    "which",
    "who",
    "when",
    "why",
    "how",
    "did",
    "has",
    "have",
    "was",
    "were",
    "is",
    "are",
    "any",
    "anything",
    "anybody",
    "anyone",
    "something",
    "somebody",
    "someone",
    "show",
    "tell",
    "list",
    "explain",
    "give",
    "go",
    "describe",
    "see",
    "find",
    "check",
    "do",
    "does",
];
/// First words that want something done instead.
const ORDERS: &[&str] = &[
    "change", "make", "set", "turn", "remind", "install", "add", "remove", "undo", "put", "open",
    "delete", "update", "upgrade", "write", "edit", "move", "copy", "replace", "schedule",
];
/// Words that say nothing about what is meant.
const FILLS: &[&str] = &[
    "a",
    "about",
    "all",
    "and",
    "been",
    "being",
    "by",
    "can",
    "could",
    "else",
    "everything",
    "for",
    "from",
    "get",
    "got",
    "gotten",
    "here",
    "i",
    "in",
    "it",
    "its",
    "just",
    "me",
    "my",
    "of",
    "ok",
    "on",
    "or",
    "out",
    "please",
    "really",
    "since",
    "so",
    "stuff",
    "that",
    "the",
    "there",
    "things",
    "this",
    "to",
    "up",
    "us",
    "we",
    "with",
    "you",
    "recently",
    "lately",
    "hey",
    "paco",
    "over",
    "through",
    "during",
    "rundown",
    "not",
    "same",
    "as",
];

/// Splits `text` into lower-case words. Punctuation around a word and
/// apostrophes inside it are removed, so "What's" becomes "whats".
fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| ",.!?;:\"()".contains(c))
                .to_lowercase()
                .replace(['\'', '’'], "")
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// Returns the first moment of `day` in local time. Where the clock skips
/// midnight, the current time is used instead.
fn start_of(day: NaiveDate) -> DateTime<Local> {
    Local
        .from_local_datetime(&day.and_time(NaiveTime::MIN))
        .earliest()
        .unwrap_or_else(Local::now)
}

/// Finds since when is meant, seen from `now`.
///
/// Returns the moment and the range of words that said so, so that the caller
/// can leave those words out of the rest. None if no time is named.
fn since(words: &[String], now: DateTime<Local>) -> Option<(From, std::ops::Range<usize>)> {
    let today = now.date_naive();
    let word = |i: usize| words.get(i).map_or("", String::as_str);
    let back = |days: u64| today.checked_sub_days(Days::new(days)).map(start_of);
    let at = |from: Option<DateTime<Local>>, words| from.map(|from| (From::At(from), words));
    // Every word is tried as the start of a time, and the first one that fits
    // wins. Within one start the longer forms are tried before the short ones.
    for i in 0..words.len() {
        // "since", "in the", "over the past", "from the last".
        let opens = [
            "since", "after", "from", "in", "over", "during", "for", "within", "of",
        ]
        .contains(&word(i));
        let mut next = i + usize::from(opens);
        while opens && ["the", "about", "around"].contains(&word(next)) {
            next += 1;
        }
        if word(next) == "last" && ["update", "updates", "upgrade"].contains(&word(next + 1)) {
            return Some((From::LastUpdate, i..next + 2));
        }
        // "the last 3 days", "past two weeks", "last few hours".
        if ["last", "past"].contains(&word(next)) {
            let few = |w: &str| ["few", "couple"].contains(&w).then_some(3);
            let of = next + 1;
            let count = commands::number(word(of)).filter(|_| word(of) != "couple");
            let count = count.or_else(|| few(word(of)));
            let unit = of + usize::from(count.is_some());
            let unit = unit + usize::from(word(unit) == "of");
            let n = i64::from(count.unwrap_or(1));
            let days = match word(unit) {
                "minute" | "minutes" => return at(Some(now - TimeDelta::minutes(n)), i..unit + 1),
                "hour" | "hours" => return at(Some(now - TimeDelta::hours(n)), i..unit + 1),
                "day" | "days" => Some(1),
                // Without a number it is the one on the calendar.
                "week" if count.is_none() && next == i + usize::from(opens) => {
                    let monday = today.weekday().num_days_from_monday();
                    return at(back(u64::from(monday) + 7), i..unit + 1);
                }
                "week" | "weeks" => Some(7),
                "month" | "months" => Some(30),
                "year" => Some(365),
                _ => None,
            };
            if let Some(days) = days {
                return at(back(n.unsigned_abs() * days), i..unit + 1);
            }
        }
        let this = match (word(next), word(next + 1)) {
            ("this", "week") => back(today.weekday().num_days_from_monday().into()),
            ("this", "month") => back(u64::from(today.day0())),
            ("this", "year") => back(u64::from(today.ordinal0())),
            ("this", "weekend") | ("all" | "the", "weekend") => {
                // The days since the last Saturday, where a weekend begins.
                back(u64::from((today.weekday().num_days_from_monday() + 2) % 7))
            }
            ("last", "night") => back(1).map(|day| day + TimeDelta::hours(18)),
            _ => None,
        };
        if this.is_some() {
            return at(this, i..next + 2);
        }
        let alone = match word(next) {
            "overnight" => back(1).map(|day| day + TimeDelta::hours(18)),
            "today" => back(0),
            "yesterday" => back(1),
            _ => None,
        };
        if alone.is_some() {
            return at(alone, i..next + 1);
        }
        let away = ["while", "when"].contains(&word(i))
            && ["i", "we", "nobody", "noone"].contains(&word(i + 1));
        let gone = ["away", "gone", "out", "asleep", "sleeping", "here"];
        if let Some(len) = (2..6).find(|n| away && gone.contains(&word(i + n))) {
            return Some((From::Away, i..i + len + 1));
        }
        // The longest name goes first, so "last tuesday" is not cut to one
        // word. Without an opening word like "since" only the name of a weekday
        // counts.
        let day = (1..=3).rev().find_map(|len| {
            let said = words.get(next..next + len)?.join(" ");
            let named = opens && word(i) != "of" || said.parse::<chrono::Weekday>().is_ok();
            let day = named.then(|| day_before(&said, today))??;
            Some((day, next + len))
        });
        if let Some((day, end)) = day {
            return at(Some(start_of(day)), i..end);
        }
    }
    None
}

/// Returns the moment that "since Tuesday" or "yesterday" begins with, or None
/// if `words` name no time that stands on the calendar.
pub(super) fn from_in(words: &[String], now: DateTime<Local>) -> Option<DateTime<Local>> {
    match since(words, now)?.0 {
        From::At(from) => Some(from),
        _ => None,
    }
}

/// Returns since when is meant in a sentence about something else, or None.
/// "To" is read like "from", as in "go back to yesterday".
pub(super) fn times_in(text: &str) -> Option<From> {
    let words = words_of(&text.replace(" to ", " from "));
    since(&words, Local::now()).map(|(from, _)| from)
}

/// Returns the file that is asked about: a full path in a system folder, or the
/// word before "file". None if no file is named.
fn file_in(words: &[String]) -> Option<String> {
    const NO_NAME: &[&str] = &[
        "a",
        "the",
        "this",
        "that",
        "my",
        "system",
        "core",
        "config",
        "configuration",
        "settings",
        "which",
        "what",
        "any",
        "text",
        "log",
        "every",
        "one",
        "startup",
        "important",
        "your",
    ];
    let place = |w: &&String| {
        ["/etc/", "/usr/", "/boot/", "/opt/"]
            .iter()
            .any(|start| w.starts_with(start) && w.len() > start.len())
    };
    if let Some(path) = words.iter().find(place) {
        return Some(path.clone());
    }
    let named = words.windows(2).find(|pair| {
        pair[1] == "file" && !NO_NAME.contains(&pair[0].as_str()) && !pair[0].contains("://")
    })?;
    Some(named[0].clone())
}

/// Reads `text` as a question about changes, seen from now. Returns None if it
/// is about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    understand_at(text, said_at::now())
}

/// Does the work of `understand` for any given moment `now`, so that tests can
/// use a fixed day.
///
/// The kinds are tried from the narrow to the wide: one file, the system files,
/// what starts by itself, programs, and then everything.
fn understand_at(text: &str, now: DateTime<Local>) -> Option<Wish> {
    let words = words_of(text);
    if words.len() > 25 || ORDERS.contains(&words.first()?.as_str()) {
        return None;
    }
    let when = since(&words, now);
    let said_when = when.is_some();
    let (from, used) = when.unwrap_or_else(|| {
        let back = now.date_naive().checked_sub_days(Days::new(USUAL_DAYS));
        (From::At(back.map_or(now, start_of)), 0..0)
    });
    let rest: Vec<&str> = words
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .map(|(_, w)| w.as_str())
        .collect();
    let has = |any: &[&str]| rest.iter().any(|w| any.contains(w));
    let pair = |a: &[&str], b: &[&str]| {
        rest.windows(2)
            .any(|two| a.contains(&two[0]) && b.contains(&two[1]))
    };
    // "What did you change" is about me, and that has an answer of its own.
    let about_me = pair(&["you", "youve", "paco"], CHANGE)
        || pair(&["you", "paco"], &["install", "do", "did", "just"])
        || pair(&["your"], &["mind"]);
    let not_same = pair(&["not"], &["the", "same"]) && has(&["same"]);
    let changed = has(CHANGE) || not_same;
    let named = changed || has(NEW) || has(PUT_ON);
    if about_me || !has(ASKS) && !said_when || !(named || said_when) {
        return None;
    }
    // "Since yesterday" by itself goes on from anything.
    if !named && !has(ASKS) {
        return None;
    }
    let wish = |about| {
        Some(Wish {
            about,
            from,
            said_when,
        })
    };
    if let Some(file) = file_in(&words).filter(|_| changed) {
        return wish(About::File(file));
    }
    let of_it = &[
        "files",
        "file",
        "settings",
        "configuration",
        "stuff",
        "parts",
    ];
    let system = [
        "core",
        "system",
        "config",
        "configuration",
        "etc",
        "/etc",
        "kernel",
        "os",
    ];
    let core = pair(&system, of_it) || has(&["etc", "/etc", "/etc/"]);
    if core && (changed || has(NEW)) {
        return wish(About::Core);
    }
    let itself = has(&["itself", "themselves", "automatically"]);
    let starts = has(&[
        "start", "starts", "launch", "launches", "run", "runs", "open", "opens",
    ]);
    let startup = has(&["startup", "autostart"])
        || starts
            && (itself || has(&["boot", "login", "signin"]) || pair(&["sign", "log"], &["in"]));
    if startup && (changed || has(NEW)) {
        return wish(About::Startup);
    }
    let programs = has(&[
        "app",
        "apps",
        "program",
        "programs",
        "software",
        "package",
        "packages",
        "applications",
        "application",
    ]);
    let put_on = has(PUT_ON);
    let installed = has(&["installed", "install", "uninstalled", "updated", "upgraded"]);
    if programs && put_on || installed && said_when && rest.iter().all(|w| is_filler(w)) {
        return wish(About::Programs);
    }
    let computer = has(&[
        "computer",
        "pc",
        "machine",
        "laptop",
        "system",
        "ubuntu",
        "computers",
    ]);
    if computer && !programs && (changed || pair(&["whats", "anything", "something"], NEW)) {
        return wish(About::All);
    }
    (said_when && changed && rest.iter().all(|w| is_filler(w)) && !has(&["happened"]))
        .then(|| wish(About::All))?
}

/// Returns whether `word` belongs to the question itself and names no other
/// subject.
fn is_filler(word: &str) -> bool {
    FILLS.contains(&word)
        || ASKS.contains(&word)
        || CHANGE.contains(&word)
        || PUT_ON.contains(&word)
}

// ============================================================================
// Internal Helpers: Finding the Cause
// ============================================================================

/// Why a file is different.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    /// Nothing that is written down fits.
    Unknown,
    /// Someone ran this. The number is the place in the list.
    Command(usize),
    /// An update, or a program that came or went.
    Packages(usize),
    /// An app that keeps itself up to date.
    Snap(String),
    /// What the computer does all the time, by the name it has in the texts.
    Itself(&'static str),
}

/// A command, and when it ran.
#[derive(Debug, Clone)]
struct Ran {
    at: DateTime<Local>,
    command: String,
}

/// Returns why the computer writes the file at `path` by itself, as a key for
/// the texts, or None if it isn't known to do that.
fn by_itself(path: &str) -> Option<&'static str> {
    const ALL: &[(&str, &str)] = &[
        ("/etc/resolv.conf", "network"),
        ("/etc/NetworkManager/system-connections", "network"),
        ("/etc/netplan/90-NM", "network"),
        ("/etc/cups/", "printers"),
        ("/etc/adjtime", "clock"),
        ("/etc/ld.so.cache", "housekeeping"),
        ("/etc/mtab", "housekeeping"),
        ("/etc/.pwd.lock", "housekeeping"),
        ("/etc/.updated", "housekeeping"),
        ("/etc/machine-id", "housekeeping"),
        ("/etc/apparmor.d/cache", "housekeeping"),
        ("/etc/udev/hwdb.bin", "housekeeping"),
        ("/etc/fwupd/", "housekeeping"),
        ("/etc/whoopsie", "housekeeping"),
        ("/usr/lib/locale/locale-archive", "housekeeping"),
    ];
    ALL.iter()
        .find(|(start, _)| path.starts_with(start))
        .map(|(_, why)| *why)
}

/// Returns the app that a file made by the snap system belongs to, or None.
/// "/etc/systemd/system/snap-firefox-6565.mount" belongs to Firefox.
fn snap_of(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let rest = name
        .strip_prefix("snap-")
        .or_else(|| name.strip_prefix("snap."))
        .or_else(|| name.strip_prefix("70-snap."))?;
    let end = rest.find(['-', '.']).unwrap_or(rest.len());
    let name = rest.get(..end).filter(|name| !name.is_empty())?;
    Some(name.to_string())
}

/// What a file is for, by its name in the texts. `true` for what decides who
/// gets in, what is trusted and what starts: that is worth a look every time.
fn what_it_is(path: &str) -> Option<(&'static str, bool)> {
    const ALL: &[(&str, &str, bool)] = &[
        ("/etc/hosts", "hosts", true),
        ("/etc/fstab", "fstab", false),
        ("/etc/sudoers", "sudoers", true),
        ("/etc/passwd", "passwd", true),
        ("/etc/shadow", "shadow", true),
        ("/etc/gshadow", "shadow", true),
        ("/etc/group", "group", true),
        ("/etc/subuid", "group", false),
        ("/etc/subgid", "group", false),
        ("/etc/pam.d", "pam", true),
        ("/etc/security", "pam", true),
        ("/etc/ssh/", "ssh", true),
        ("/etc/apt/", "apt", true),
        ("/etc/ufw", "firewall", true),
        ("/etc/nftables", "firewall", true),
        ("/etc/iptables", "firewall", true),
        ("/etc/ssl/certs", "certificates", true),
        ("/etc/ca-certificates", "certificates", true),
        ("/etc/cron", "cron", true),
        ("/etc/anacrontab", "cron", true),
        ("/etc/systemd/system", "services", true),
        ("/etc/systemd/user", "services", true),
        ("/etc/xdg/autostart", "autostart", true),
        ("/etc/rc.local", "services", true),
        ("/etc/modprobe.d", "drivers", true),
        ("/etc/modules", "drivers", true),
        ("/etc/dkms", "drivers", true),
        ("/etc/default/grub", "grub", true),
        ("/etc/grub.d", "grub", true),
        ("/etc/profile", "shell", true),
        ("/etc/bash.bashrc", "shell", true),
        ("/etc/environment", "shell", true),
        ("/etc/ld.so.preload", "preload", true),
        ("/etc/sysctl", "sysctl", false),
        ("/etc/NetworkManager", "network", false),
        ("/etc/netplan", "network", false),
        ("/etc/resolv.conf", "dns", true),
        ("/etc/systemd/resolved", "dns", true),
        ("/etc/cups", "printers", false),
        ("/etc/localtime", "clock", false),
        ("/etc/timezone", "clock", false),
        ("/etc/hostname", "hostname", false),
        ("/etc/default/keyboard", "keyboard", false),
        ("/etc/default/locale", "language", false),
        ("/etc/locale", "language", false),
        ("/etc/fonts", "fonts", false),
        ("/etc/X11", "display", false),
        ("/etc/gdm3", "display", false),
        ("/etc/nanorc", "nanorc", false),
        ("/boot", "boot", true),
    ];
    if path.contains("/.config/autostart/") {
        return Some(("autostart", true));
    }
    if path.contains("/.config/systemd/user") {
        return Some(("services", true));
    }
    let shell = [".bashrc", ".profile", ".bash_profile", ".xprofile"];
    if !path.starts_with("/etc") && shell.iter().any(|name| path.ends_with(name)) {
        return Some(("shell", true));
    }
    ALL.iter()
        .find(|(start, ..)| path.starts_with(start))
        .map(|(_, name, matters)| (*name, *matters))
}

/// Returns whether the file at `path` can start a program by itself: a service,
/// an autostart entry or a planned job.
fn starts_something(path: &str) -> bool {
    what_it_is(path).is_some_and(|(name, _)| ["services", "autostart", "cron"].contains(&name))
}

/// All that is written down about that time.
struct Found {
    files: Vec<(Changed, Cause)>,
    /// Files with a newer date that say what they always said.
    as_before: usize,
    runs: Vec<Run>,
    ran: Vec<Ran>,
    through_me: Vec<Change>,
    /// Settings, parts, what listens and who may do what.
    turned: Vec<Turned>,
}

/// Returns the cause that fits the time of `file`, the most certain one first.
///
/// `runs` are the runs of the package tools and `ran` the commands, both sorted
/// by time. The number inside the answer is a place in one of those lists. The
/// order is: a snap by its name, a run of the package tools, a command that
/// names the file, what the computer writes by itself, and last a sudo command
/// that ran within a few seconds before it.
fn cause_of(file: &Changed, runs: &[Run], ran: &[Ran]) -> Cause {
    let path = file.path.to_string_lossy();
    if let Some(app) = snap_of(&path) {
        return Cause::Snap(app);
    }
    // The clocks of the logs and of the files are not exactly the same.
    let near = TimeDelta::seconds(3);
    let during = |run: &Run| {
        let Some(began) = run.when() else {
            return false;
        };
        let over = run.over().unwrap_or(began + TimeDelta::minutes(20));
        // What waits for the end of an update runs right after it.
        began - near <= file.when && file.when <= over + TimeDelta::seconds(20)
    };
    if let Some(i) = runs.iter().rposition(during) {
        return Cause::Packages(i);
    }
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    let names_it = |ran: &Ran| {
        let since = file.when - ran.at;
        let words = ran
            .command
            .split(|c: char| c.is_whitespace() || "'\"=:;,".contains(c));
        let named = words
            .map(|word| word.rsplit('/').next().unwrap_or(word))
            .any(|word| word == name);
        // An editor can be open for a while.
        named && since >= -near && since <= TimeDelta::hours(12)
    };
    if let Some(i) = ran.iter().rposition(names_it) {
        return Cause::Command(i);
    }
    if let Some(why) = by_itself(&path) {
        return Cause::Itself(why);
    }
    let right_before = |ran: &Ran| {
        let since = file.when - ran.at;
        since >= -near && since <= TimeDelta::seconds(5) && ran.command.contains("sudo")
    };
    match ran.iter().rposition(right_before) {
        Some(i) => Cause::Command(i),
        None => Cause::Unknown,
    }
}

/// Reads one line of the log of sudo. Returns when it ran and the command as it
/// would be typed, with secrets taken out, or None for any other line.
///
/// A line looks like "1798162863.977945 host sudo[116114]: sam : PWD=/root ;
/// USER=root ; COMMAND=/usr/bin/nano /etc/hosts".
fn as_root(line: &str) -> Option<Ran> {
    let at: f64 = line.split_whitespace().next()?.parse().ok()?;
    let (_, command) = line.split_once("COMMAND=")?;
    #[allow(clippy::cast_possible_truncation)]
    let at = Local.timestamp_millis_opt((at * 1000.0) as i64).single()?;
    let program = command.split(' ').next()?;
    let short = program.rsplit('/').next()?;
    Some(Ran {
        at,
        command: redact(&["sudo ", short, &command[program.len()..]].concat()),
    })
}

/// Turns an entry of the list of commands into a Ran, on one line. None if its
/// time can not be read.
fn ran(record: &Record) -> Option<Ran> {
    Some(Ran {
        at: Local.timestamp_millis_opt(record.time_utc_ms).single()?,
        command: record.command.replace('\n', " "),
    })
}

/// Joins `names` for a sentence and shows at most `most` of them: "cowsay, htop
/// and 3 more". An empty list gives an empty text.
pub(super) fn some_of(names: &[String], most: usize) -> String {
    let shown = names.get(..most.min(names.len())).unwrap_or(names);
    let more = names.len() - shown.len();
    match (shown, more) {
        ([], _) => String::new(),
        ([one], 0) => one.clone(),
        ([first @ .., last], 0) => t!("changed.and", some = first.join(", "), last = last),
        (some, more) => t!("changed.and_more", some = some.join(", "), more = more),
    }
}

// ============================================================================
// Integration Points: The Assistant's Answers
// ============================================================================

impl Assistant {
    /// Answers one understood question about changes.
    ///
    /// `progress` is told that the search has begun. Returns None when a file
    /// was asked about by a name that is not on the record, so that something
    /// else can answer.
    pub(super) fn what_changed(&mut self, wish: &Wish, progress: OnProgress) -> Option<Reply> {
        let path = match &wish.about {
            About::File(name) => Some(self.file_by_name(name)?),
            _ => None,
        };
        progress(Progress::Doing(t!("changed.looking").into()));
        // First write down what is there now, so there is something to compare.
        if let Err(e) = self.parts.system.look() {
            self.log(
                "WARN",
                &format!("the record of the system can't be kept: {e}"),
            );
        }
        if let Some(path) = path {
            return Some(self.what_changed_in(&path));
        }
        let from = match wish.from {
            From::At(from) => from,
            From::Away => self.was_here_before(),
            From::LastUpdate => {
                let runs = self.package_runs();
                let update = runs.iter().rev().find(|run| run.count(Act::Newer) > 0);
                // What the update did itself is part of the answer.
                update
                    .and_then(Run::when)
                    .unwrap_or_else(|| Local::now() - TimeDelta::days(7))
            }
        };
        // What came with the installation is no change, so nothing before the
        // day the system was set up counts.
        let set_up = self.parts.system.set_up().filter(|day| *day < Local::now());
        let from = set_up.map_or(from, |day| from.max(day));
        let found = self.look_what_changed(from, &wish.about);
        Some(match wish.about {
            About::Core => self.core_files(from, &found),
            About::Programs => self.programs(from, &found),
            About::Startup => self.startup(from, &found),
            _ => self.all_changes(from, &found),
        })
    }

    /// When someone was here before they went away. Without that, a day ago.
    fn was_here_before(&self) -> DateTime<Local> {
        self.away_since
            .unwrap_or_else(|| Local::now() - TimeDelta::days(1))
    }

    /// Returns all runs of the package tools that Ubuntu's log knows, the
    /// oldest first.
    pub(super) fn package_runs(&self) -> Vec<Run> {
        let log = self.run_quietly(upkeep::WHOLE_LOG).stdout;
        let mut runs = upkeep::runs(&log);
        runs.sort_by_key(|run| run.began);
        runs
    }

    /// Collects everything that is written down since `from`, and gives each
    /// changed file its cause.
    ///
    /// `about` decides how much is looked up: programs in system folders only
    /// for the core files, and settings only for a question about everything.
    fn look_what_changed(&self, from: DateTime<Local>, about: &About) -> Found {
        let mut runs = self.package_runs();
        runs.retain(|run| run.when().is_some_and(|when| when >= from));
        let mut ran: Vec<Ran> = self.commands_that_ran().iter().filter_map(ran).collect();
        // A command can explain a file for up to 12 hours after it ran, so the
        // log is read from that much earlier. See `cause_of`.
        let since = (from - TimeDelta::hours(12)).format("%Y-%m-%d %H:%M:%S");
        let log = format!("journalctl -q _COMM=sudo --since '{since}' -o short-unix --no-pager");
        let as_root = self.look_up(&log).stdout;
        ran.extend(as_root.lines().filter_map(self::as_root));
        ran.sort_by_key(|ran| ran.at);
        let mut files = self.parts.system.changed_after(from);
        if *about == About::Core {
            let long = Duration::from_secs(12);
            files.extend(self.parts.system.programs_after(from, long).0);
            files.sort_by_key(|file| file.when);
        }
        let mut files: Vec<(Changed, Cause)> = files
            .into_iter()
            .map(|file| {
                let cause = cause_of(&file, &runs, &ran);
                (file, cause)
            })
            .collect();
        let before = files.len();
        // Each needs a look at its package, so not for a whole system.
        let mut looks = 40;
        files.retain(|(file, cause)| {
            if *cause != Cause::Unknown || file.gone || looks == 0 {
                return true;
            }
            looks -= 1;
            self.brought(&file.path) != Brought::Same
        });
        let as_before = before - files.len();
        // The link that switches a service on says no more than the service.
        let names: Vec<(PathBuf, Cause)> = files
            .iter()
            .map(|(file, cause)| (file.path.clone(), cause.clone()))
            .collect();
        files.retain(|(file, cause)| {
            let path = &file.path;
            let link = path.parent().is_some_and(|folder| {
                folder
                    .extension()
                    .is_some_and(|e| e == "wants" || e == "requires")
            });
            !link
                || !names.iter().any(|(other, its)| {
                    other != path && other.file_name() == path.file_name() && its == cause
                })
        });
        let turned = match about {
            About::All => self.what_turned(from),
            _ => Vec::new(),
        };
        let mut through_me = self.parts.undo.all();
        through_me.retain(|change| {
            let back = change.asked.to_lowercase().starts_with("undo");
            change.when >= from && !change.undone && !change.own_code && !back
        });
        Found {
            files,
            as_before,
            runs,
            ran,
            through_me,
            turned,
        }
    }

    /// What became another since then in how this computer is set up, the
    /// newest first. Looked at now, so that the last hours are in it.
    fn what_turned(&self, from: DateTime<Local>) -> Vec<Turned> {
        let ask = |command: &str| {
            let said = self.look_up(command);
            said.success().then_some(said.stdout)
        };
        let system = &self.parts.system;
        for area in [Area::Settings, Area::Parts, Area::Network, Area::Safety] {
            if let Err(e) = system.look_at_area(area, &ask) {
                self.log("WARN", &["the record of the days failed:", &e].join(" "));
            }
        }
        let mut all = system.turned(from.timestamp_millis(), i64::MAX);
        // These have words of their own.
        all.retain(|one| !matches!(one.area, Area::Programs | Area::Startup));
        all
    }

    /// "Blank screen: 300, now 900  (Tuesday, 3:12 PM)"
    ///
    /// One change of a setting or of the computer as a line of the answer.
    fn turned_in_words(&self, one: &Turned) -> String {
        let name = match one.area {
            Area::Settings => {
                let told = words::what_it_does(&one.name, Path::new(words::TOLD_IN));
                told.unwrap_or_else(|| {
                    let key = one.name.rsplit('/').next().unwrap_or(&one.name);
                    key.replace('-', " ")
                })
            }
            _ => one.name.clone(),
        };
        let value = |value: &Option<String>| match (value, one.area) {
            (Some(value), _) => shorten(words::plain(value), 60),
            (None, Area::Settings) => t!("changed.as_it_comes").to_string(),
            (None, _) => t!("changed.not_there").to_string(),
        };
        let at = |ms: i64| {
            let when = Local.timestamp_millis_opt(ms).single();
            when.map_or(String::new(), |when| self.at(when))
        };
        let when = match one.after_ms {
            Some(after) => t!("changed.between", from = at(after), to = at(one.at_ms)),
            None => at(one.at_ms),
        };
        t!(
            "changed.line_turned",
            name = name,
            old = value(&one.old),
            new = value(&one.new),
            when = when
        )
    }

    /// Returns the time so that it fits inside a sentence: "yesterday at 7:42 AM",
    /// "on Dec 21, 9:06 PM".
    pub(super) fn at_in_a_sentence(&self, when: DateTime<Local>) -> String {
        commands::in_a_sentence(&self.at(when))
    }

    /// Returns `when` as people say it, on a clock of 12 or 24 hours as they
    /// have it.
    fn at(&self, when: DateTime<Local>) -> String {
        said_at::beside(when.timestamp(), said_at::now(), self.counts_to_24)
    }

    /// "since Tuesday", "since today at 9:30 AM"
    fn since_in_words(&self, from: DateTime<Local>) -> String {
        let now = said_at::now();
        let days = (now.date_naive() - from.date_naive()).num_days();
        let midnight = from.time() == NaiveTime::MIN;
        match days {
            ..=0 if midnight => t!("changed.since_today").to_string(),
            1 if midnight => t!("changed.since_yesterday").to_string(),
            ..=1 => t!("changed.since", when = self.at(from)),
            2..=6 => t!("changed.since", when = from.format("%A")),
            _ => t!("changed.since", when = from.format("%B %-d")),
        }
    }

    /// The same as a request, for a button.
    fn since_to_ask(&self, from: DateTime<Local>) -> String {
        match (said_at::now().date_naive() - from.date_naive()).num_days() {
            ..=0 => "since today".to_string(),
            1 => "since yesterday".to_string(),
            _ => format!("since {}", from.format("%B %-d")).to_lowercase(),
        }
    }

    /// Answers what changed as a whole: a count of each kind, and the details
    /// line by line with the unknown files first.
    ///
    /// `from` is the beginning of the time in question and `found` what was
    /// found in it.
    fn all_changes(&self, from: DateTime<Local>, found: &Found) -> Reply {
        let since = self.since_in_words(from);
        let mut unknown = files_of(found, |cause| *cause == Cause::Unknown);
        what_matters_first(&mut unknown);
        let mut counted: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        for file in unknown.iter().take(MOST_FILES) {
            lines.push(t!(
                "changed.line_unknown",
                file = self.file_in_words(file),
                when = self.at(file.when)
            ));
        }
        if unknown.len() > MOST_FILES {
            lines.push(t!(
                "changed.line_more_files",
                count = unknown.len() - MOST_FILES
            ));
        }
        let updates: Vec<&Run> = found
            .runs
            .iter()
            .filter(|run| run.count(Act::Newer) > 0)
            .collect();
        if let Some(last) = updates.last().and_then(|run| run.when()) {
            let packages: usize = updates.iter().map(|run| run.count(Act::Newer)).sum();
            counted.push(t!("changed.updates", count = updates.len()));
            lines.push(t!(
                "changed.line_updates",
                count = packages,
                when = self.at(last)
            ));
        }
        if !found.turned.is_empty() {
            let count = |settings: bool| {
                let of = |t: &&Turned| (t.area == Area::Settings) == settings;
                found.turned.iter().filter(of).count()
            };
            let (settings, others) = (count(true), count(false));
            if settings > 0 {
                counted.push(t!("changed.settings", count = settings));
            }
            if others > 0 {
                counted.push(t!("changed.of_the_computer", count = others));
            }
            // The computer itself before the looks of it.
            let mut turned: Vec<&Turned> = found.turned.iter().collect();
            turned.sort_by_key(|one| one.area == Area::Settings);
            let shown = turned.iter().take(MOST_FILES);
            lines.extend(shown.map(|one| self.turned_in_words(one)));
            if turned.len() > MOST_FILES {
                let more = turned.len() - MOST_FILES;
                lines.push(t!("changed.line_more", count = more));
            }
        }
        let (came, went) = came_and_went(&found.runs);
        if !came.is_empty() {
            counted.push(t!("changed.new_programs", count = came.len()));
            lines.push(t!("changed.line_came", names = some_of(&came, 8)));
        }
        if !went.is_empty() {
            counted.push(t!("changed.gone_programs", count = went.len()));
            lines.push(t!("changed.line_went", names = some_of(&went, 8)));
        }
        let snaps = snaps_in(found);
        if !snaps.is_empty() {
            counted.push(t!("changed.snaps", count = snaps.len()));
            lines.push(t!("changed.line_snaps", names = some_of(&snaps, 8)));
        }
        for (i, files) in by_command(found) {
            let names: Vec<String> = files.iter().map(|f| shown(&f.path)).collect();
            lines.push(t!(
                "changed.line_command",
                command = shorten(&found.ran[i].command, 70),
                files = some_of(&names, 3),
                when = self.at(found.ran[i].at)
            ));
        }
        if !found.through_me.is_empty() {
            let mut asked: Vec<String> = Vec::new();
            for change in found.through_me.iter().rev() {
                let said = ["\"", &shorten(&change.asked, 50), "\""].concat();
                if !asked.contains(&said) {
                    asked.push(said);
                }
            }
            counted.push(t!("changed.through_me", count = found.through_me.len()));
            lines.push(t!("changed.line_through_me", asked = some_of(&asked, 4)));
        }
        if !unknown.is_empty() {
            counted.push(t!("changed.files_unknown", count = unknown.len()));
        }
        if lines.is_empty() {
            return self.nothing(from, t!("changed.nothing", since = since));
        }
        let text = match counted.as_slice() {
            [] => t!("changed.only_commands", since = since),
            some => t!("changed.all", since = since, what = some_of(some, 9)),
        };
        let reply = Reply::say(text).details(lines.join("\n"));
        match found.files.is_empty() {
            true => reply,
            false => reply.choice(
                t!("changed.explain_the_files"),
                [
                    "explain the changes to my core files ",
                    &self.since_to_ask(from),
                ]
                .concat(),
            ),
        }
    }

    /// Returns the answer when there is nothing to tell. If the record began well
    /// after `from`, it adds since when there is one, so nobody trusts it too far.
    fn nothing(&self, from: DateTime<Local>, text: String) -> Reply {
        let began = self.parts.system.since();
        match began.filter(|began| *began > from + TimeDelta::hours(1)) {
            Some(began) => Reply::say([&text, " ", &self.record_began(began)].concat()),
            None => Reply::say(text),
        }
    }

    /// Returns the sentence that says since when changes are written down.
    fn record_began(&self, began: DateTime<Local>) -> String {
        t!("changed.record_began", when = self.at(began))
    }

    /// Returns the path of a file, with what it is for when that is known:
    /// "/etc/hosts, which names lead to which computer".
    fn file_in_words(&self, file: &Changed) -> String {
        let path = shown(&file.path);
        let what = match what_it_is(&file.path.to_string_lossy()) {
            Some((name, _)) => lang::named("file_is", name).to_string(),
            None => return path,
        };
        t!("changed.file_is", path = path, what = what)
    }

    /// Answers what changed in the system files, in one paragraph for each
    /// cause.
    fn core_files(&self, from: DateTime<Local>, found: &Found) -> Reply {
        let since = self.since_in_words(from);
        if found.files.is_empty() {
            return self.nothing(from, t!("changed.no_core_file", since = since));
        }
        // A BTreeMap keeps its keys sorted, and Cause sorts in the order in
        // which it is written. So the unknown files come first.
        let mut groups: BTreeMap<&Cause, Vec<&Changed>> = BTreeMap::new();
        for (file, cause) in &found.files {
            groups.entry(cause).or_default().push(file);
        }
        let mut parts: Vec<String> = Vec::new();
        for (cause, files) in &groups {
            parts.push(match cause {
                Cause::Unknown => self.unknown_files(files),
                Cause::Command(i) => {
                    let mut part = t!(
                        "changed.by_command",
                        command = shorten(&found.ran[*i].command, 90),
                        when = self.at(found.ran[*i].at)
                    );
                    for file in files.iter().take(MOST_FILES) {
                        part.push_str(&self.lines_about(file));
                    }
                    part
                }
                Cause::Packages(i) => self.by_packages(&found.runs[*i], files),
                Cause::Snap(app) => t!("changed.by_snap", app = app, count = files.len()),
                Cause::Itself(why) => {
                    let names: Vec<String> = files.iter().map(|f| shown(&f.path)).collect();
                    t!(
                        "changed.by_itself",
                        why = lang::named("by_itself", why),
                        files = some_of(&names, 3)
                    )
                }
            });
        }
        let unknown = groups.get(&Cause::Unknown).map_or(0, Vec::len);
        let text = match unknown {
            0 => t!(
                "changed.core_all_known",
                count = found.files.len(),
                since = since
            ),
            _ if unknown == found.files.len() => {
                t!("changed.core_none_known", count = unknown, since = since)
            }
            n => t!(
                "changed.core_some_unknown",
                count = found.files.len(),
                since = since,
                unknown = n
            ),
        };
        if found.as_before > 0 {
            parts.push(t!("changed.as_before", count = found.as_before));
        }
        let began = self.parts.system.since();
        if let Some(began) = began.filter(|began| *began > from + TimeDelta::hours(1)) {
            parts.push(self.record_began(began));
        }
        Reply::say(text).details(parts.join("\n\n"))
    }

    /// Returns the paragraph about files without a known cause, the important
    /// ones first.
    fn unknown_files(&self, files: &[&Changed]) -> String {
        let mut files = files.to_vec();
        what_matters_first(&mut files);
        let mut part = t!("changed.i_cant_trace", count = files.len());
        for file in files.iter().take(MOST_FILES) {
            part.push_str(&self.lines_about(file));
        }
        if files.len() > MOST_FILES {
            part.push('\n');
            part.push_str(&t!(
                "changed.line_more_files",
                count = files.len() - MOST_FILES
            ));
        }
        part
    }

    /// Returns the lines about one file: what happened to it and when, and then
    /// what is different in it. Each line begins on a new one.
    fn lines_about(&self, file: &Changed) -> String {
        let when = self.at(file.when);
        let what = self.file_in_words(file);
        let mut said = match (file.gone, file.new) {
            (true, _) => t!("changed.one_gone", file = what, when = when),
            (_, true) => t!("changed.one_new", file = what, when = when),
            _ => t!("changed.one", file = what, when = when),
        };
        said.insert(0, '\n');
        if !file.gone {
            for line in self.what_is_different(&file.path) {
                said.push_str("\n    ");
                said.push_str(&line);
            }
        }
        said
    }

    /// Returns the lines that went and came in the file at `path`. If the record
    /// has no two texts to compare, it returns what the file starts and how it
    /// compares with the one that its program brought.
    fn what_is_different(&self, path: &Path) -> Vec<String> {
        const MOST: usize = 5;
        let versions = self.parts.system.versions(path);
        if let [.., before, after] = versions.as_slice() {
            if let (Some(before), Some(after)) = (&before.text, &after.text) {
                let (went, came) = difference(before, after);
                let more = (went.len() + came.len()).saturating_sub(MOST);
                let line = |sign: &str, text: &String| [sign, " ", &shorten(text, 100)].concat();
                let mut lines: Vec<String> = went.iter().map(|l| line("-", l)).collect();
                lines.extend(came.iter().map(|l| line("+", l)));
                lines.truncate(MOST);
                if more > 0 {
                    lines.push(t!("changed.more_lines", count = more));
                }
                return lines;
            }
        }
        let mut lines = Vec::new();
        if let Some(what) = self.what_it_starts(path) {
            lines.push(t!("changed.it_starts", what = shorten(&what, 100)));
        }
        // "/etc/hosts" is made while a system is set up, and no program's.
        let of_the_system = path.parent() == Some(Path::new("/etc"));
        lines.extend(match self.brought(path) {
            Brought::ByNobody if of_the_system => None,
            Brought::Same => Some(t!("changed.as_it_came").to_string()),
            Brought::Changed => Some(t!("changed.not_as_it_came").to_string()),
            Brought::ByNobody => Some(t!("changed.nobody_brought_it").to_string()),
            Brought::NotSure => None,
        });
        lines
    }

    /// Returns the command behind a service or something that opens at sign-in,
    /// with secrets taken out. None if the file at `path` starts nothing.
    fn what_it_starts(&self, path: &Path) -> Option<String> {
        if !starts_something(&path.to_string_lossy()) {
            return None;
        }
        let versions = self.parts.system.versions(path);
        let text = versions.last()?.text.clone().or_else(|| {
            let file = std::fs::read_to_string(path);
            file.ok().filter(|text| text.len() < 64 * 1024)
        })?;
        let line = text.lines().find_map(|line| {
            line.strip_prefix("ExecStart=")
                .or(line.strip_prefix("Exec="))
        })?;
        Some(redact(line.trim_start_matches(['-', '@', '+', '!'])))
    }

    /// Asks the package tools whether a program brought the file at `path`, and
    /// whether it is still as it was then.
    fn brought(&self, path: &Path) -> Brought {
        let Some(path) = path.to_str().filter(|p| !p.contains('\'')) else {
            return Brought::NotSure;
        };
        if !path.starts_with("/etc") && !path.starts_with("/usr") && !path.starts_with("/boot") {
            return Brought::NotSure;
        }
        let asked = self.look_up(&format!("dpkg -S '{path}' 2>&1"));
        if asked.stdout.contains("no path found") {
            return Brought::ByNobody;
        }
        let package = asked.stdout.split(": ").next().unwrap_or_default();
        let package = package.split(", ").next().unwrap_or_default().trim();
        // The name goes into a command, so it may only have the signs that the
        // name of a package can have.
        let plain = |c: char| c.is_ascii_alphanumeric() || "+-.:".contains(c);
        if package.is_empty() || !package.chars().all(plain) {
            return Brought::NotSure;
        }
        let check = self
            .look_up(&format!("dpkg -V {package} 2>/dev/null"))
            .stdout;
        match check.lines().find(|line| line.ends_with(path)) {
            None => Brought::Same,
            // "??5?????? c /etc/nanorc". A question mark is a check that
            // couldn't be done.
            Some(line) if line.as_bytes().get(2) == Some(&b'5') => Brought::Changed,
            Some(_) => Brought::NotSure,
        }
    }

    /// Returns the paragraph about `files` that one run of the package tools
    /// changed, with those named that matter for safety.
    fn by_packages(&self, run: &Run, files: &[&Changed]) -> String {
        let when = run.when().map(|when| self.at(when)).unwrap_or_default();
        let named = |act: Act| {
            let names: Vec<String> = run.named(act);
            some_of(&names, 4)
        };
        let what = match (
            run.count(Act::Newer),
            run.count(Act::New),
            run.count(Act::Gone),
        ) {
            (0, 0, 0) => t!("changed.run_other").to_string(),
            (0, 0, _) => t!("changed.run_gone", names = named(Act::Gone)),
            (0, _, _) => t!("changed.run_new", names = named(Act::New)),
            (n, _, _) if run.by_itself() => t!("changed.run_by_itself", count = n),
            (n, _, _) => t!("changed.run_newer", count = n, names = named(Act::Newer)),
        };
        let mut text = t!(
            "changed.by_packages",
            when = when,
            what = what,
            count = files.len()
        );
        // Your own changes stay when an update brings a newer file.
        let matter: Vec<String> = files
            .iter()
            .filter(|f| what_it_is(&f.path.to_string_lossy()).is_some_and(|(_, m)| m))
            .map(|f| shown(&f.path))
            .collect();
        if !matter.is_empty() {
            text.push_str(&t!("changed.worth_knowing", files = some_of(&matter, 3)));
        }
        text
    }

    /// Answers which programs came, went or got a newer version since `from`.
    fn programs(&self, from: DateTime<Local>, found: &Found) -> Reply {
        let since = self.since_in_words(from);
        let (came, went) = came_and_went(&found.runs);
        let mut newer: Vec<String> = Vec::new();
        for run in &found.runs {
            newer.extend(run.named(Act::Newer));
        }
        newer.sort();
        newer.dedup();
        let snaps = snaps_in(found);
        let mut lines = Vec::new();
        if !came.is_empty() {
            lines.push(t!("changed.line_came", names = some_of(&came, 30)));
        }
        if !went.is_empty() {
            lines.push(t!("changed.line_went", names = some_of(&went, 30)));
        }
        if !snaps.is_empty() {
            lines.push(t!("changed.line_snaps", names = some_of(&snaps, 30)));
        }
        if !newer.is_empty() {
            lines.push(t!("changed.line_newer", names = some_of(&newer, 12)));
        }
        if lines.is_empty() {
            return Reply::say(t!("changed.no_programs", since = since));
        }
        let mut counted = Vec::new();
        if !came.is_empty() {
            counted.push(t!("changed.new_programs", count = came.len()));
        }
        if !went.is_empty() {
            counted.push(t!("changed.gone_programs", count = went.len()));
        }
        let better = newer.len() + snaps.len();
        if better > 0 {
            counted.push(t!("changed.newer_programs", count = better));
        }
        Reply::say(t!(
            "changed.all",
            since = since,
            what = some_of(&counted, 9)
        ))
        .details(lines.join("\n"))
    }

    /// Answers what is new or different among the things that start by
    /// themselves since `from`, with the reason for each.
    fn startup(&self, from: DateTime<Local>, found: &Found) -> Reply {
        let since = self.since_in_words(from);
        let new: Vec<&(Changed, Cause)> = found
            .files
            .iter()
            .filter(|(file, cause)| {
                let path = file.path.to_string_lossy();
                starts_something(&path) && !matches!(cause, Cause::Snap(_))
            })
            .collect();
        let all =
            |reply: Reply| reply.choice(t!("at_sign_in.what_starts"), "what starts by itself?");
        if new.is_empty() {
            return all(self.nothing(from, t!("changed.no_startup", since = since)));
        }
        let mut groups: BTreeMap<&Cause, Vec<&Changed>> = BTreeMap::new();
        for (file, cause) in &new {
            // The same name in two folders is one thing, such as a service and
            // the link that switches it on.
            let name = file.path.file_name();
            let group = groups.entry(cause).or_default();
            if !group.iter().any(|other| other.path.file_name() == name) {
                group.push(file);
            }
        }
        let count: usize = groups.values().map(Vec::len).sum();
        let mut lines: Vec<String> = Vec::new();
        for (cause, files) in &groups {
            let why = match cause {
                Cause::Unknown => t!("changed.why_unknown").to_string(),
                Cause::Command(i) => t!(
                    "changed.why_command",
                    command = shorten(&found.ran[*i].command, 60)
                ),
                Cause::Packages(i) => {
                    let run = &found.runs[*i];
                    let names = [run.named(Act::New), run.named(Act::Newer)].concat();
                    t!("changed.why_packages", names = some_of(&names, 2))
                }
                Cause::Snap(app) => app.clone(),
                Cause::Itself(why) => lang::named("by_itself", why).to_string(),
            };
            // What came along with a program is one line. The rest is worth
            // one each.
            if matches!(cause, Cause::Packages(_)) {
                let mut names: Vec<String> = files.iter().map(|f| what_starts(f)).collect();
                names.sort();
                names.dedup();
                let when = files.last().map(|f| self.at(f.when)).unwrap_or_default();
                let name = some_of(&names, 4);
                lines.push(t!(
                    "changed.line_startup",
                    name = name,
                    when = when,
                    why = why
                ));
                continue;
            }
            for file in files.iter().rev() {
                let when = self.at(file.when);
                let name = what_starts(file);
                lines.push(t!(
                    "changed.line_startup",
                    name = name,
                    when = when,
                    why = why
                ));
                if let Some(what) = self.what_it_starts(&file.path).filter(|_| !file.gone) {
                    lines.push(
                        ["    ", &t!("changed.it_starts", what = shorten(&what, 90))].concat(),
                    );
                }
            }
        }
        all(
            Reply::say(t!("changed.startup", count = count, since = since))
                .details(lines.join("\n")),
        )
    }

    /// Returns the full path for a name like "hosts", or None if no file on the
    /// record is called that. A name that begins with "/" is taken as it is.
    fn file_by_name(&self, name: &str) -> Option<PathBuf> {
        if name.starts_with('/') {
            return Some(PathBuf::from(name));
        }
        let all = self.parts.system.paths();
        let mut fits: Vec<&PathBuf> = all
            .iter()
            .filter(|path| {
                path.file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase() == name)
            })
            .collect();
        // The one nearest to the top is the one everyone means.
        fits.sort_by_key(|path| path.components().count());
        fits.first().map(|path| (*path).clone())
    }

    /// Answers when one file changed, why, and what is different in it.
    fn what_changed_in(&self, path: &Path) -> Reply {
        let Some(file) = self.parts.system.one(path) else {
            return Reply::missed(t!("changed.no_such_file", path = shown(path)));
        };
        // `cause_of` looks back at most 12 hours for a command, so this day has
        // to begin a little earlier than that.
        let day = file.when - TimeDelta::hours(13);
        let found = self.look_what_changed(day, &About::All);
        let cause = cause_of(&file, &found.runs, &found.ran);
        let why = match &cause {
            Cause::Unknown => t!("changed.why_file_unknown").to_string(),
            Cause::Command(i) => t!(
                "changed.why_file_command",
                command = shorten(&found.ran[*i].command, 90)
            ),
            Cause::Packages(i) => {
                let run = &found.runs[*i];
                let names = [
                    run.named(Act::New),
                    run.named(Act::Newer),
                    run.named(Act::Gone),
                ];
                t!(
                    "changed.why_file_packages",
                    names = some_of(&names.concat(), 3)
                )
            }
            Cause::Snap(app) => t!("changed.by_snap", app = app, count = 1),
            Cause::Itself(why) => t!(
                "changed.why_file_itself",
                why = lang::named("by_itself", why)
            ),
        };
        let what = what_it_is(&path.to_string_lossy())
            .map(|(name, _)| t!("changed.it_is", what = lang::named("file_is", name)))
            .unwrap_or_default();
        let when = self.at_in_a_sentence(file.when);
        let says = match file.gone {
            true => t!("changed.file_gone", path = shown(path), when = when),
            false => t!("changed.file_changed", path = shown(path), when = when),
        };
        Reply::say([&says, " ", &why, &what].concat())
            .details(self.what_is_different(path).join("\n"))
    }
}

// ============================================================================
// Internal Helpers: Sorting and Showing
// ============================================================================

/// Where a file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Brought {
    /// With a program, and it still says the same.
    Same,
    Changed,
    ByNobody,
    NotSure,
}

/// So many files are named, and the rest is a number.
const MOST_FILES: usize = 6;

/// Returns the name of what a file starts: "spy" for
/// "/etc/systemd/system/spy.service", or that it is gone.
fn what_starts(file: &Changed) -> String {
    let name = file.path.file_stem().unwrap_or_default().to_string_lossy();
    match file.gone {
        true => t!("changed.startup_gone", name = name),
        false => name.into_owned(),
    }
}

/// Returns a path as text for an answer.
fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Returns the files whose cause passes the test `fits`, the newest first.
fn files_of(found: &Found, fits: impl Fn(&Cause) -> bool) -> Vec<&Changed> {
    let fitting = found.files.iter().filter(|(_, cause)| fits(cause));
    let mut files: Vec<&Changed> = fitting.map(|(file, _)| file).collect();
    files.reverse();
    files
}

/// Sorts `files` in place: what decides who gets in and what starts comes
/// first, and then the newest.
fn what_matters_first(files: &mut [&Changed]) {
    files.sort_by_key(|f| {
        let matters = what_it_is(&f.path.to_string_lossy()).is_some_and(|(_, m)| m);
        // False sorts before true, so "not important" goes last.
        (!matters, std::cmp::Reverse(f.when))
    });
}

/// Groups the files that a command changed. The key is the place of the command
/// in `found.ran`.
fn by_command(found: &Found) -> BTreeMap<usize, Vec<&Changed>> {
    let mut all: BTreeMap<usize, Vec<&Changed>> = BTreeMap::new();
    for (file, cause) in &found.files {
        if let Cause::Command(i) = cause {
            all.entry(*i).or_default().push(file);
        }
    }
    all
}

/// Returns the names of the snaps that changed something, sorted and each one
/// once.
fn snaps_in(found: &Found) -> Vec<String> {
    let mut all: Vec<String> = found
        .files
        .iter()
        .filter_map(|(_, cause)| match cause {
            Cause::Snap(app) => Some(app.clone()),
            _ => None,
        })
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Returns the names of the programs that came and of those that went, without
/// what they only need. One that came and went again is in neither.
fn came_and_went(runs: &[Run]) -> (Vec<String>, Vec<String>) {
    let mut last: BTreeMap<String, Act> = BTreeMap::new();
    let mut first: BTreeMap<String, Act> = BTreeMap::new();
    for run in runs {
        for act in [Act::New, Act::Gone] {
            for name in run.named(act) {
                first.entry(name.clone()).or_insert(act);
                last.insert(name, act);
            }
        }
    }
    let only = |act: Act| {
        let fits = last
            .iter()
            .filter(|(name, a)| **a == act && first[*name] == act);
        fits.map(|(name, _)| name.clone()).collect()
    };
    (only(Act::New), only(Act::Gone))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a fixed Friday, so "last week" and "Sunday" have a plain meaning.
    fn friday() -> DateTime<Local> {
        Local.with_ymd_and_hms(2027, 3, 12, 15, 30, 0).unwrap()
    }

    /// Reads test lines of a wanted kind, a tab and a sentence. Returns how
    /// many there are, and a message for each that was read wrongly.
    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (wanted, text) = line.split_once('\t').unwrap();
            let got = match understand_at(text, friday()).map(|wish| wish.about) {
                None => "no",
                Some(About::All) => "all",
                Some(About::Core) => "core",
                Some(About::Programs) => "programs",
                Some(About::Startup) => "startup",
                Some(About::File(_)) => "file",
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    /// The sentences in the test list are each read as the right kind of
    /// question.
    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/changed.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let (many, wrong) = right_of(include_str!("../../../tests/people/changed_unseen.tsv"));
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    /// The words for a time give the right moment, seen from the fixed Friday.
    #[test]
    fn since_when_is_read_from_the_words() {
        let at = |text: &str| match since(&words_of(text), friday()) {
            Some((From::At(at), _)) => at.format("%Y-%m-%d %H:%M").to_string(),
            Some((From::Away, _)) => "away".to_string(),
            Some((From::LastUpdate, _)) => "update".to_string(),
            None => "none".to_string(),
        };
        for (text, wanted) in [
            ("what changed since tuesday", "2027-03-09 00:00"),
            ("what changed since last tuesday", "2027-03-09 00:00"),
            ("what changed since friday", "2027-03-12 00:00"),
            ("what changed since yesterday", "2027-03-11 00:00"),
            ("what changed yesterday", "2027-03-11 00:00"),
            ("what changed today", "2027-03-12 00:00"),
            ("what changed since last week", "2027-03-01 00:00"),
            ("what changed in the last week", "2027-03-05 00:00"),
            ("what changed over the past two weeks", "2027-02-26 00:00"),
            ("what changed in the last 3 days", "2027-03-09 00:00"),
            ("what changed in the last few hours", "2027-03-12 12:30"),
            ("what changed this week", "2027-03-08 00:00"),
            ("what changed since march 3", "2027-03-03 00:00"),
            ("what changed since dec 20", "2026-12-20 00:00"),
            ("what changed overnight", "2027-03-11 18:00"),
            ("what changed while i was away", "away"),
            ("what changed since the last update", "update"),
            ("what changed on this computer", "none"),
        ] {
            assert_eq!(at(text), wanted, "{text}");
        }
    }

    /// A file gets the cause that fits its time, and none when a command was
    /// too long ago.
    #[test]
    fn each_file_gets_the_cause_that_fits_its_time() {
        let log = "Start-Date: 2027-03-10  06:10:00\n\
            Commandline: /usr/bin/unattended-upgrade\n\
            Upgrade: base-files:amd64 (1, 2), curl:amd64 (3, 4)\n\
            End-Date: 2027-03-10  06:11:00\n";
        let runs = upkeep::runs(log);
        assert!(runs[0].by_itself());
        assert_eq!(runs[0].named(Act::Newer), ["base-files", "curl"]);
        let at = |day, h, m, s| Local.with_ymd_and_hms(2027, 3, day, h, m, s).unwrap();
        let line = format!(
            "{}.5 pc sudo[7]: ann : TTY=pts/0 ; PWD=/home/ann ; USER=root ; \
             COMMAND=/usr/bin/nano /etc/hosts",
            at(9, 20, 51, 0).timestamp()
        );
        let ran = [as_root(&line).unwrap()];
        assert_eq!(ran[0].command, "sudo nano /etc/hosts");
        let cause = |path: &str, when| {
            let file = Changed {
                path: path.into(),
                when,
                gone: false,
                new: false,
            };
            cause_of(&file, &runs, &ran)
        };
        assert_eq!(cause("/etc/issue", at(10, 6, 10, 40)), Cause::Packages(0));
        assert_eq!(cause("/etc/hosts", at(9, 20, 58, 0)), Cause::Command(0));
        // Two days later that is no reason any more.
        assert_eq!(cause("/etc/hosts", at(11, 20, 58, 0)), Cause::Unknown);
        let network = cause("/etc/resolv.conf", at(11, 9, 0, 0));
        assert_eq!(network, Cause::Itself("network"));
        let mount = "/etc/systemd/system/snap-firefox-6565.mount";
        assert_eq!(cause(mount, at(11, 9, 0, 0)), Cause::Snap("firefox".into()));
    }
}

// END OF FILE
