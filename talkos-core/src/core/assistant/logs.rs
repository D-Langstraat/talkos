//! What a log says, with the verdict first.
//!
//! Every healthy computer writes errors that mean nothing. Someone who sees
//! five of them wants to know one thing: is something wrong? So the lines that
//! are known are told in a sentence each, a line about a command is matched to
//! that command, and a line that isn't known is called just that.

use crate::t;
use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};

use crate::core::exec::journal::Record;
use crate::core::text::shorten;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub at: Option<DateTime<Local>>,
    /// The program that wrote it.
    pub who: String,
    pub says: String,
    pub line: String,
}

/// What one or more lines come to.
#[derive(Debug, Clone, PartialEq)]
struct Finding {
    matters: bool,
    says: String,
    count: usize,
    last: Option<DateTime<Local>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Verdict {
    pub text: String,
    pub matters: bool,
    /// Lines that nobody wrote a sentence for.
    pub unknown: Vec<String>,
}

/// The lines of a log. `None` when most of the text is something else.
pub(super) fn read(text: &str, now: DateTime<Local>) -> Option<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut others = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match entry(line, now) {
            Some(entry) => entries.push(entry),
            // A long line that was broken in two, or said more under it.
            None if !entries.is_empty() => {
                if let Some(last) = entries.last_mut() {
                    last.says.push(' ');
                    last.says.push_str(line.trim());
                }
                others += 1;
            }
            None => others += 1,
        }
    }
    (!entries.is_empty() && others <= entries.len()).then_some(entries)
}

/// One line without a time, copied from somewhere: "kernel: ata1.00: ...".
/// `None` when no sentence was written for it.
pub(super) fn known_line(line: &str, commands: &[Record]) -> Option<Entry> {
    let line = line.trim();
    let (who, says) = match line.split_once(": ") {
        Some((who, says)) if !who.contains(' ') && who == "kernel" => (who, says),
        _ => ("kernel", line),
    };
    let entry = Entry {
        at: None,
        who: who.to_string(),
        says: says.trim().to_string(),
        line: line.to_string(),
    };
    meaning(&entry, commands).is_some().then_some(entry)
}

/// "Dec 24 07:08:38 garden sudo[168]: conversation failed", the same with a
/// date like 2026-12-24T07:08:38, or "[   12.345] usb 1-1: ...".
fn entry(line: &str, now: DateTime<Local>) -> Option<Entry> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('[') {
        let (seconds, says) = rest.split_once(']')?;
        seconds.trim().parse::<f64>().ok()?;
        return Some(Entry {
            at: None,
            who: "kernel".into(),
            says: says.trim().to_string(),
            line: line.to_string(),
        });
    }
    let (at, rest) = time_at_the_start(line, now)?;
    let (_host, rest) = rest.split_once(' ')?;
    let (who, says) = rest.split_once(": ")?;
    if who.len() > 60 || who.split_whitespace().count() > 3 {
        return None;
    }
    let who = who.split(['[', ']', '(']).next().unwrap_or(who).trim();
    Some(Entry {
        at: Some(at),
        who: who.to_string(),
        says: says.trim().to_string(),
        line: line.to_string(),
    })
}

fn time_at_the_start(line: &str, now: DateTime<Local>) -> Option<(DateTime<Local>, &str)> {
    let first = line.split(' ').next()?;
    if first.len() >= 19 && first.as_bytes().get(10) == Some(&b'T') {
        let day = NaiveDateTime::parse_from_str(first.get(..19)?, "%Y-%m-%dT%H:%M:%S").ok()?;
        let rest = line.get(first.len()..)?.trim_start();
        return Some((Local.from_local_datetime(&day).earliest()?, rest));
    }
    let clock = line.get(7..15)?;
    let time = NaiveTime::parse_from_str(clock, "%H:%M:%S").ok()?;
    let day = line.get(..6)?;
    // No year is written, so it is the last time that day came by.
    let date = |year: i32| NaiveDate::parse_from_str(&format!("{year} {day}"), "%Y %b %e").ok();
    let date = date(now.year())
        .filter(|d| *d <= now.date_naive().succ_opt().unwrap_or(*d))
        .or_else(|| date(now.year() - 1))?;
    let at = Local.from_local_datetime(&date.and_time(time)).earliest()?;
    Some((at, line.get(15..)?.trim_start()))
}

