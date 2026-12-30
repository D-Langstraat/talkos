// ============================================================================
// File: talkos-core/src/core/assistant/speaking_up.rs
// Module: Speaking Up (what Paco says unasked)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Decides what Paco brings up without being asked.
//
//   - One door: everything that he says by himself goes through here. It is
//     checked whether it matters enough, whether this person wants to hear
//     about it, and whether he said it before.
//   - Being quiet about something changes nothing in what is kept. Asking for
//     it still gets the whole answer.
//   - The answer: when someone says yes, no or "not that again" right after,
//     `about_what_came_up` knows what it is about.
//   - How it fits in: the hello in engine.rs asks for these. Other files with
//     something to say (stays.rs, trouble.rs, housekeeping.rs) ask
//     `may_bring_up` first.
// ============================================================================

use super::engine::{confirmation, Assistant, Confirmation, OnProgress, Session};
use super::learned::Lesson;
use super::reply::Reply;
use super::said_at;
use super::stays;
use crate::core::exec::journal::Record;
use crate::core::exec::lexer;
use crate::core::settings::BringsUp;
use crate::core::todos::{self, State, Todo};
use crate::t;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

// ============================================================================
// Topics
// ============================================================================

/// On the button right after he was told to be quiet, and good at any time.
pub(super) const TELL_ME_AGAIN: &str = "you can tell me about that again";

const MINUTE: i64 = 60_000;
/// Before this much time has passed they know themselves that it stopped.
const FRESH: i64 = 30 * MINUTE;
/// What is older than a day is not brought up any more.
const A_DAY: i64 = 24 * 60 * MINUTE;
/// After more than this many other commands they have moved on.
const MOVED_ON: usize = 3;

/// The kinds of things that he may bring up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Something they set out to do that ended halfway.
    Unfinished,
    /// The desktop switched the add-ons off.
    AddOns,
    /// A program starts by itself now, and nobody asked it to.
    Startup,
    /// Updates that wait for a yes.
    Updates,
    /// What an update changed that someone had chosen.
    Settings,
    /// A drive that fails or fills up.
    Trouble,
}

/// One thing he may bring up. It is also what someone can ask him to be quiet
/// about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub kind: Kind,
    /// One app or one drive. Empty for all of this kind.
    pub about: String,
}

impl Topic {
    /// Returns the topic for everything of this kind.
    pub fn all(kind: Kind) -> Self {
        Self {
            kind,
            about: String::new(),
        }
    }

    /// Returns the topic in words that fit after "hear about".
    pub fn in_words(&self) -> String {
        match self.kind {
            Kind::Unfinished => "things that stopped partway".to_string(),
            Kind::AddOns => "add-ons that were switched off".to_string(),
            Kind::Updates => t!("speaking_up.updates_that_wait").to_string(),
            Kind::Settings => t!("speaking_up.settings_that_change").to_string(),
            Kind::Startup => t!("speaking_up.programs_that_start").to_string(),
            Kind::Trouble => t!("trouble.in_words").to_string(),
        }
    }

    /// Returns true if being quiet about `self` includes `other`. A topic
    /// without a name in `about` covers its whole kind.
    fn covers(&self, other: &Self) -> bool {
        self.kind == other.kind && (self.about.is_empty() || self.about == other.about)
    }
}

// ============================================================================
// Something Left Unfinished
// ============================================================================

/// Something they set out to do, and why it stopped.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Unfinished {
    /// The command that stopped.
    pub record: Record,
    /// "Installing vlc".
    pub goal: String,
    /// Why it stopped, when its output tells that.
    why: Option<&'static str>,
}

impl Unfinished {
    /// Returns the sentence about it: what stopped, when and why.
    /// `counts_to_24` says how the user reads the clock.
    fn in_words(&self, now: DateTime<Local>, counts_to_24: bool) -> String {
        let at = said_at::beside(self.record.time_utc_ms / 1000, now, counts_to_24);
        let when = match at.split_once(", ") {
            Some(("Yesterday", clock)) => format!("yesterday at {clock}"),
            _ => format!("at {at}"),
        };
        let why = self
            .why
            .map_or(String::new(), |why| format!(", because {why}"));
        t!(
            "speaking_up.stopped_partway",
            goal = self.goal,
            when = when,
            why = why
        )
    }
}

