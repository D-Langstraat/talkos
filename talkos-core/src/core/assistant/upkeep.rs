// ============================================================================
// File: talkos-core/src/core/assistant/upkeep.rs
// Module: Upkeep (updates and cleaning up)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeping the computer up to date and tidy: one ask for both, and a true
// answer afterwards to "did it work?".
//
//   - What may go is only what Ubuntu itself lists as no longer needed.
//     Settings and files of people stay, and so does the running kernel.
//   - The answer about an update comes from Ubuntu's own log of the package
//     tools, and not from what Paco remembers. So updates that someone else
//     started count too.
//   - Nothing is changed here directly. Each job becomes a plan of commands,
//     which goes the usual way with its question.
// ============================================================================

use super::chats;
use super::engine::{mid_sentence, Assistant, OnProgress, Session};
use super::reply::{Progress, Reply};
use super::snapshots;
use super::update_rows::Part;
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::human_size;
use crate::t;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

/// What someone asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Upkeep {
    /// "update apps"
    Update,
    /// "update everything and clean up"
    UpdateAndCleanUp,
    /// "clean old unneeded files"
    CleanUp,
    /// "was the update successful?"
    DidItUpdate,
    /// "did it also clean up?"
    DidItCleanUp,
}

// ============================================================================
// Public API: Reading a Sentence
// ============================================================================

/// Whether the word means what nothing needs, in the words people have for it.
/// The beginnings with a mistake in them are on purpose.
fn is_left_over(word: &str) -> bool {
    ["unneed", "uneed", "unused", "unnec", "uneces", "leftover"]
        .iter()
        .any(|start| word.starts_with(start))
        || ["junk", "cruft", "obsolete"].contains(&word)
}