/// What this line means, and whether anyone should care. `None` when I don't
/// know it.
fn meaning(entry: &Entry, commands: &[Record]) -> Option<(bool, String)> {
    let says = entry.says.to_lowercase();
    let who = entry.who.to_lowercase();
    let has = |any: &[&str]| any.iter().any(|part| says.contains(part));
    let harmless = |text: &str| Some((false, text.to_string()));
    let matters = |text: String| Some((true, text));

    let disc = has(&["sr0", "sr1", "/dev/cdrom", "fd0"]);
    if disc
        && has(&[
            "can't open blockdev",
            "no medium",
            "not ready",
            "i/o error",
            "medium not present",
        ])
    {
        return harmless(t!("logs.the_disc_drive_is_empty"));
    }
    if has(&[
        "i/o error",
        "medium error",
        "unrecovered read error",
        "critical target error",
        "failed command: read",
        "failed command: write",
    ]) {
        return matters(match device(&entry.says) {
            Some(disk) => t!("logs.the_disk_couldnt_read_or_write", disk = disk),
            None => t!("logs.a_disk_couldnt_read_or_write").into(),
        });
    }
    if has(&[
        "ext4-fs error",
        "btrfs error",
        "btrfs critical",
        "xfs (",
        "structure needs cleaning",
    ]) && has(&["error", "corrupt", "critical", "cleaning"])
    {
        return matters(t!("logs.the_file_system_on_a_disk").into());
    }
    if has(&["out of memory: killed", "oom-kill", "killed process"]) {
        return matters(match between(&entry.says, "(", ")") {
            Some(name) => t!("logs.memory_ran_out_and_was_closed", name = name),
            None => t!("logs.memory_ran_out_and_a_program").into(),
        });
    }
    if has(&["no space left on device"]) {
        return matters(t!("logs.a_disk_is_full").into());
    }
    if has(&[
        "temperature above threshold",
        "critical temperature",
        "thermal shutdown",
    ]) {
        return matters(t!("logs.the_processor_got_too_hot_and").into());
    }
    if who.starts_with("smartd") && has(&["failed", "failure", "prefail", "uncorrectable"]) {
        return matters(t!("logs.a_disk_says_about_itself_that").into());
    }
    if has(&["segfault at", "dumped core", "general protection fault"]) {
        let name = match between(&entry.says, "(", ")") {
            Some(name) if says.contains("dumped core") => name.to_string(),
            // "mpv[4711]: segfault at 0", when the start was copied too.
            _ => match entry.says.split_once('[') {
                Some((name, _)) if !name.contains(' ') => name.to_string(),
                _ => t!("logs.a_program").to_string(),
            },
        };
        return matters(t!("logs.crashed", name = shorten(&name, 40)));
    }
    if who.starts_with("sshd")
        && has(&["failed password", "invalid user", "authentication failure"])
    {
        return matters(t!("logs.someone_tried_to_sign_in_from").into());
    }

    if who == "sudo" || says.contains("(sudo:auth)") {
        let gave_none = has(&[
            "conversation failed",
            "could not identify password",
            "timed out",
        ]);
        if gave_none || has(&["authentication failure", "incorrect password"]) {
            let command = entry.at.and_then(|at| asked_by(at, commands));
            let what = match gave_none {
                true => "waited for your password, didn't get it and gave up. Nothing changed",
                false => "got a wrong password",
            };
            return Some((
                false,
                match command {
                    Some(command) => format!("\"{}\" {what}.", shorten(command, 60)),
                    None => t!("logs.a_command_with_sudo", what = what),
                },
            ));
        }
    }
    if has(&["gkr-pam: unable to locate daemon control file"]) {
        return harmless(t!("logs.your_saved_passwords_werent_open_yet"));
    }
    if who == "systemd" && has(&["failed to start app-"]) && has(&["autostart", ".scope"]) {
        return harmless(t!("logs.a_small_helper_that_starts_when"));
    }
    if has(&[
        "acpi bios error",
        "acpi error",
        "ae_not_found",
        "ae_already_exists",
    ]) {
        return harmless(t!("logs.the_maker_of_this_computer_left"));
    }
    if has(&["vmwgfx", "piix4_smbus", "vmw_"]) {
        return harmless(t!("logs.a_part_that_a_virtual_machine"));
    }
    if who.starts_with("bluetoothd")
        && has(&[
            "sap-server",
            "sap driver",
            "not permitted",
            "default system config",
        ])
    {
        return harmless(t!("logs.bluetooth_looked_for_a_phone_feature"));
    }
    if has(&[
        "cpu bug present",
        "smt on, l1d",
        "sgx disabled by bios",
        "vulnerable to",
    ]) {
        return harmless(t!("logs.a_known_weakness_of_this_kind"));
    }
    if has(&["-critical **", "-warning **", "assertion '"]) {
        return harmless(t!("logs.an_app_left_a_note_for"));
    }
    if who == "systemd" && has(&["failed to start ", "failed with result"]) {
        let name = after(&entry.says, "Failed to start ")
            .or_else(|| entry.says.split(':').next().map(str::to_string))?;
        let name = name
            .split(" - ")
            .last()
            .unwrap_or(&name)
            .trim_end_matches('.');
        return matters(t!("logs.didnt_start", name = shorten(name, 60)));
    }
    None
}