/// Returns the last command that is worth going on with, or None.
///
/// `records` are the commands of the last time, the oldest first, and `now_ms`
/// is the time in milliseconds. Looking for a file that isn't there, a slip of
/// the finger or a wrong option is nothing anyone set out to finish.
pub(super) fn unfinished(records: &[Record], now_ms: i64) -> Option<Unfinished> {
    for (later, record) in records.iter().rev().enumerate() {
        let age = now_ms - record.time_utc_ms;
        if later > MOVED_ON || age > A_DAY {
            return None;
        }
        let Some(goal) = goal(&record.command).filter(|_| record.failed()) else {
            continue;
        };
        let why = why(record);
        // It was at work for a while, and not just turned away.
        let at_work = why.is_some() || record.timed_out || record.duration_ms > 5_000;
        // A program that is stopped with Ctrl+C ends with 130.
        let stopped_by_hand = record.exit_code == Some(130);
        if !at_work || stopped_by_hand {
            continue;
        }
        if age < FRESH {
            return None;
        }
        return Some(Unfinished {
            record: record.clone(),
            goal,
            why,
        });
    }
    None
}

/// Returns why a command stopped, read from the end of its output, or None when
/// that isn't one of the known reasons. The words fit after "because".
fn why(record: &Record) -> Option<&'static str> {
    let said = format!("{}\n{}", record.stdout_tail, record.stderr_tail).to_lowercase();
    let has = |any: &[&str]| any.iter().any(|part| said.contains(part));
    if has(&["no space left", "enough free space", "disk quota"]) {
        Some("the disk was full")
    } else if has(&[
        "failed to fetch",
        "could not resolve",
        "temporary failure in name",
        "connection reset",
        "connection timed out",
        "connection lost",
        "network is unreachable",
        "unable to connect",
    ]) {
        Some("the connection was lost")
    } else if has(&["input/output error", "i/o error"]) {
        Some("the drive had an error")
    // A program that is killed from outside ends with 137. The system does that
    // when the memory runs out.
    } else if has(&["dpkg was interrupted", "out of memory"]) || record.exit_code == Some(137) {
        Some("it was cut off")
    } else {
        None
    }
}

/// Returns what a command is for, when that is something to finish: "Installing
/// vlc", "The update", "Copying photos". None for any other command.
///
/// With several commands on one line, the last one that has a goal counts.
fn goal(command: &str) -> Option<String> {
    let script = lexer::parse(command).ok()?;
    script.commands.iter().rev().find_map(|one| {
        let words: Vec<&str> = one
            .words
            .iter()
            .map(|w| w.text.as_str())
            .skip_while(|w| *w == "sudo" || w.starts_with('-'))
            .collect();
        let (program, rest) = words.split_first()?;
        let plain: Vec<&str> = rest
            .iter()
            .copied()
            .filter(|w| !w.starts_with('-') && !w.is_empty())
            .collect();
        let name = |word: &str| {
            let word = word.trim_end_matches('/');
            word.rsplit('/').next().unwrap_or(word).to_string()
        };
        let first = plain.first().copied();
        let second = plain.get(1).map(|w| name(w));
        match *program {
            "apt" | "apt-get" | "aptitude" | "snap" | "flatpak" | "pip" | "pip3" | "npm" => {
                match (first?, second) {
                    ("upgrade" | "full-upgrade" | "dist-upgrade" | "refresh" | "update", _) => {
                        Some(t!("speaking_up.the_update").to_string())
                    }
                    ("install", Some(what)) => {
                        // "vlc_3.0_amd64.deb" is vlc.
                        let what = match what.strip_suffix(".deb") {
                            Some(file) => file.split('_').next().unwrap_or(file).to_string(),
                            None => what,
                        };
                        Some(t!("speaking_up.installing", what = what))
                    }
                    ("remove" | "purge" | "uninstall", Some(what)) => {
                        Some(t!("speaking_up.removing", what = what))
                    }
                    _ => None,
                }
            }
            "cp" | "rsync" | "scp" => Some(t!("speaking_up.copying", first = name(first?))),
            "mv" => Some(t!("speaking_up.moving", first = name(first?))),
            "wget" | "curl" => {
                // Without an option like "-o", curl only prints what it gets,
                // so there is nothing to finish.
                let keeps = *program == "wget"
                    || rest
                        .iter()
                        .any(|w| w.starts_with(['-']) && w.to_lowercase().contains('o'));
                let from = plain.iter().find(|w| w.contains("://"))?;
                keeps.then(|| t!("speaking_up.downloading", from = name(from)))
            }
            "ollama" if first == Some("pull") => {
                Some(t!("speaking_up.getting_the_model", second = second?))
            }
            "git" if first == Some("clone") => Some(t!("speaking_up.getting", second = second?)),
            "tar" | "unzip" | "7z" => {
                let packed = plain.iter().find(|w| w.contains('.'))?;
                Some(t!("speaking_up.unpacking", packed = name(packed)))
            }
            "do-release-upgrade" => {
                Some(t!("speaking_up.the_upgrade_to_a_new_version").to_string())
            }
            _ => None,
        }
    })
}