/// Returns which upkeep a sentence asks for, or None if it is about something
/// else.
///
/// Every word of the sentence has to be known. "Update apps" is about
/// everything, but "update firefox" is about one app and gets None.
pub fn understand(said: &str) -> Option<Upkeep> {
    /// Words that change nothing about what is asked.
    const SMALL: &[&str] = &[
        "please", "can", "could", "you", "my", "the", "all", "of", "this", "it", "now", "for",
        "me", "and", "then", "also", "just", "any", "that", "i", "to", "a", "lets", "after",
        "with", "do", "run", "go", "ahead",
    ];
    // What an update is about, when it is about everything.
    const EVERYTHING: &[&str] = &[
        "app",
        "apps",
        "program",
        "programs",
        "software",
        "package",
        "packages",
        "system",
        "computer",
        "pc",
        "laptop",
        "machine",
        "ubuntu",
        "linux",
        "os",
        "everything",
        "stuff",
        "things",
        "update",
        "updates",
        "upgrade",
        "upgrades",
        "installed",
        "latest",
    ];
    /// Words that may stand in a sentence about cleaning up.
    const FILES: &[&str] = &[
        "files",
        "file",
        "old",
        "up",
        "kernels",
        "kernel",
        "afterwards",
    ];
    let low = said
        .to_lowercase()
        .replace(['\'', '’'], "")
        .replace("clean-up", "clean up");
    let low = low
        .replace("cleanup", "clean up")
        .replace("left over", "leftover");
    let all: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if all.is_empty() || all.len() > 14 {
        return None;
    }
    let has = |word: &str| all.contains(&word);
    let any = |words: &[&str]| all.iter().any(|w| words.contains(w));
    let cleans = any(&["clean", "cleaned", "cleans", "cleaning"]);
    let updates = any(&[
        "update", "updates", "updated", "upgrade", "upgrades", "upgraded",
    ]);
    let left_over = all.iter().any(|w| is_left_over(w));

    let asks = [
        "did", "was", "were", "has", "is", "have", "does", "do", "when", "how",
    ]
    .contains(&all[0]);
    // "Do the updates" is an order, and "do you clean up" a question.
    if asks && !(all[0] == "do" && !has("you")) {
        // "How do I update" asks for the way to do it, and not how it went.
        let back = !(has("how") && any(&["do", "can", "should", "to"]));
        let removes = cleans || any(&["remove", "removed", "delete", "deleted"]) && left_over;
        if back && removes && (has("up") || has("old") || left_over) && !any(&["chat", "chats"]) {
            // "Did you clean up my desktop" is about something else.
            let known = |w: &&str| {
                SMALL.contains(w)
                    || EVERYTHING.contains(w)
                    || FILES.contains(w)
                    || is_left_over(w)
                    || w.starts_with("clean")
                    || [
                        "did", "was", "has", "have", "does", "itself", "too", "well", "as",
                    ]
                    .contains(w)
                    || w.starts_with("remove")
                    || w.starts_with("delete")
            };
            return all.iter().all(known).then_some(Upkeep::DidItCleanUp);
        }
        let went = all.iter().any(|w| {
            ["succe", "sucess", "succsess", "work", "finish", "complet"]
                .iter()
                .any(|start| w.starts_with(start))
                || [
                    "done", "go", "ok", "okay", "fail", "failed", "through", "well", "right",
                    "fine", "happen", "last", "updated", "upgraded",
                ]
                .contains(w)
        });
        // "Is there an update" looks ahead, "is firefox updated" at one app.
        let to_come = any(&["there", "available", "new", "need", "should", "will"]);
        let whole = all.iter().all(|w| {
            SMALL.contains(w)
                || EVERYTHING.contains(w)
                || *w != "talkos" && w.len() < 12 && !["firefox", "chrome"].contains(w)
        });
        return (updates && (went || all[0] == "did") && back && !to_come && whole)
            .then_some(Upkeep::DidItUpdate);
    }

    // From here on it is an order. What the first word that counts is decides
    // which one.
    let words: Vec<&str> = all.iter().copied().filter(|w| !SMALL.contains(w)).collect();
    let first = *words.first()?;
    let of_everything = |w: &&str| EVERYTHING.contains(w);
    let of_files = |w: &&str| {
        EVERYTHING.contains(w)
            || FILES.contains(w)
            || is_left_over(w)
            || [
                "clean", "dont", "need", "needs", "nothing", "anymore", "more", "longer", "no",
            ]
            .contains(w)
    };
    let first = if first == "get" && has("rid") {
        "rid"
    } else {
        first
    };
    match first {
        "update" | "upgrade" | "updates" => {}
        "install" | "get" | "check" => {
            // "get updates", "check for updates and install them".
            let rest_fits = words[1..]
                .iter()
                .all(|w| of_everything(w) || ["install", "them", "newest"].contains(w));
            let told = first != "check" || has("install");
            return (updates && told && rest_fits).then_some(Upkeep::Update);
        }
        "clean" => {
            let fits = words.iter().all(&of_files) && (has("up") || has("old") || left_over);
            return fits.then_some(Upkeep::CleanUp);
        }
        "autoremove" => return Some(Upkeep::CleanUp),
        "remove" | "delete" | "clear" | "uninstall" | "rid" => {
            let about = any(&[
                "packages", "package", "kernels", "files", "apps", "programs", "stuff",
            ]);
            let fits = left_over && about && words[1..].iter().all(|w| *w == "rid" || of_files(w));
            return fits.then_some(Upkeep::CleanUp);
        }
        _ => return None,
    }
    let rest = &words[1..];
    // "Update" alone is an order too, but only alone.
    let fits = rest
        .iter()
        .all(|w| of_everything(w) || cleans && of_files(w));
    (fits && (!rest.is_empty() || has("all") || all.len() == 1 || has("run") || has("do")))
        .then_some(match cleans {
            true => Upkeep::UpdateAndCleanUp,
            false => Upkeep::Update,
        })
}

// ============================================================================
// Internal Helpers: Reading Ubuntu's Log
// ============================================================================

/// What happened to a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Act {
    /// It was installed.
    New,
    /// It got a newer version.
    Newer,
    /// It was removed.
    Gone,
}

