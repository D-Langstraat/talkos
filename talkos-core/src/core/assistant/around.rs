//! What surrounds a failure: the files it names with their real rights, and
//! the commands that ran shortly before it.
//!
//! A model knows that /etc belongs to the system, and concludes that nobody
//! may even look there. The folder itself knows better. And what ran two
//! minutes earlier is often the reason: that is on the timeline, with the
//! time, so nobody has to guess.

use crate::t;
use std::path::{Path, PathBuf};

use super::engine::Assistant;
use super::explain::Evidence;
use crate::core::exec::journal::{Place, Record};
use crate::core::exec::safety::{self, Risk};
use crate::core::text::{is_typo_of, shorten};

const MINUTE: i64 = 60_000;
/// How far back the commands go that a model gets to see.
const SHORTLY: i64 = 15 * MINUTE;
/// How far back something is looked for that names the same thing.
const FAR: i64 = 24 * 60 * MINUTE;

/// The files a failed command names, in what it printed or in itself.
fn files_in(record: &Record) -> Vec<PathBuf> {
    let printed = format!("{}\n{}", record.stderr_tail, record.stdout_tail);
    let refused = [
        "no such file",
        "permission denied",
        "not permitted",
        "read-only",
    ];
    let mut names: Vec<String> = Vec::new();
    for line in printed.lines() {
        let low = line.to_lowercase();
        let Some(at) = refused.iter().find_map(|text| low.find(text)) else {
            continue;
        };
        let before = line.get(..at).unwrap_or(line).trim_end_matches([':', ' ']);
        let quoted = before
            .rsplit_once(['\'', '\u{2019}'])
            .and_then(|(rest, _)| rest.rsplit_once(['\'', '\u{2018}']))
            .map(|(_, name)| name);
        let name = quoted.or_else(|| before.rsplit(": ").next());
        names.extend(name.map(|name| name.trim_matches(['"', '\'', ' ']).to_string()));
    }
    let mut files: Vec<PathBuf> = names
        .iter()
        .filter(|name| !name.is_empty() && !name.contains('\n') && name.len() < 300)
        .map(|name| Path::new(&record.cwd).join(name))
        .collect();
    files.dedup();
    files.truncate(2);
    files
}

/// What this account may do with a file or folder, from its owner and mode.
#[cfg(unix)]
fn may(path: &Path) -> Option<(bool, bool, String)> {
    use std::os::unix::fs::MetadataExt;
    let there = std::fs::metadata(path).ok()?;
    let me = std::fs::metadata("/proc/self").ok()?.uid();
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let groups: Vec<u32> = status
        .lines()
        .filter_map(|line| line.strip_prefix("Groups:").or(line.strip_prefix("Gid:")))
        .flat_map(str::split_whitespace)
        .filter_map(|n| n.parse().ok())
        .collect();
    let shift = match () {
        () if there.uid() == me => 6,
        () if groups.contains(&there.gid()) => 3,
        () => 0,
    };
    let mode = there.mode() >> shift;
    let (reads, writes) = (mode & 4 != 0 || me == 0, mode & 2 != 0 || me == 0);
    let owner = if there.uid() == me {
        "you".to_string()
    } else {
        name_of(there.uid())
    };
    Some((reads, writes, owner))
}

#[cfg(unix)]
fn name_of(id: u32) -> String {
    let known = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    known
        .lines()
        .find_map(|line| {
            let mut parts = line.split(':');
            let name = parts.next()?;
            (parts.nth(1)? == id.to_string()).then(|| name.to_string())
        })
        .unwrap_or_else(|| format!("account {id}"))
}

/// The nearest folder above it that is there.
fn folder_that_is_there(path: &Path) -> Option<&Path> {
    path.ancestors().skip(1).find(|folder| folder.is_dir())
}