// ============================================================================
// Understanding What Is Said
// ============================================================================

/// What was said about something he brought up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "Don't bother me with this again."
    Quiet,
    /// "You can tell me about that again."
    Again,
}

/// Returns whether someone wants to hear no more about something, or to hear
/// about it again. None for anything else.
///
/// It goes by words and not by whole sentences: something that says no more,
/// something about speaking, and something that points at what was just said.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("any more", "anymore")
        .replace("bring up", "mention")
        .replace("bringing up", "mention");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let no = has(&[
        "don't", "dont", "not", "never", "stop", "quit", "enough", "no", "skip", "without",
        "nobody", "less", "didn't",
    ]);
    let silence = has(&[
        "ignore", "mute", "silence", "drop", "hush", "shush", "forget", "leave",
    ]);
    let speaks = has(&[
        "bother",
        "bothering",
        "tell",
        "telling",
        "remind",
        "reminding",
        "reminders",
        "mention",
        "mentioning",
        "bring",
        "bringing",
        "say",
        "saying",
        "nag",
        "nagging",
        "notify",
        "warn",
        "warning",
        "warnings",
        "hear",
        "hearing",
        "know",
        "report",
        "care",
        "annoy",
        "annoying",
        "talk",
        "talking",
        "show",
        "showing",
        "ask",
        "asking",
        "need",
        "interested",
        "worry",
        "alert",
        "alerts",
        "pester",
        "bug",
        "bugging",
        "message",
        "messages",
        "see",
    ]);
    let points = has(&[
        "this", "that", "it", "these", "those", "such", "them", "again", "anymore", "about",
    ]);
    if has(&["again"])
        && !no
        && speaks
        && (has(&["can", "may", "please", "do", "could"]) || words.len() <= 6)
    {
        return Some(Wish::Again);
    }
    (points && (no && speaks || silence && words.len() <= 8)).then_some(Wish::Quiet)
}

