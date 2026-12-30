// ============================================================================
// File: talkos-core/src/core/assistant/update_rows.rs
// Module: Update Rows (what gets updated by itself)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What gets newer or tidied up by itself, each on its own: TalkOS with the
// system under it, snap apps, flatpak apps, what updates leave behind, and
// the programs inside the hardware.
//
//   - This file knows how people say it, and what of it is on this computer.
//     When it runs is in housekeeping.rs.
//   - The name comes from the settings, where each part has a row.
//   - Looking changes nothing on the computer. The one thing that is kept is
//     whether the hardware can be updated.
// ============================================================================

use super::engine::Assistant;
use super::everyday::together;
use super::housekeeping::{by_itself, Wish};
use crate::core::settings::Housekeeping;
use crate::t;
use chrono::{Local, NaiveDate, TimeDelta};

/// One part of the computer that is updated or tidied up by itself, or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Ubuntu, TalkOS and every app that came as a package.
    System,
    /// Apps in the snap format.
    Snaps,
    /// Apps in the flatpak format.
    Flatpaks,
    /// Removing the packages that nothing needs after an update.
    CleanUp,
    /// The programs inside the hardware, such as the BIOS.
    Firmware,
}

/// What "updates" are when nobody says which. Tidying up is no update, and
/// firmware always asks.
pub(super) const UPDATES: [Part; 3] = [Part::System, Part::Snaps, Part::Flatpaks];

/// Which of the parts a sentence is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Which {
    /// All updates.
    All,
    /// Just the named ones. The others stay as they are.
    These(Vec<Part>),
    /// These, and nothing else by itself.
    Only(Vec<Part>),
    /// All updates except the named ones.
    AllBut(Vec<Part>),
}

/// Words that say that something gets newer.
const UPDATE: &[&str] = &[
    "update",
    "updates",
    "updating",
    "updated",
    "upgrade",
    "upgrades",
    "upgrading",
    "refresh",
    "refreshing",
];

// ============================================================================
// Internal Helpers: Reading a Sentence
// ============================================================================

/// Returns the parts that someone names, in the order of the rows.
///
/// The word "system" is used for many things, so it only counts when `only` is
/// true: after "only", "just" or "except".
fn named(words: &[&str], only: bool) -> Vec<Part> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let mut parts = Vec::new();
    if has(&["talkos", "ubuntu"]) || only && has(&["system"]) {
        parts.push(Part::System);
    }
    if has(&["snap", "snaps"]) {
        parts.push(Part::Snaps);
    }
    if has(&["flatpak", "flatpaks"]) {
        parts.push(Part::Flatpaks);
    }
    let tidies = has(&["clean", "cleanup", "cleaning", "tidy", "tidying"]);
    if tidies && has(&["after"]) && has(UPDATE) && !has(&["and"]) {
        parts.push(Part::CleanUp);
    }
    if has(&["firmware", "bios", "uefi"]) {
        parts.push(Part::Firmware);
    }
    parts
}

/// Returns the time in a sentence as minutes: 15 for "15 minutes", 30 for
/// "half an hour". `None` without one, or when it is over twelve hours.
fn how_long(words: &[&str]) -> Option<u32> {
    for (at, word) in words.iter().enumerate() {
        let unit = match word.trim_end_matches('s') {
            "min" | "minute" => 1,
            "hour" | "hr" => 60,
            _ => continue,
        };
        // Returns the word that stands `back` places before the unit, or ""
        // when there is none.
        let before = |back: usize| at.checked_sub(back).map_or("", |at| words[at]);
        let count = match before(1) {
            "an" | "a" if before(2) == "half" => return Some(unit / 2),
            "half" => return Some(unit / 2),
            "an" | "a" | "one" => 1,
            "two" => 2,
            "three" => 3,
            "five" => 5,
            "ten" => 10,
            "fifteen" => 15,
            "twenty" => 20,
            "thirty" => 30,
            "forty" => 40,
            "sixty" => 60,
            number => number.parse().ok()?,
        };
        return Some(count * unit).filter(|minutes| (1..=720).contains(minutes));
    }
    None
}