/// A file as it really is, in a sentence or two: whether it is there, whose it
/// is, and what that means for reading and changing it.
#[cfg(unix)]
pub(super) fn as_it_is(path: &Path) -> Option<String> {
    let shown = path.display();
    if let Some((reads, writes, owner)) = may(path) {
        let what = if path.is_dir() { "folder" } else { "file" };
        let read = if reads {
            t!("around.you_can_read_it")
        } else {
            t!("around.you_cant_read_it_without_sudo")
        };
        let write = if writes {
            "and change it"
        } else {
            "and changing it takes sudo"
        };
        let write = match (reads, writes) {
            (false, false) => "and you can't change it either",
            _ => write,
        };
        let home = match is_home_of(path, &owner) {
            true if owner == "root" => t!("around.its_the_private_folder_of_the"),
            true => t!("around.its_that_accounts_own_folder"),
            false => "",
        };
        return Some(t!(
            "around.the_is_there_and_belongs_to",
            what = what,
            shown = shown,
            owner = owner,
            home = home,
            read = read,
            write = write
        ));
    }
    let folder = folder_that_is_there(path)?;
    let (reads, writes, owner) = may(folder)?;
    let mut text = match path.parent() == Some(folder) {
        true => t!(
            "around.the_folder_is_there_but_isnt",
            folder = folder.display(),
            shown = shown
        ),
        false => t!(
            "around.already_the_folder_for_it_is",
            shown = shown,
            folder = folder.display()
        ),
    };
    text.push_str(match (reads, writes) {
        (_, true) => t!("around.you_can_make_it_yourself_without"),
        (true, false) => t!("around.looking_there_needs_no_sudo_but"),
        (false, false) => t!("around.you_need_sudo_there_even_to"),
    });
    if !writes {
        text.push_str(&t!("around.the_folder_belongs_to", owner = owner));
    }
    Some(text)
}

fn is_home_of(path: &Path, owner: &str) -> bool {
    let accounts = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    accounts.lines().any(|line| {
        let mut parts = line.split(':');
        parts.next() == Some(owner) && parts.nth(4).is_some_and(|home| Path::new(home) == path)
    })
}

/// What looks like it: the same beginning or the same ending.
fn what_looks_like_it(path: &Path) -> Vec<String> {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
        return Vec::new();
    };
    let stem = name.split('.').next().unwrap_or(&name).to_string();
    if stem.chars().count() < 3 {
        return Vec::new();
    }
    let start: String = stem.chars().take(4).collect();
    let mut found: Vec<String> = path
        .parent()
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|other| {
            let other = other.to_lowercase();
            other != name
                && (other.starts_with(&start) || other.contains(&stem) || is_typo_of(&name, &other))
        })
        .collect();
    found.sort();
    found.truncate(3);
    found
}

/// Names that a failure is about: files, programs, services and packages.
fn names_in(record: &Record) -> Vec<String> {
    const EVERYWHERE: &[&str] = &[
        "sudo",
        "apt",
        "apt-get",
        "snap",
        "systemctl",
        "command",
        "not",
        "found",
        "such",
        "file",
        "directory",
        "error",
        "failed",
        "cannot",
        "permission",
        "denied",
        "bash",
        "line",
        "the",
        "and",
        "for",
        "home",
        "usr",
        "bin",
        "etc",
        "var",
        "tmp",
        "install",
        "remove",
        "start",
        "stop",
        "status",
        "restart",
        "unit",
        "service",
        "could",
        "was",
        "with",
        "from",
        "open",
        "access",
        "failure",
        "exit",
        "code",
        "see",
        "try",
        "help",
        "option",
        "more",
        "information",
        "package",
        "echo",
        "cat",
        "root",
        "true",
        "false",
        "null",
        "dev",
    ];
    let mut names: Vec<String> = format!(
        "{} {} {}",
        record.command, record.stderr_tail, record.stdout_tail
    )
    .split(|c: char| c.is_whitespace() || "'\"`\u{2018}\u{2019}:;,()[]<>|&=".contains(c))
    .flat_map(|word| {
        let word = word.trim_matches(['.', '/', '-']);
        // The file, and not every folder above it.
        let last = word.rsplit('/').next().unwrap_or(word);
        [last.trim_end_matches(".service").to_lowercase()]
    })
    .filter(|word| {
        word.chars().count() >= 3
            && word.chars().any(char::is_alphabetic)
            && !EVERYWHERE.contains(&word.as_str())
    })
    .collect();
    names.sort();
    names.dedup();
    names
}