/// Reads a time from the log, such as "2026-12-24  22:40:30". It has two
/// spaces, so the parts are joined with one first.
fn time_in(value: &str) -> Option<NaiveDateTime> {
    let time = value.split_whitespace().collect::<Vec<_>>().join(" ");
    NaiveDateTime::parse_from_str(&time, "%Y-%m-%d %H:%M:%S").ok()
}

/// One run of the package tools, from Ubuntu's own log.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Run {
    /// The command line as it was typed or started.
    command: String,
    /// When it started, in the time of this computer.
    pub(super) began: Option<NaiveDateTime>,
    /// When it ended.
    over: Option<NaiveDateTime>,
    /// False while it runs, and also when it was cut off.
    ended: bool,
    /// How many packages got a newer version.
    newer: usize,
    /// How many packages were removed.
    removed: usize,
    /// What the log says went wrong.
    error: Option<String>,
    /// Someone was behind it, with sudo.
    asked_for: bool,
    /// The names, and whether it only came along because another one needs it.
    packages: Vec<(String, Act, bool)>,
}

/// Returns the time with the time zone of this computer. When the clock was set
/// back, the hour that came twice counts as the first one.
fn local(time: NaiveDateTime) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&time).earliest()
}

impl Run {
    /// Returns when the run began, if the log says so.
    pub fn when(&self) -> Option<DateTime<Local>> {
        self.began.and_then(local)
    }

    /// Returns when the run ended, if it has.
    pub fn over(&self) -> Option<DateTime<Local>> {
        self.over.and_then(local)
    }

    /// Whether this was one of the updates that come without anyone asking.
    pub fn by_itself(&self) -> bool {
        self.command.contains("unattended-upgrade")
    }

    /// Whether this removed what nothing needs without anyone asking.
    pub fn tidied_by_itself(&self) -> bool {
        self.command.contains("autoremove") && !self.asked_for
    }

    /// Whether the log has an end for this run.
    pub fn has_ended(&self) -> bool {
        self.ended
    }

    /// Returns the names of all packages that the run touched.
    pub fn all_names(&self) -> std::collections::BTreeSet<String> {
        self.packages
            .iter()
            .map(|(name, ..)| name.clone())
            .collect()
    }

    /// Returns to how many packages this happened.
    pub fn count(&self, act: Act) -> usize {
        self.packages.iter().filter(|(_, a, _)| *a == act).count()
    }

    /// Returns the names of those that this happened to and that someone wanted,
    /// without those that only came along.
    pub fn named(&self, act: Act) -> Vec<String> {
        let fits = self
            .packages
            .iter()
            .filter(|(_, a, along)| *a == act && !along);
        fits.map(|(name, ..)| name.clone()).collect()
    }
}

/// Reads one list of packages from the log, such as
/// "name:amd64 (1, 2), other:amd64 (3, automatic)".
///
/// Each gets `act`, and true when apt marked it as "automatic".
fn packages(value: &str, act: Act) -> Vec<(String, Act, bool)> {
    value
        .split("), ")
        .filter_map(|one| {
            let (name, how) = one.split_once(" (")?;
            let name = name.split(':').next()?.trim();
            Some((name.to_string(), act, how.contains("automatic")))
        })
        .collect()
}

/// Reads Ubuntu's log and returns its runs, the oldest first.
///
/// The log has one block for each run, from "Start-Date" to "End-Date", with
/// one "key: value" on each line.
pub(super) fn runs(log: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for line in log.lines() {
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        if key == "Start-Date" {
            runs.push(Run {
                began: time_in(value),
                ..Run::default()
            });
            continue;
        }
        let Some(run) = runs.last_mut() else {
            continue;
        };
        let act = match key {
            "Install" => Some(Act::New),
            "Upgrade" => Some(Act::Newer),
            "Remove" | "Purge" => Some(Act::Gone),
            _ => None,
        };
        if let Some(act) = act {
            // What goes and isn't in the command is only left over.
            let left_over = |name: &str| {
                act == Act::Gone && !run.command.is_empty() && !run.command.contains(name)
            };
            let all = packages(value, act).into_iter();
            let all: Vec<_> = all
                .map(|(name, act, along)| (name.clone(), act, along || left_over(&name)))
                .collect();
            run.packages.extend(all);
        }
        // "name:amd64 (1, 2), other:amd64 (3, 4)"
        let count = value.matches(" (").count();
        match key {
            "Commandline" => run.command = value.to_string(),
            "Requested-By" => run.asked_for = true,
            "End-Date" => {
                run.ended = true;
                run.over = time_in(value);
            }
            "Upgrade" => run.newer = count,
            "Remove" | "Purge" => run.removed += count,
            "Error" => run.error = Some(value.to_string()),
            _ => {}
        }
    }
    runs
}