/// Returns the minutes that someone wants to count as being away: "away means
/// 15 minutes", "wait 20 minutes before you update". `None` for anything else,
/// such as a reminder.
fn away(words: &[&str]) -> Option<u32> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let gone = has(&["away", "gone", "idle", "untouched"]);
    let is_set = has(&["means", "mean", "count", "counts", "counted"]);
    let since = words
        .windows(2)
        .any(|two| ["away", "gone"].contains(&two[0]) && ["after", "for"].contains(&two[1]));
    let waits = has(UPDATE) && (gone || has(&["wait"]) && has(&["before", "with"]));
    let else_ = has(&[
        "remind", "timer", "tell", "alarm", "wake", "restart", "again",
    ]);
    if else_ || !(gone && (is_set || since) || waits) {
        return None;
    }
    how_long(words)
}

/// Whether the sentence asks which updates are waiting, such as "what would be
/// updated?". `words` must not be empty.
fn asks_what_waits(words: &[&str]) -> bool {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    ["what", "whats", "which"].contains(&words[0])
        && has(UPDATE)
        && has(&[
            "would",
            "waiting",
            "waits",
            "wait",
            "ready",
            "available",
            "pending",
        ])
        && !has(&["if", "happen", "why", "changed", "break"])
        && words.len() <= 9
}

// ============================================================================
// Public API: Reading a Sentence
// ============================================================================

/// Returns what a sentence wants from the updates that run by themselves.
///
/// `low` is the sentence in small letters without apostrophes, and `words` its
/// words without signs. There has to be at least one. `None` when it is about
/// something else, such as one app.
pub(super) fn understand(low: &str, words: &[&str]) -> Option<Wish> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if has(&["remind", "timer", "alarm", "snapshot"]) || words.len() > 16 {
        return None;
    }
    if asks_what_waits(words) {
        return Some(Wish::WhatWaits);
    }
    if let Some(minutes) = away(words) {
        return Some(Wish::Away(minutes));
    }
    // What comes after "except" stays as it is.
    let but = words
        .iter()
        .position(|w| ["except", "besides", "excluding"].contains(w))
        .or_else(|| {
            let two = words.windows(2).position(|two| {
                [["but", "not"], ["apart", "from"], ["other", "than"]].contains(&[two[0], two[1]])
            });
            two.or_else(|| {
                words
                    .windows(2)
                    .position(|two| two == ["everything", "but"])
            })
        });
    // From here on, `has` looks only at the part before "except".
    let (told, spared) = words.split_at(but.unwrap_or(words.len()));
    let spared = named(spared, true);
    let has = |any: &[&str]| told.iter().any(|w| any.contains(w));
    let only = has(&["only", "just"]);
    let parts = named(told, only);
    if parts.is_empty() && spared.is_empty() {
        return None;
    }
    // About one app, or about the shop.
    if has(&[
        "install",
        "remove",
        "uninstall",
        "open",
        "store",
        "find",
        "search",
        "called",
        "write",
        "folder",
        "file",
        "window",
    ]) {
        return None;
    }
    let asks = [
        "do", "does", "are", "is", "who", "when", "how", "did", "what", "why", "will", "which",
        "can", "should",
    ]
    .contains(&words[0]);
    let updates = has(UPDATE) || low.contains("up to date");
    if asks {
        let about_him = has(&["you", "automatic", "automatically", "themselves", "itself"]);
        return (updates && about_him && words[0] != "can").then_some(Wish::HowIsIt);
    }
    let touches = has(&["touch", "touching", "alone", "bother"]);
    if !updates && !touches && !(has(&["new", "newer"]) && parts == [Part::Firmware]) {
        return None;
    }
    // The order below matters. "Never without asking" has a no in it and still
    // means "ask first", so that is looked at before a plain no.
    let no = has(&["never", "dont", "stop", "no", "not", "quit"]) || touches && has(&["alone"]);
    let first = has(&["ask", "check"]) && has(&["me", "before", "first"])
        || has(&["tell", "let"]) && has(&["me"]) && has(&["when", "know", "about"]);
    let unasked = low.contains("without asking");
    let how = if no && unasked || first && !unasked && !has(&["never", "stop"]) {
        Housekeeping::AskFirst
    } else if no {
        Housekeeping::Off
    } else if has(&["let"]) && has(&["themselves", "own"]) {
        return (parts == [Part::Snaps]).then_some(Wish::Themselves);
    } else if by_itself(low) {
        Housekeeping::EveryDay
    } else {
        // An order for now. The system has ways of its own to be updated.
        let now = !parts.is_empty()
            && parts
                .iter()
                .all(|part| [Part::Snaps, Part::Flatpaks].contains(part));
        return (now && !touches && spared.is_empty()).then_some(Wish::Now(parts));
    };
    let which = if !spared.is_empty() {
        Which::AllBut(spared)
    } else if only && how == Housekeeping::EveryDay {
        Which::Only(parts)
    } else {
        Which::These(parts)
    };
    Some(Wish::Set(which, how))
}