/// The command with `sudo` that ended or waited at that moment.
fn asked_by(at: DateTime<Local>, commands: &[Record]) -> Option<&str> {
    const NEAR: i64 = 10_000;
    let at = at.timestamp_millis();
    commands
        .iter()
        .rev()
        .filter(|r| r.command.contains("sudo"))
        .find(|r| {
            let began = r.time_utc_ms - r.duration_ms as i64;
            (began - NEAR..=r.time_utc_ms + NEAR).contains(&at)
        })
        .map(|r| r.command.as_str())
}

fn device(says: &str) -> Option<String> {
    says.split(|c: char| !(c.is_alphanumeric() || c == '/'))
        .map(|w| w.trim_start_matches("/dev/"))
        .find(|w| {
            let number = |rest: &str| rest.starts_with(|c: char| c.is_ascii_digit());
            w.len() == 3 && w.starts_with("sd")
                || w.len() == 4 && w.starts_with("sd") && w.ends_with(|c: char| c.is_ascii_digit())
                || w.strip_prefix("nvme").is_some_and(number)
                || w.strip_prefix("mmcblk").is_some_and(number)
        })
        .map(str::to_string)
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(from)?;
    rest.split_once(to).map(|(inside, _)| inside)
}

fn after(text: &str, start: &str) -> Option<String> {
    text.split_once(start).map(|(_, rest)| rest.to_string())
}