/// Returns the names of the packages that a trial run of apt would remove. Its
/// lines look like "Remv linux-image-6.17.0-5 [6.17.0-5.5]".
fn would_go(simulated: &str) -> Vec<String> {
    simulated
        .lines()
        .filter_map(|line| line.strip_prefix("Remv "))
        .filter_map(|rest| rest.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

/// What nothing needs anymore.
///
/// `bytes` is the room it takes on the disk, or 0 when that is not known.
pub(super) struct LeftOver {
    pub names: Vec<String>,
    pub bytes: u64,
}

impl LeftOver {
    /// Returns the number of packages in words, such as "3 packages".
    pub fn count_in_words(&self) -> String {
        match self.names.len() {
            1 => "1 package".to_string(),
            n => t!("upkeep.packages", count = n),
        }
    }

    /// Returns, for example, "the 3 packages that nothing needs anymore (210 MB)".
    fn in_words(&self) -> String {
        let what = format!("the {}", self.count_in_words());
        let size = match self.bytes {
            0 => String::new(),
            bytes => format!(" ({})", human_size(bytes)),
        };
        t!(
            "upkeep.that_nothing_needs_anymore",
            what = what,
            size = size
        )
    }
}

/// With the months before, which are packed.
pub(super) const WHOLE_LOG: &str =
    "zcat -f /var/log/apt/history.log* 2>/dev/null | tail -c 4000000";
/// Ubuntu's log of this month. The end of it is enough to find the last update.
const LOG: &str = "tail -c 1000000 /var/log/apt/history.log";
/// What is new, and then getting it. A snapshot goes between the two.
pub(super) const LOOK: &str = "sudo apt-get update";
pub(super) const GET: &str = "sudo apt-get upgrade -y";
pub(super) const CLEAN_UP: &str = "sudo apt-get autoremove -y";

/// Lists what could go, and takes nothing away.
pub(super) const LEFT_OVER: &str = "apt-get -s autoremove";

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Does what was asked for and returns the reply. `progress` shows what
    /// Paco is looking at in the meantime.
    pub(super) fn upkeep(
        &mut self,
        session: &mut Session,
        ask: Upkeep,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(
            match ask {
                Upkeep::Update => t!("upkeep.looking_what_can_be_updated"),
                Upkeep::UpdateAndCleanUp | Upkeep::CleanUp => {
                    t!("upkeep.looking_what_nothing_needs_anymore")
                }
                Upkeep::DidItUpdate | Upkeep::DidItCleanUp => {
                    t!("upkeep.looking_in_the_log_of_updates")
                }
            }
            .into(),
        ));
        match ask {
            Upkeep::Update => self.update_all(session, false, progress),
            Upkeep::UpdateAndCleanUp => self.update_all(session, true, progress),
            Upkeep::CleanUp => self.clean_up(session, progress),
            Upkeep::DidItUpdate => self.did_it_update(),
            Upkeep::DidItCleanUp => self.did_it_clean_up(session, progress),
        }
    }

    /// Returns what nothing needs anymore, from a trial run that changes nothing.
    /// `Err` says why nothing may go.
    pub(super) fn left_over(&self) -> Result<LeftOver, String> {
        let list = self.look_up(LEFT_OVER);
        if !list.success() {
            return Err(t!("upkeep.i_cant_tell_what_is_left").into());
        }
        let names = would_go(&list.stdout);
        // Ubuntu never lists the running kernel. If it did one day, better
        // keep everything.
        let kernel = self.look_up("uname -r").stdout.trim().to_string();
        if !kernel.is_empty() && names.iter().any(|name| name.contains(&kernel)) {
            return Err(t!("upkeep.the_list_of_what_could_go").into());
        }
        let mut bytes = 0;
        if !names.is_empty() {
            let quoted: Vec<String> = names.iter().map(|name| quote(name)).collect();
            let sizes = self.look_up(&format!(
                "dpkg-query -W -f='${{Installed-Size}}\\n' {}",
                quoted.join(" ")
            ));
            let kib: u64 = sizes
                .stdout
                .lines()
                .filter_map(|n| n.trim().parse::<u64>().ok())
                .sum();
            bytes = kib * 1024;
        }
        Ok(LeftOver { names, bytes })
    }

    /// Proposes to update everything. `cleans` is true when what is left over goes
    /// too: cleaning up is another job, and only part of this one when they said so.
    fn update_all(&mut self, session: &mut Session, cleans: bool, progress: OnProgress) -> Reply {
        let left = match cleans {
            true => self.left_over().ok(),
            false => None,
        };
        let mut summary = t!("upkeep.get_the_newest_version_of_everything").to_string();
        let mut commands = self.update_commands();
        let with_one = commands.iter().any(|c| snapshots::is_own(c));
        // Apps that came another way have a door of their own.
        let there = self.what_gets_updated();
        for part in [Part::Snaps, Part::Flatpaks] {
            if there.has(part) {
                commands.extend(self.newest(part));
            }
        }
        let mut names = Vec::new();
        if let Some(left) = left {
            let what = match left.names.is_empty() {
                true => t!("upkeep.what_nothing_needs").to_string(),
                false => left.in_words(),
            };
            summary = t!("upkeep.then_remove", first = summary, what = what);
            commands.push(CLEAN_UP.to_string());
            names = left.names;
        }
        if with_one {
            summary = t!("snapshots.first_and_then", what = mid_sentence(&summary));
        }
        let reply = self.propose(session, Plan::new(summary, commands), progress);
        let mut reply = reply;
        if with_one {
            // The snapshot is the way back, so the usual words aren't true.
            let usual = t!("safe.i_cant_undo_this_one");
            reply.text = reply.text.replace(usual, t!("snapshots.can_go_back"));
        }
        let offers = reply.asks && !with_one && self.offers_snapshots();
        let reply = with_names(reply, &names);
        match offers {
            true => reply.choice(
                t!("snapshots.before_every_update"),
                snapshots::BEFORE_UPDATES,
            ),
            false => reply,
        }
    }

    /// Proposes to remove what nothing needs. When there is nothing, it offers
    /// other ways to make room.
    fn clean_up(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        match self.left_over() {
            Err(why) => Reply::sorry(why),
            Ok(left) if left.names.is_empty() => {
                Reply::say(t!("upkeep.nothing_is_left_over_every_package"))
                    .choice(t!("upkeep.my_biggest_files"), "show me my biggest files")
                    .choice(t!("upkeep.old_downloads"), "delete old downloads")
                    .choice(t!("upkeep.empty_the_trash"), "empty the trash")
            }
            Ok(left) => {
                let plan = Plan::new(
                    t!("upkeep.remove", in_words = left.in_words()),
                    vec![CLEAN_UP.to_string()],
                );
                with_names(self.propose(session, plan, progress), &left.names)
            }
        }
    }

    /// Returns the last update in this month's log, with the runs that came
    /// after it. `None` without one.
    fn last_update(&mut self) -> Option<(Run, Vec<Run>)> {
        let mut all = runs(&self.run_quietly(LOG).stdout);
        let at = all
            .iter()
            .rposition(|run| run.command.contains("upgrade"))?;
        let after = all.split_off(at + 1);
        Some((all.pop()?, after))
    }

    /// Returns when something last got its newest version, in words. `None` if this
    /// month's log has no such run.
    pub(super) fn last_time_updated(&mut self) -> Option<String> {
        let all = runs(&self.run_quietly(LOG).stdout);
        let last = all.iter().rev().find(|run| run.ended && run.newer > 0)?;
        Some(when_in_words(last))
    }

    /// Answers "did the update work?".
    ///
    /// It says yes only when the run has an end, no error is in the log and no
    /// package is half installed. Otherwise there is a button that finishes the
    /// job.
    fn did_it_update(&mut self) -> Reply {
        let Some((run, _)) = self.last_update() else {
            return Reply::say(t!("upkeep.there_was_no_update_this_month"))
                .choice(t!("upkeep.update_now"), "update everything");
        };
        let when = when_in_words(&run);
        let half = self.look_up("dpkg --audit");
        let half_done = !half.stdout.trim().is_empty();
        let fix = "$ sudo dpkg --configure -a";
        if !run.ended {
            if let Some(says) = self.what_installs() {
                return Reply::say(says);
            }
            if !self.look_up("pgrep -a 'apt|dpkg'").stdout.trim().is_empty() {
                return Reply::say(t!("upkeep.its_still_running"));
            }
            return Reply::sorry(t!("upkeep.no_the_update_was_cut_off", when = when))
                .choice(t!("upkeep.finish_it"), fix);
        }
        if let Some(error) = &run.error {
            return Reply::sorry(t!("upkeep.no_the_update_ended_with_an", when = when))
                .details(error.clone())
                .choice(t!("upkeep.finish_it"), fix);
        }
        if half_done {
            return Reply::sorry(t!("upkeep.not_all_of_it_the_update", when = when))
                .details(half.stdout.trim().to_string())
                .choice(t!("upkeep.finish_it"), fix);
        }
        let got = match run.newer {
            1 => "1 package got its newest version".to_string(),
            n => t!("upkeep.packages_got_their_newest_version", count = n),
        };
        let mut text = t!(
            "upkeep.yes_and_nothing_is_half_done",
            got = got,
            when = when
        );
        let waiting = self
            .look_up("apt list --upgradable 2>/dev/null")
            .stdout
            .lines()
            .filter(|line| line.contains("[upgradable"))
            .count();
        if waiting > 0 {
            text.push_str(&t!("upkeep.ready_since", count = waiting));
        }
        let mut reply = Reply::say(text);
        if waiting > 0 {
            reply = reply.choice(t!("upkeep.install_them"), "update everything");
        }
        self.after_updates(reply)
    }

    /// Answers "did it also clean up?". If that did not happen since the last
    /// update and something is left over, it proposes to do it now.
    fn did_it_clean_up(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        let cleaned = self.last_update().and_then(|(_, after)| {
            after
                .into_iter()
                .rev()
                .find(|run| run.command.contains("autoremove") && run.removed > 0)
        });
        if let Some(run) = cleaned {
            let gone = match run.removed {
                1 => "1 package that nothing needed is gone".to_string(),
                n => t!("upkeep.packages_that_nothing_needed_are_gone", count = n),
            };
            return Reply::say(t!(
                "upkeep.yes_since",
                gone = gone,
                run = when_in_words(&run)
            ));
        }
        match self.left_over() {
            Ok(left) if left.names.is_empty() => {
                Reply::say(t!("upkeep.there_was_nothing_to_clean_up"))
            }
            _ => {
                let mut reply = self.clean_up(session, progress);
                if reply.asks {
                    reply.text.insert_str(0, t!("upkeep.no_not_yet"));
                }
                reply
            }
        }
    }
}

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// Adds the names of the packages below the command, so a yes knows what it is
/// for. Only for a reply that asks.
fn with_names(mut reply: Reply, names: &[String]) -> Reply {
    if reply.asks && !names.is_empty() {
        let command = reply.details.take().unwrap_or_default();
        reply.details = Some(t!(
            "upkeep.to_remove",
            command = command,
            names = names.join(", ")
        ));
    }
    reply
}