/// Whether a command takes something away, moves it or closes it off. Those
/// are the ones after which something else stops working.
fn takes_something_away(command: &str) -> bool {
    let words: Vec<&str> = command
        .split_whitespace()
        .filter(|w| *w != "sudo" && !w.starts_with('-'))
        .collect();
    let has = |any: &[&str]| words.iter().skip(1).any(|w| any.contains(w));
    match words.first().copied().unwrap_or_default() {
        "rm" | "rmdir" | "mv" | "chmod" | "chown" | "kill" | "pkill" | "killall" | "umount"
        | "truncate" | "shred" | "unlink" | "rename" | "deluser" | "userdel" | "usermod"
        | "gio" => true,
        "apt" | "apt-get" | "snap" | "flatpak" | "pip" | "pip3" | "npm" | "dpkg" | "cargo" => {
            has(&[
                "remove",
                "purge",
                "autoremove",
                "uninstall",
                "full-upgrade",
                "upgrade",
            ]) || command.contains("dpkg -r")
        }
        "systemctl" | "service" => has(&["stop", "disable", "mask", "kill"]),
        "git" => has(&["checkout", "switch", "reset", "stash", "clean", "rm"]),
        "nmcli" | "ip" | "ifconfig" | "rfkill" => {
            has(&["down", "off", "block", "del", "disconnect"])
        }
        "docker" => has(&["stop", "rm", "kill", "down", "prune"]),
        _ => safety::assess(command).risk >= Risk::Destructive,
    }
}

/// The newest command before a failure that took away something it names.
fn possible_cause<'a>(before: &'a [Record], failed: &Record) -> Option<&'a Record> {
    let names = names_in(failed);
    before
        .iter()
        .rev()
        .filter(|record| record.time_utc_ms <= failed.time_utc_ms && !record.failed())
        .filter(|record| record.command != failed.command && takes_something_away(&record.command))
        .find(|record| {
            let theirs = names_in(&Record {
                stdout_tail: String::new(),
                stderr_tail: String::new(),
                ..(*record).clone()
            });
            theirs.iter().any(|name| names.contains(name))
        })
}

/// "2 minutes before"
fn how_long_before(earlier: i64, later: i64) -> String {
    let minutes = (later - earlier) / MINUTE;
    match minutes {
        ..=0 => "less than a minute before".into(),
        1 => "a minute before".into(),
        2..=59 => t!("around.minutes_before", minutes = minutes),
        60..=119 => "an hour before".into(),
        _ => t!("around.hours_before", minutes = minutes / 60),
    }
}

/// The time of the last line that reports trouble, or else of the last line.
/// Logs write it as "2026-12-24T05:41:02", "2026-12-24 05:41:02" or
/// "Dec 24 05:41:02".
pub(super) fn when_it_went_wrong(log: &str) -> Option<i64> {
    use chrono::{Datelike, Local, NaiveDateTime, TimeZone};
    let time_of = |line: &str| -> Option<i64> {
        let start: String = line.chars().take(40).collect();
        let start = start.trim_start_matches(['[', '(', '"', ' ']);
        if let Some(zoned) = start.split_whitespace().next().and_then(|word| {
            chrono::DateTime::parse_from_rfc3339(word.trim_end_matches([']', ':'])).ok()
        }) {
            return Some(zoned.timestamp_millis());
        }
        let year = Local::now().year();
        let naive = start
            .get(..19)
            .and_then(|text| {
                [
                    "%Y-%m-%dT%H:%M:%S",
                    "%Y-%m-%d %H:%M:%S",
                    "%Y/%m/%d %H:%M:%S",
                ]
                .iter()
                .find_map(|form| NaiveDateTime::parse_from_str(text, form).ok())
            })
            .or_else(|| {
                let text = format!("{year} {}", start.get(..15)?);
                NaiveDateTime::parse_from_str(&text, "%Y %b %e %H:%M:%S").ok()
            })?;
        Some(
            Local
                .from_local_datetime(&naive)
                .earliest()?
                .timestamp_millis(),
        )
    };
    let trouble = [
        "error", "fail", "fatal", "critical", "panic", "denied", "segfault",
    ];
    let mut last = None;
    for line in log.lines().rev() {
        let Some(at) = time_of(line) else { continue };
        let low = line.to_lowercase();
        if trouble.iter().any(|word| low.contains(word)) {
            return Some(at);
        }
        last = last.or(Some(at));
    }
    last
}