// ============================================================================
// Integration Points
// ============================================================================

/// What of it is on this computer.
///
/// Made anew each time by `what_gets_updated`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct There {
    /// At least one snap app is installed.
    pub snaps: bool,
    /// The system updates snap apps by itself, until someone holds that.
    pub held: bool,
    /// At least one flatpak app is installed.
    pub flatpaks: bool,
    /// A part of this hardware can be updated from here.
    pub firmware: bool,
}

// The folders of both kinds say whether there is any. Asking the programs
// themselves takes seconds, and the settings menu waits for this.
pub(super) const LOOK: &str = "# what gets updated
some() { for one in \"$@\"; do [ -e \"$one\" ] && echo 1 && return; done; echo 0; }
if command -v snap >/dev/null 2>&1; then
    snaps=$(some /snap/*/current)
    echo \"snaps $snaps\"
    [ \"$snaps\" = 1 ] && snap refresh --time 2>/dev/null | grep -q '^hold:' && echo held
fi
command -v flatpak >/dev/null 2>&1 &&
    echo \"flatpaks $(some /var/lib/flatpak/app/* ~/.local/share/flatpak/app/*)\"
command -v fwupdmgr >/dev/null 2>&1 && echo fwupd
true";

/// The name under which it is remembered whether any part of this hardware can
/// get something newer from here. It takes a moment to find out, so it is kept
/// for a month: hardware gets plugged in.
const FIRMWARE: &str = "firmware can be updated here";
/// Asks the firmware service for all devices as JSON, for at most 20 seconds.
const CAN_FIRMWARE: &str = "timeout 20 fwupdmgr get-devices --json 2>/dev/null";

impl Part {
    /// Returns the translated name of the part, for the middle of a sentence.
    pub(super) fn in_words(self) -> &'static str {
        match self {
            Self::System => t!("updates.talkos"),
            Self::Snaps => t!("updates.your_snap_apps"),
            Self::Flatpaks => t!("updates.your_flatpak_apps"),
            Self::CleanUp => t!("updates.what_they_leave"),
            Self::Firmware => t!("updates.the_firmware"),
        }
    }
}

/// Returns the names of several parts as one list for a sentence.
pub(super) fn in_words(parts: &[Part]) -> String {
    let all: Vec<String> = parts.iter().map(|p| p.in_words().to_string()).collect();
    together(&all)
}

impl There {
    /// Whether the part is on this computer. The system and its leftovers
    /// always are.
    pub(super) fn has(self, part: Part) -> bool {
        match part {
            Part::System | Part::CleanUp => true,
            Part::Snaps => self.snaps,
            Part::Flatpaks => self.flatpaks,
            Part::Firmware => self.firmware,
        }
    }
}

/// Returns the command that prints what waits for this part. It may ask the
/// store for that first. `None` for a part that has no such list.
fn list_of_updates(part: Part) -> Option<&'static str> {
    match part {
        Part::System => Some("apt list --upgradable 2>/dev/null"),
        Part::Snaps => Some("snap refresh --list 2>/dev/null"),
        Part::Flatpaks => Some("flatpak remote-ls --updates --app --columns=name 2>/dev/null"),
        Part::CleanUp | Part::Firmware => None,
    }
}

impl Assistant {
    /// Returns the commands whose output the hello needs to say something about
    /// updates: one for each part that is set to ask first.
    pub(super) fn looks_for_updates(&self) -> Vec<String> {
        let paco = &self.settings.paco;
        let parts = [
            (paco.housekeeping, Part::System),
            (paco.snaps, Part::Snaps),
            (paco.flatpaks, Part::Flatpaks),
        ];
        let asks = parts
            .into_iter()
            .filter(|(how, _)| *how == Housekeeping::AskFirst)
            .filter_map(|(_, part)| list_of_updates(part));
        let left = (paco.clean_up == Housekeeping::AskFirst).then_some(super::upkeep::LEFT_OVER);
        asks.chain(left).map(str::to_string).collect()
    }

    /// Looks which of the parts are on this computer. The hardware counts only
    /// if it was looked at before, see `look_at_the_hardware`.
    pub(super) fn what_gets_updated(&self) -> There {
        let said = self.look_up(LOOK).stdout;
        let some = |what: &str| {
            said.lines()
                .filter_map(|line| line.strip_prefix(what))
                .any(|count| count.trim().parse().is_ok_and(|n: u32| n > 0))
        };
        let has = |line: &str| said.lines().any(|l| l == line);
        There {
            snaps: some("snaps "),
            held: has("held"),
            flatpaks: some("flatpaks "),
            firmware: has("fwupd") && self.hardware_has_updates() == Some(true),
        }
    }

    /// Returns what was found out about the hardware lately, or None when it was
    /// never looked at or too long ago.
    fn hardware_has_updates(&self) -> Option<bool> {
        let kept = self.parts.memory.get_value(FIRMWARE).ok().flatten()?;
        let (can, until) = kept.split_once(' ')?;
        let until = until.parse::<NaiveDate>().ok()?;
        (Local::now().date_naive() <= until).then_some(can == "yes")
    }

    /// Whether it is time to look at the hardware again.
    pub(super) fn wonders_about_the_hardware(&self) -> bool {
        self.hardware_has_updates().is_none()
    }

    /// Finds out whether the hardware can be updated, and keeps the answer.
    ///
    /// Can take a while, so nobody waits for it: this happens while nobody is
    /// there, or when someone asks about exactly this. Does nothing while the last
    /// answer still counts.
    pub(super) fn look_at_the_hardware(&self) {
        if self.hardware_has_updates().is_some() {
            return;
        }
        // Without that program there is no answer, and that is written down
        // too. Otherwise it would be asked for all day.
        let said = match self.look_up("command -v fwupdmgr").success() {
            true => self.look_up(CAN_FIRMWARE).stdout,
            false => String::new(),
        };
        let can = said.contains("\"updatable\"");
        // No answer isn't a no. It gets another try the next day.
        let days = if said.contains("\"Devices\"") { 30 } else { 1 };
        let until = Local::now().date_naive() + TimeDelta::days(days);
        let can = if can { "yes" } else { "no" };
        let _ = self
            .parts
            .memory
            .set(FIRMWARE, &[can, &until.to_string()].join(" "));
    }

    /// Returns how a part is set, or None while the system does it in a way of its
    /// own that nobody chose. That is so for snap apps that nobody holds.
    pub(super) fn is_set(&self, part: Part, there: There) -> Option<Housekeeping> {
        let set = &self.settings.paco;
        Some(match part {
            Part::System => set.housekeeping,
            Part::Snaps if !there.held => return None,
            Part::Snaps => set.snaps,
            Part::Flatpaks => set.flatpaks,
            Part::CleanUp => set.clean_up,
            Part::Firmware => set.firmware,
        })
    }

    /// Returns the updates that wait for a yes before anything happens. `there` is
    /// what is on this computer.
    pub(super) fn asks_first_about(&self, there: There) -> Vec<Part> {
        UPDATES
            .into_iter()
            .filter(|part| there.has(*part))
            .filter(|part| self.is_set(*part, there) == Some(Housekeeping::AskFirst))
            .collect()
    }

    /// Returns the names of the packages or apps that have something newer. This
    /// can take a while, because some of the commands ask the store.
    pub(super) fn what_waits_for(&self, part: Part) -> Vec<String> {
        let Some(command) = list_of_updates(part) else {
            return Vec::new();
        };
        // The list of snap apps has a line of headings.
        let skip = usize::from(part == Part::Snaps);
        let said = self.look_up(command).stdout;
        let lines = said.lines().skip(skip).filter(|l| !l.trim().is_empty());
        lines
            .filter_map(|line| match part {
                Part::System if !line.contains("[upgradable") => None,
                Part::System => line.split('/').next(),
                Part::Snaps => line.split_whitespace().next(),
                _ => Some(line.trim()),
            })
            .map(str::to_string)
            .collect()
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::super::{firmware, housekeeping};
    use super::*;

    /// Writes a wish as a short word, the way the test files have it.
    fn in_short(wish: Option<Wish>) -> String {
        let names = |parts: &[Part]| -> String {
            let all: Vec<&str> = parts
                .iter()
                .map(|part| match part {
                    Part::System => "system",
                    Part::Snaps => "snaps",
                    Part::Flatpaks => "flatpaks",
                    Part::CleanUp => "clean",
                    Part::Firmware => "firmware",
                })
                .collect();
            all.join("+")
        };
        match wish {
            None => "no".into(),
            Some(Wish::HowIsIt) => "how".into(),
            Some(Wish::TakeBack) => "back".into(),
            Some(Wish::WhatWaits) => "what".into(),
            Some(Wish::Themselves) => "snaps=themselves".into(),
            Some(Wish::Away(minutes)) => format!("away:{minutes}"),
            Some(Wish::Now(parts)) => format!("now:{}", names(&parts)),
            Some(Wish::Set(which, how)) => {
                let which = match which {
                    Which::All => "all".to_string(),
                    Which::These(parts) => names(&parts),
                    Which::Only(parts) => format!("only {}", names(&parts)),
                    Which::AllBut(parts) => format!("all but {}", names(&parts)),
                };
                let how = match how {
                    Housekeeping::Off => "never",
                    Housekeeping::AskFirst => "ask",
                    Housekeeping::EveryDay => "away",
                };
                format!("{which}={how}")
            }
        }
    }

    /// Reads test lines of the form "wanted, tab, sentence". Returns how many
    /// there are, and a message for each that came out wrong.
    fn wrong_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (wanted, text) = line.split_once('\t').unwrap();
            let got = match firmware::understand(text) {
                true => "now:firmware".to_string(),
                false => in_short(housekeeping::understand(text)),
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    /// Each sentence in the known list is read right.
    #[test]
    fn each_row_can_be_said() {
        let (_, wrong) = wrong_of(include_str!("../../../tests/people/update_rows.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    ///
    /// A quarter of them may be wrong.
    #[test]
    fn rows_said_in_ways_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/update_rows_unseen.tsv");
        let (many, wrong) = wrong_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }
}

// END OF FILE