/// Returns how much he should bring up, from sentences like "only bring things
/// up when I ask" and "tell me everything you notice". None for anything else.
pub(super) fn how_much(text: &str) -> Option<BringsUp> {
    let low = format!(" {} ", text.to_lowercase().replace('\u{2019}', "'"));
    let has = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let speaks = has(&[
        " bring things up",
        " bring up",
        " bring anything up",
        " speak up",
        " you notice",
        " bring something up",
        " bring everything up",
    ]);
    // "Bring up the page about frogs" is about a page.
    let shows = has(&[
        " bring up the ",
        " bring up a ",
        " bring up my ",
        " page",
        " site",
    ]);
    if !speaks || shows || low.split_whitespace().count() > 14 {
        return None;
    }
    if has(&[
        " when i ask",
        " if i ask",
        " when asked",
        " nothing",
        " don't ",
        " never ",
        " stop ",
    ]) {
        Some(BringsUp::WhenAsked)
    } else if has(&[" matter", " important", " serious"]) {
        Some(BringsUp::WhatMatters)
    } else {
        has(&[" everything", " all ", " anything"]).then_some(BringsUp::Everything)
    }
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Saves how much he brings up from now on, and says so.
    pub(super) fn set_brings_up(&mut self, how: BringsUp) -> Reply {
        let mut settings = self.settings.clone();
        settings.paco.brings_up = how;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("speaking_up.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        Reply::say(match how {
            BringsUp::WhenAsked => t!("speaking_up.ill_keep_to_what_you_ask"),
            BringsUp::WhatMatters => t!("speaking_up.ill_only_bring_up_what_matters"),
            BringsUp::Everything => t!("speaking_up.ill_tell_you_whatever_i_notice"),
        })
    }

    /// Returns true if this topic may be brought up now.
    ///
    /// `matters` is for what a person would want to be woken for. A topic that
    /// someone asked to be quiet about never may.
    pub(super) fn may_bring_up(&self, topic: &Topic, matters: bool) -> bool {
        let enough = match self.settings.paco.brings_up {
            BringsUp::WhenAsked => false,
            BringsUp::WhatMatters => matters,
            BringsUp::Everything => true,
        };
        enough && !self.learned.hushed().any(|quiet| quiet.covers(topic))
    }

    /// Returns a question for the hello about something that stopped partway,
    /// or None. Each such thing is asked about once.
    ///
    /// It also goes on the list of to-dos, so that it isn't lost without an
    /// answer.
    pub(super) fn something_unfinished(&self) -> Option<String> {
        let topic = Topic::all(Kind::Unfinished);
        if self.is_private() || !self.may_bring_up(&topic, true) {
            return None;
        }
        let now = said_at::now();
        let now_ms = now.timestamp_millis();
        let recent = self.parts.journal.between(now_ms - A_DAY, now_ms);
        let commands: Vec<Record> = recent
            .into_iter()
            .filter(|r| !r.command.is_empty() && r.is_a_command())
            .collect();
        let found = unfinished(&commands, now_ms)?;
        let mark = format!("asked about what stopped at {}", found.record.time_utc_ms);
        if self.parts.journal.last_note(&mark).is_some() {
            return None;
        }
        self.parts.journal.note(&mark);
        self.brought_up.replace(Some(topic));
        // Asked now, so that much is done. It stays on the list until there
        // is an answer.
        let row = Todo {
            state: State::Waiting,
            tries: 1,
            origin: mark,
            ..Todo::new(todos::Kind::Unfinished, &found.goal)
        };
        if let Ok(row) = self.parts.todos.add(row) {
            self.asked_about.set(Some(row.id));
        }
        Some(t!(
            "speaking_up.want_to_look_at_it",
            news = found.in_words(now, self.counts_to_24)
        ))
    }

    /// Returns a sentence for the hello about a program that starts by itself
    /// since a while and that nobody asked to. Each is said once.
    ///
    /// The first look only writes down what is there, because nobody knows
    /// since when that was so.
    pub(super) fn something_starts_now(&self) -> Option<String> {
        const KEY: &str = "starts by itself";
        let topic = Topic::all(Kind::Startup);
        if self.is_private() || !self.may_bring_up(&topic, true) {
            return None;
        }
        let there = self.started_by_the_desktop();
        let known = self.parts.memory.get_value(KEY).ok()?;
        let known: Option<Vec<String>> = known.and_then(|k| serde_json::from_str(&k).ok());
        // What went is forgotten, so it counts as new when it comes back.
        let keep = |names: &[String]| {
            let names = serde_json::to_string(names).unwrap_or_default();
            self.parts.memory.set(KEY, &names).is_ok()
        };
        let Some(known) = known else {
            keep(&there);
            return None;
        };
        if there == known {
            return None;
        }
        // What was switched on through me was asked for. The list of changes
        // that can be undone says what that was.
        let all = self.parts.undo.all();
        let asked_for = |name: &str| {
            let about = ["the start of ", name].concat();
            all.iter()
                .any(|change| !change.undone && change.about == about)
        };
        let new = there
            .iter()
            .find(|name| !known.contains(name) && !asked_for(name));
        // One at a time. The next one waits for the next hello.
        let mut now: Vec<String> = there
            .iter()
            .filter(|name| known.contains(name) || Some(*name) == new || asked_for(name))
            .cloned()
            .collect();
        now.dedup();
        if !keep(&now) {
            return None;
        }
        let name = new?.clone();
        let says = t!("speaking_up.starts_now", name = name);
        let topic = Topic {
            about: name,
            ..topic
        };
        self.brought_up.replace(Some(topic));
        Some(says)
    }

    /// Returns the program that the hello was about, or None when it was about
    /// something else.
    pub(super) fn starts_since_lately(&self) -> Option<String> {
        let topic = self.brought_up.borrow();
        let topic = topic.as_ref().filter(|t| t.kind == Kind::Startup)?;
        Some(topic.about.clone())
    }

    /// Returns true if `text` is a yes, a no or a "not that again", right after
    /// he brought something up.
    pub(super) fn answers_what_came_up(&self, text: &str) -> bool {
        let just_now = self.brought_up.borrow().is_some();
        just_now && (confirmation(text).is_some() || understand(text) == Some(Wish::Quiet))
    }

    /// Answers what someone says about the thing he brought up a moment ago.
    /// Returns None when the text is about something else.
    ///
    /// What a yes does depends on the topic: it sets settings back, makes room,
    /// runs updates, or explains what failed. "Not that again" is kept as
    /// something learned, and works both ways.
    pub(super) fn about_what_came_up(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        // `take` leaves nothing behind, so only the very next sentence can be
        // an answer.
        let topic = self.brought_up.take();
        if let Some(topic) = &topic {
            if topic.kind == Kind::Settings {
                match confirmation(text) {
                    Some(Confirmation::No) => {
                        return Some(Reply::say(t!("speaking_up.okay_ill_leave_it")))
                    }
                    Some(_) => return Some(self.settings_that_moved(stays::Wish::SetBack)),
                    None => {}
                }
            }
            if topic.kind == Kind::Trouble && topic.about == "full" {
                match confirmation(text) {
                    Some(Confirmation::No) => {
                        return Some(Reply::say(t!("speaking_up.okay_ill_leave_it")))
                    }
                    Some(_) => return Some(self.make_room(session, None, progress)),
                    None => {}
                }
            }
            if topic.kind == Kind::Updates {
                match confirmation(text) {
                    Some(Confirmation::No) => {
                        return Some(Reply::say(t!("speaking_up.okay_ill_leave_it")))
                    }
                    Some(_) => {
                        let about = topic.about.clone();
                        return Some(self.do_what_waits(session, &about, progress));
                    }
                    None => {}
                }
            }
            if topic.kind == Kind::Startup && !topic.about.is_empty() {
                // The question was whether it may.
                match confirmation(text) {
                    Some(Confirmation::No) => {
                        return Some(self.start_at_login(&topic.about, false))
                    }
                    Some(_) => return Some(Reply::say(t!("engine.okay"))),
                    None => {}
                }
            }
            if topic.kind == Kind::Unfinished {
                match confirmation(text) {
                    Some(Confirmation::No) => {
                        return Some(Reply::say(t!("speaking_up.okay_ill_leave_it")))
                    }
                    Some(_) => return Some(self.explain_failure(session, false, progress)),
                    None => {}
                }
            }
        }
        match (understand(text)?, topic) {
            (Wish::Quiet, Some(topic)) => {
                let what = topic.in_words();
                let lesson = Lesson::Hush(topic);
                Some(match self.learned.add(lesson, false, &self.parts.memory) {
                    Ok(_) => Reply::say(t!("speaking_up.i_wont_bring_up_any_more", what = what))
                        .choice(t!("speaking_up.do_tell_me"), TELL_ME_AGAIN),
                    Err(e) => Reply::sorry(t!("speaking_up.i_couldnt_keep_that", e = e)),
                })
            }
            (Wish::Again, _) => {
                let quiet = self.learned.hushed().last()?.clone();
                let what = quiet.in_words();
                Some(match self.learned.unhush(&quiet, &self.parts.memory) {
                    Ok(()) => Reply::say(t!("speaking_up.ill_tell_you_about_again", what = what)),
                    Err(e) => Reply::sorry(t!("speaking_up.i_couldnt_change_that", e = e)),
                })
            }
            (Wish::Quiet, None) => None,
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::Outcome;
    use std::path::Path;

    const HOUR: i64 = 60 * MINUTE;

    /// Returns a record of a command that ran so many hours before hour 100,
    /// for so many seconds. `says` is its error output.
    fn ran(command: &str, hours_ago: i64, seconds: u64, code: i32, says: &str) -> Record {
        let outcome = Outcome {
            exit_code: Some(code),
            stderr: says.to_string(),
            duration_ms: seconds * 1000,
            ..Outcome::default()
        };
        let mut record = Record::new(command, Path::new("/home/ines"), &outcome);
        record.time_utc_ms = 100 * HOUR - hours_ago * HOUR;
        record
    }

    /// An installation that failed for lack of room counts. A typing mistake,
    /// something stopped by hand, something old or fresh, and something they
    /// moved on from don't.
    #[test]
    fn only_what_stopped_partway_is_unfinished() {
        let goal = |records: &[Record]| unfinished(records, 100 * HOUR).map(|u| u.goal);
        let full = "E: You don't have enough free space in /var/cache/apt/archives/.";
        let install = ran("sudo apt-get install -y krita", 3, 2, 100, full);
        assert_eq!(
            goal(std::slice::from_ref(&install)).as_deref(),
            Some("Installing krita")
        );
        // Looking for something, a slip and a wrong option are nothing to finish.
        for idle in [
            ran(
                "cat /etc/orchard.conf",
                1,
                0,
                1,
                "cat: /etc/orchard.conf: No such file or directory",
            ),
            ran("sl -la", 1, 0, 127, "bash: sl: command not found"),
            ran(
                "sudo apt isntall krita",
                1,
                0,
                100,
                "E: Invalid operation isntall",
            ),
            ran("cp -Q a b", 1, 0, 1, "cp: invalid option -- 'Q'"),
        ] {
            assert_eq!(goal(std::slice::from_ref(&idle)), None, "{}", idle.command);
            // And they don't hide what is.
            assert!(goal(&[install.clone(), idle]).is_some());
        }
        // They stopped it, or it just happened, or it is long ago.
        assert_eq!(goal(&[ran("rsync -a photos /mnt", 2, 300, 130, "")]), None);
        assert_eq!(goal(&[ran("rsync -a photos /mnt", 0, 300, 23, "")]), None);
        assert_eq!(goal(&[ran("rsync -a photos /mnt", 30, 300, 23, "")]), None);
        // They went on with other things.
        let others = (0..5).map(|_| ran("ls", 1, 0, 0, ""));
        let moved_on: Vec<Record> = std::iter::once(install).chain(others).collect();
        assert_eq!(goal(&moved_on), None);
    }

    /// Commands get the right goal in words, and one that only looks gets none.
    #[test]
    fn a_goal_reads_like_one() {
        for (command, expected) in [
            ("sudo apt update && sudo apt upgrade -y", "The update"),
            ("sudo apt install ./krita_5.2_amd64.deb", "Installing krita"),
            ("cp -r ~/Pictures/spring /media/stick/", "Copying spring"),
            (
                "wget https://example.org/maps/alps.zip",
                "Downloading alps.zip",
            ),
            ("tar -xf backup.tar.gz", "Unpacking backup.tar.gz"),
        ] {
            assert_eq!(goal(command).as_deref(), Some(expected), "{command}");
        }
        assert_eq!(goal("grep x y"), None);
    }

    /// Many ways to say "no more of that" and "tell me again" are read right,
    /// and other short sentences are not taken for one.
    #[test]
    fn enough_of_that_in_many_words() {
        for text in [
            "don't bother me with this again",
            "stop telling me about it",
            "i don't care about that",
            "no need to remind me of this",
            "never mention that again",
            "quit nagging me about this",
            "ignore it",
            "I'd rather not hear about these anymore",
            "enough with these warnings",
        ] {
            assert_eq!(understand(text), Some(Wish::Quiet), "{text}");
        }
        for text in [
            "you can tell me about that again",
            "please mention it again",
        ] {
            assert_eq!(understand(text), Some(Wish::Again), "{text}");
        }
        for text in [
            "open files",
            "what is that",
            "make it bigger",
            "do that again",
            "no",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}

// END OF FILE