/// Is something wrong, and what is each line about?
pub(super) fn verdict(
    entries: &[Entry],
    commands: &[Record],
    clock: &dyn Fn(DateTime<Local>) -> String,
) -> Verdict {
    let mut found: Vec<Finding> = Vec::new();
    let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries {
        match meaning(entry, commands) {
            Some((matters, says)) => match found.iter_mut().find(|f| f.says == says) {
                Some(before) => {
                    before.count += 1;
                    before.last = entry.at.max(before.last);
                }
                None => found.push(Finding {
                    matters,
                    says,
                    count: 1,
                    last: entry.at,
                }),
            },
            None => *unknown.entry(entry.line.clone()).or_default() += 1,
        }
    }
    let serious = found.iter().filter(|f| f.matters).count();
    let not_known = unknown.len();
    let first = match (serious, not_known) {
        (0, 0) => t!("logs.nothing_is_wrong_here").to_string(),
        (0, 1) if found.is_empty() => t!("logs.i_dont_know_this_line_so").into(),
        (0, 1) => t!("logs.nothing_i_know_here_is_a").into(),
        (0, n) if found.is_empty() => {
            t!("logs.i_dont_know_any_of_these", count = n)
        }
        (0, n) => t!("logs.nothing_i_know_here_is_a_2", count = n),
        (1, _) => t!("logs.one_thing_here_matters").into(),
        (n, _) => t!("logs.things_here_matter", count = n),
    };
    // What matters comes first, and otherwise the order they happened in.
    found.sort_by_key(|f| !f.matters);
    let mut lines = vec![first];
    let rest = serious > 0 && serious < found.len();
    let mut said_rest = false;
    for finding in &found {
        if rest && !finding.matters && !said_rest {
            lines.push(t!("logs.the_rest_is_harmless").into());
            said_rest = true;
        }
        let times = match finding.count {
            1 => String::new(),
            2 => "twice".into(),
            n => t!("logs.times", count = n),
        };
        let last = finding.last.map(clock).unwrap_or_default();
        let when = match (times.is_empty(), last.is_empty()) {
            (true, true) => String::new(),
            (true, false) => format!(" ({last})"),
            (false, true) => format!(" ({times})"),
            (false, false) => t!("logs.last", times = times, last = last),
        };
        lines.push(format!("- {}{when}", finding.says));
    }
    if serious > 0 && not_known > 0 {
        lines.push(match not_known {
            1 => t!("logs.one_line_i_dont_know").to_string(),
            n => t!("logs.lines_i_dont_know", count = n),
        });
    }
    Verdict {
        text: lines.join("\n"),
        matters: serious > 0,
        unknown: unknown.into_keys().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::Outcome;
    use std::path::Path;

    fn now() -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 3, 5, 9, 0, 0).unwrap()
    }

    fn says(log: &str, commands: &[Record]) -> Verdict {
        let entries = read(log, now()).unwrap();
        verdict(&entries, commands, &|at| at.format("%H:%M").to_string())
    }

    #[test]
    fn a_healthy_computer_is_called_that() {
        let mut waited = Record::new(
            "sudo ls /srv",
            Path::new("/"),
            &Outcome {
                exit_code: Some(1),
                duration_ms: 300_000,
                ..Outcome::default()
            },
        );
        let at = Local.with_ymd_and_hms(2026, 3, 5, 7, 8, 39).unwrap();
        waited.time_utc_ms = at.timestamp_millis();
        let log = "Mar 04 21:22:45 orchard kernel: /dev/sr0: Can't open blockdev\n\
            Mar 05 05:30:36 orchard gdm-password][107]: gkr-pam: unable to locate daemon control file\n\
            Mar 05 05:30:37 orchard systemd[36]: Failed to start app-gnome-helper\\x2dautostart-112.scope - Application launched by gnome-session-\n\
            service.\n\
            Mar 05 07:08:38 orchard sudo[168]: pam_unix(sudo:auth): conversation failed\n\
            Mar 05 07:08:38 orchard sudo[168]: pam_unix(sudo:auth): auth could not identify password for [ines]";
        let got = says(log, &[waited]);
        assert!(!got.matters && got.unknown.is_empty(), "{got:?}");
        assert!(
            got.text.starts_with("Nothing is wrong here."),
            "{}",
            got.text
        );
        assert!(
            got.text
                .contains("\"sudo ls /srv\" waited for your password"),
            "{}",
            got.text
        );
        assert!(got.text.contains("twice, last 07:08"), "{}", got.text);
    }

    #[test]
    fn the_one_that_matters_comes_first() {
        for (line, word) in [
            (
                "kernel: blk_update_request: I/O error, dev sdb, sector 2048",
                "sdb",
            ),
            (
                "kernel: Out of memory: Killed process 412 (painter) total-vm:1kB",
                "painter",
            ),
            (
                "systemd[1]: Failed to start harbor.service - Harbor lights.",
                "Harbor lights",
            ),
            (
                "systemd-coredump[9]: Process 77 (weaver) of user 1000 dumped core.",
                "weaver",
            ),
            (
                "kernel: CPU3: Core temperature above threshold, cpu clock throttled",
                "hot",
            ),
        ] {
            let log = format!(
                "Mar 05 06:00:00 orchard kernel: /dev/sr0: Can't open blockdev\n\
                 Mar 05 06:10:00 orchard {line}"
            );
            let got = says(&log, &[]);
            assert!(got.matters, "{line}");
            let lines: Vec<&str> = got.text.lines().collect();
            assert_eq!(lines[0], "One thing here matters.");
            assert!(lines[1].contains(word), "{}", got.text);
        }
    }

    #[test]
    fn what_it_does_not_know_it_says() {
        let got = says(
            "2026-03-05T06:00:00+01:00 orchard gardend[4]: valve 9 answers with 17",
            &[],
        );
        assert_eq!(got.unknown.len(), 1);
        assert!(got.text.contains("don't know"), "{}", got.text);
        assert_eq!(read("milk\neggs\nbread", now()), None);
        assert_eq!(
            read(
                "total 12\ndrwxr-xr-x 2 ines ines 4096 Mar  5 06:00 a",
                now()
            ),
            None
        );
    }
}
