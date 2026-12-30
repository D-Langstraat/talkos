// ============================================================================
// File: talkos-core/src/core/assistant/earlier.rs
// Module: Earlier Commands (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Ctrl+R: the commands that ran before, narrowed down with every letter. The
// service calls this while somebody types in that search.
//
//   - Few letters are enough, and what somebody remembers about a command
//     counts too: "ffmpeg videos october", "ssh failed".
//   - What is listed: commands that were typed by hand or ran in a terminal,
//     and not those that Paco ran on his own way to something.
// ============================================================================

use chrono::{DateTime, Local, TimeZone};
use std::collections::BTreeSet;
use std::path::Path;

use super::matches::{Match, Matches};
use super::said_at;
use crate::core::exec::journal::{Place, Record};
use crate::core::paths;
use crate::core::text::shorten;
use crate::t;

/// So many are shown at most, because nobody looks through more.
const MOST: usize = 50;
/// A longer command is cut to so many letters in the list. What is run stays
/// whole.
const LONGEST: usize = 160;

/// Finds the commands that fit what was typed, the newest first. Each command
/// comes once, with the last time it ran.
///
/// `ran` is the journal, oldest first. `counts_to_24` says how times are
/// written. Every word of `typed` has to stand somewhere in the command, in
/// its folder, in how it ended or in its date.
pub fn find(typed: &str, ran: &[Record], now: DateTime<Local>, counts_to_24: bool) -> Matches {
    let wanted: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for record in ran.iter().rev() {
        // What he ran on the way to something else says them nothing.
        let command = match (&record.by_hand, record.place) {
            (Some(line), _) => line.trim(),
            (None, Place::Terminal) => record.command.trim(),
            _ => continue,
        };
        if command.is_empty() || found.len() == MOST || seen.contains(command) {
            continue;
        }
        let about = about(record, now, counts_to_24);
        let month = Local
            .timestamp_millis_opt(record.time_utc_ms)
            .single()
            .map_or_else(String::new, |at| at.format("%B %Y").to_string());
        let all = [command, &about, &month].join(" ").to_lowercase();
        if wanted.iter().all(|word| all.contains(word)) {
            seen.insert(command);
            found.push(Match {
                label: shorten(&command.replace('\n', " "), LONGEST),
                kind: about,
                say: command.to_string(),
            });
        }
    }
    Matches {
        typed: typed.to_string(),
        sure: !found.is_empty(),
        found,
    }
}

/// Returns the line under a command: "failed, in ~/Videos, Oct 3, 9:06 AM".
fn about(record: &Record, now: DateTime<Local>, counts_to_24: bool) -> String {
    let when = said_at::beside(record.time_utc_ms / 1000, now, counts_to_24);
    let folder = paths::friendly(Path::new(&record.cwd));
    match record.failed() {
        true => t!("earlier.failed", folder = folder, when = when),
        false => t!("earlier.went_well", folder = folder, when = when),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes the record of a command that was typed by hand in October 2026.
    fn ran(command: &str, folder: &str, day: u32, code: i32) -> Record {
        let at = Local.with_ymd_and_hms(2026, 10, day, 21, 6, 0).unwrap();
        Record {
            time_utc_ms: at.timestamp_millis(),
            command: command.into(),
            cwd: folder.into(),
            exit_code: Some(code),
            timed_out: false,
            duration_ms: 5,
            stdout_tail: String::new(),
            stderr_tail: String::new(),
            place: Place::Here,
            typed: None,
            by_hand: Some(command.into()),
        }
    }

    /// Proves that letters, folder, month and outcome find a command, that each
    /// one comes once, and that Paco's own commands stay out.
    #[test]
    fn a_few_letters_or_what_is_remembered_finds_it() {
        let all = [
            ran("ffmpeg -i a.mkv -c copy a.mp4", "/srv/Videos", 1, 0),
            ran("ls", "/srv", 1, 0),
            ran("ssh garden", "/srv", 2, 255),
            ran("ls", "/srv/Videos", 3, 0),
            Record {
                by_hand: None,
                ..ran("gio open /srv", "/srv", 4, 0)
            },
        ];
        let now = Local.with_ymd_and_hms(2026, 12, 23, 9, 0, 0).unwrap();
        let look = |typed: &str| -> Vec<String> {
            let found = find(typed, &all, now, true).found;
            found.into_iter().map(|one| one.say).collect()
        };
        assert_eq!(
            look(""),
            ["ls", "ssh garden", "ffmpeg -i a.mkv -c copy a.mp4"]
        );
        assert_eq!(look("ff cop"), ["ffmpeg -i a.mkv -c copy a.mp4"]);
        assert_eq!(look("ffmpeg videos october").len(), 1);
        assert_eq!(look("failed"), ["ssh garden"]);
        assert!(look("docker").is_empty());
        let kind = &find("garden", &all, now, true).found[0].kind;
        assert_eq!(kind, "failed, in /srv, Oct 2, 21:06");
    }
}

// END OF FILE