impl Assistant {
    /// Everything on the timeline between two moments, oldest first.
    fn timeline(&self, from: i64, to: i64) -> Vec<Record> {
        let mut all = self.parts.journal.between(from, to);
        let there = from..=to;
        all.extend(
            self.seen
                .iter()
                .filter(|r| there.contains(&r.time_utc_ms))
                .cloned(),
        );
        all.sort_by_key(|record| record.time_utc_ms);
        all
    }

    /// "At 5:36 AM you ran ..., 2 minutes before. That may be why." Only when
    /// an earlier command took away what this failure is about.
    pub(super) fn what_may_be_why(&self, failed: &Record) -> Option<String> {
        let at = failed.time_utc_ms;
        let before = self.timeline(at - FAR, at);
        let cause = possible_cause(&before, failed)?;
        let who = match cause.place {
            Place::Terminal => "you ran",
            Place::Here => t!("around.i_ran_for_you"),
            Place::Itself => t!("around.i_changed"),
        };
        Some(t!(
            "around.this_at_that_may_be_why",
            cause = sentence_time(&self.when(cause)),
            who = who,
            command = shorten(&cause.command, 80),
            at = how_long_before(cause.time_utc_ms, at),
            failed = self.when(failed)
        ))
    }

    /// What ran shortly before a moment, for a model that explains it.
    pub(super) fn what_ran_before(&self, at: i64, but: Option<&Record>) -> Option<Evidence> {
        let before = self.timeline(at - SHORTLY, at);
        let mut lines: Vec<String> = before
            .iter()
            .filter(|record| Some(*record) != but)
            .rev()
            .take(8)
            .map(|record| {
                let ended = if record.failed() { " (failed)" } else { "" };
                let what = match record.place {
                    Place::Itself => t!("around.talkos_changed"),
                    _ => "$ ",
                };
                format!(
                    "{} {what}{}{ended}",
                    self.when(record),
                    shorten(&record.command, 160)
                )
            })
            .collect();
        lines.reverse();
        (!lines.is_empty()).then(|| {
            Evidence::new(
                "the commands shortly before",
                format!(
                    "{}\nOne of these is a possible cause only when it touches the same thing. Then \
                     give both times and say \"possible\".",
                    lines.join("\n")
                ),
            )
        })
    }

    /// The files it is about, as they really are.
    pub(super) fn files_as_they_are(&self, record: &Record) -> Option<Evidence> {
        let facts: Vec<String> = files_in(record)
            .iter()
            .filter_map(|path| as_it_is(path))
            .collect();
        (!facts.is_empty()).then(|| Evidence::new("the files themselves", facts.join("\n")))
    }

    /// The short reason was on the screen already, and someone asks why. What
    /// it means here, what is there instead, and what to do next.
    pub(super) fn more_than_that(&self, record: &Record) -> Option<String> {
        let files = files_in(record);
        let path = files.first()?;
        let mut text = as_it_is(path)?;
        if !path.exists() {
            let near = what_looks_like_it(path);
            let folder = folder_that_is_there(path)?;
            text.push_str(&match near.as_slice() {
                [] => t!(
                    "around.nothing_in_has_a_name_like",
                    folder = folder.display()
                ),
                [one] => t!("around.what_comes_closest_there_is", one = one),
                some => t!("around.what_comes_closest_there", some = some.join(", ")),
            });
        }
        if let Some(why) = self.what_may_be_why(record) {
            text.push(' ');
            text.push_str(&why);
        }
        Some(text)
    }
}