/// Returns when the run began, such as "today at 9:17 PM". If the log does not
/// say it, that is "lately".
fn when_in_words(run: &Run) -> String {
    run.began
        .and_then(|began| Local.from_local_datetime(&began).earliest())
        .map_or("lately".to_string(), chats::on_day_and_time)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Each way to ask is read right, and orders about one app or one folder
    /// are left alone.
    #[test]
    fn upkeep_is_asked_for_in_many_ways() {
        use Upkeep::*;
        for (said, ask) in [
            ("update apps", Update),
            ("update my apps", Update),
            ("update everything", Update),
            ("update my system", Update),
            ("upgrade", Update),
            ("please update all my programs", Update),
            ("update apps and clean up", UpdateAndCleanUp),
            ("update the system and clean up after", UpdateAndCleanUp),
            ("install updates", Update),
            ("install all the updates", Update),
            ("check for updates and install them", Update),
            ("run the updates", Update),
            ("clean up", CleanUp),
            ("cleanup", CleanUp),
            ("clean old unneeded files", CleanUp),
            ("clean old uneeded files", CleanUp),
            ("clean up old packages", CleanUp),
            ("clean up my computer", CleanUp),
            ("remove unused packages", CleanUp),
            ("get rid of unneeded packages", CleanUp),
            ("delete old unused files", CleanUp),
            ("remove leftover packages i don't need anymore", CleanUp),
            ("was the update succesful?", DidItUpdate),
            ("was the update successful", DidItUpdate),
            ("did the update work?", DidItUpdate),
            ("did the updates finish", DidItUpdate),
            ("is the update done", DidItUpdate),
            ("how did the update go?", DidItUpdate),
            ("did it update everything", DidItUpdate),
            ("when did i last update", DidItUpdate),
            ("did it also clean old uneeded files?", DidItCleanUp),
            ("did it clean up", DidItCleanUp),
            ("does it clean up after itself", DidItCleanUp),
            ("did you remove the unused packages", DidItCleanUp),
        ] {
            assert_eq!(understand(said), Some(ask), "{said}");
        }
        for said in [
            "clean up my downloads",
            "clean up my desktop",
            "clean desktop",
            "clean the screen",
            "delete old files",
            "delete old downloads",
            "delete all files",
            "remove the update app",
            "update firefox",
            "update screen lock to 2 hours",
            "update talkos",
            "is there an update",
            "are there updates",
            "check for updates",
            "how do i update my system",
            "is my computer up to date",
            "did it work",
            "was it successful",
            "get up",
            "did you delete my chats",
            "do",
            "",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }

    /// A log with a good run, a cleaning run and a failed one is read right,
    /// and so is a trial run.
    #[test]
    fn ubuntus_own_log_is_read() {
        let log = "\nStart-Date: 2026-12-23  21:17:32\nCommandline: apt upgrade -y\n\
                   Requested-By: me (1000)\n\
                   Install: linux-image-7.0.0-9:amd64 (7.0.0-9.9, automatic)\n\
                   Upgrade: libc-bin:amd64 (2.43-1, 2.43-2), dracut:all (110-10, 110-11)\n\
                   End-Date: 2026-12-23  21:18:54\n\n\
                   Start-Date: 2026-12-23  21:25:00\nCommandline: apt-get autoremove -y\n\
                   Remove: old:amd64 (1), older:amd64 (2)\nEnd-Date: 2026-12-23  21:25:09\n\n\
                   Start-Date: 2026-12-24  08:00:00\nCommandline: apt upgrade\n\
                   Upgrade: x:amd64 (1, 2)\nError: Sub-process /usr/bin/dpkg returned an error code (1)\n";
        let all = runs(log);
        assert_eq!(
            (all[0].newer, all[0].ended, &all[0].error),
            (2, true, &None)
        );
        assert_eq!((all[1].removed, all[1].newer), (2, 0));
        assert!(all[2].error.is_some() && !all[2].ended);
        assert_eq!(
            would_go("Reading...\nRemv old [1]\nRemv older [2] [x]\n"),
            ["old", "older"]
        );
    }
}

// END OF FILE