/// "At 5:36 AM", "Yesterday, 5:36 AM", "On Dec 21, 5:36 AM".
fn sentence_time(when: &str) -> String {
    match when {
        when if when.starts_with("Yesterday") => when.replacen(", ", " at ", 1),
        when if when.contains(',') => t!("around.on", when = when),
        when => t!("around.at", when = when),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::Outcome;

    fn ran(command: &str, minute: i64, says: &str) -> Record {
        let outcome = Outcome {
            exit_code: Some(i32::from(!says.is_empty())),
            stderr: says.into(),
            ..Outcome::default()
        };
        Record {
            time_utc_ms: minute * MINUTE,
            ..Record::new(command, Path::new("/home/sam"), &outcome)
        }
    }

    #[test]
    fn what_took_it_away_may_be_why() {
        for (earlier, failed, says, is_why) in [
            (
                "rm notes.txt",
                "cat notes.txt",
                "cat: notes.txt: No such file or directory",
                true,
            ),
            (
                "sudo apt remove vlc",
                "vlc film.mkv",
                "bash: vlc: command not found",
                true,
            ),
            (
                "sudo systemctl stop nginx.service",
                "curl localhost",
                "curl: (7) Failed to connect to localhost port 80: Connection refused",
                false,
            ),
            (
                "sudo systemctl disable nginx.service",
                "systemctl status nginx",
                "Unit nginx.service is not active",
                true,
            ),
            (
                "mv plans old/plans",
                "ls plans",
                "ls: cannot access 'plans': No such file or directory",
                true,
            ),
            (
                "ls notes.txt",
                "cat notes.txt",
                "cat: notes.txt: No such file or directory",
                false,
            ),
            (
                "rm other.txt",
                "cat notes.txt",
                "cat: notes.txt: No such file or directory",
                false,
            ),
        ] {
            let before = [ran(earlier, 1, ""), ran("echo hello", 2, "")];
            let failed = ran(failed, 3, says);
            let why = possible_cause(&before, &failed);
            assert_eq!(why.is_some(), is_why, "{earlier} then {}", failed.command);
        }
        // One that failed itself took nothing away, and one after it is no cause.
        let failed = ran("cat a.txt", 3, "cat: a.txt: No such file or directory");
        assert!(possible_cause(&[ran("rm a.txt", 1, "no")], &failed).is_none());
        assert!(possible_cause(&[ran("rm a.txt", 9, "")], &failed).is_none());
        assert_eq!(how_long_before(0, 2 * MINUTE), "2 minutes before");
    }

    #[test]
    fn rights_come_from_the_folder_and_not_from_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("taco.conf");
        let text = as_it_is(&missing).unwrap();
        assert!(text.contains("without sudo"), "{text}");
        std::fs::write(&missing, "x").unwrap();
        let text = as_it_is(&missing).unwrap();
        assert!(text.contains("belongs to you"), "{text}");
        std::fs::write(dir.path().join("taco.conf.bak"), "x").unwrap();
        std::fs::write(dir.path().join("burrito"), "x").unwrap();
        assert_eq!(what_looks_like_it(&missing), ["taco.conf.bak"]);
        let failed = ran(
            "cat /etc/x.conf",
            1,
            "cat: /etc/x.conf: No such file or directory",
        );
        assert_eq!(files_in(&failed), [PathBuf::from("/etc/x.conf")]);
        let failed = ran(
            "ls plans",
            1,
            "ls: cannot access 'my plans': No such file or directory",
        );
        assert_eq!(files_in(&failed), [PathBuf::from("/home/sam/my plans")]);
    }

    #[test]
    fn a_log_says_when_it_went_wrong() {
        use chrono::{Local, TimeZone};
        let at = |hour, minute| {
            Local
                .with_ymd_and_hms(2026, 12, 24, hour, minute, 0)
                .unwrap()
                .timestamp_millis()
        };
        let log =
            "2026-12-24 05:41:00 start\n2026-12-24 05:42:00 ERROR no disk\n2026-12-24 05:43:00 bye";
        assert_eq!(when_it_went_wrong(log), Some(at(5, 42)));
        assert_eq!(
            when_it_went_wrong("2026-12-24T06:10:00 all fine"),
            Some(at(6, 10))
        );
        assert!(when_it_went_wrong("Dec 24 05:41:02 box kernel: usb failed").is_some());
        assert_eq!(when_it_went_wrong("no time here"), None);
    }
}
