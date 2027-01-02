// ============================================================================
// File: talkos-core/src/core/assistant/updating.rs
// Module: Updating (what is being installed right now)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What is being installed or updated at this very moment, and by whom.
//
//   - Ubuntu writes all of it down while it happens: the lock that only one
//     can hold, a log with what a run is going to do, and one with every
//     package it touches.
//   - This only reads along, and only while someone asks or waits. How long
//     it will still take is written nowhere, so that is never said.
//   - When Paco wants to install something and another program holds the
//     lock, the engine comes here to wait for it.
// ============================================================================

use chrono::NaiveDateTime;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use super::chats;
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::reply::{Progress, Reply};
use super::upkeep::Act;
use crate::core::exec::plan::Plan;
use crate::core::exec::runner;
use crate::core::exec::situation::Holder;
use crate::t;

/// Nobody waits longer than this for a lock.
///
/// After that, waiting ends with a word about it.
const LONGEST: Duration = Duration::from_secs(90 * 60);
/// The pause between two looks at the lock while waiting.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

/// What someone wants to know about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// "What's updating?"
    What,
    /// "Can I shut down now?"
    MayItGoOff,
}

// ============================================================================
// Public API: Reading a Question
// ============================================================================

/// Returns what is asked, or None if the sentence is about something else.
///
/// It works with lists of words. "Can I" together with a word for switching off
/// is one question. A word for installing together with one for "now" is the
/// other.
pub(super) fn understand(text: &str) -> Option<Ask> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    if words.len() < 2 || words.len() > 16 {
        return None;
    }
    let off = said(&[
        "shut down",
        "shutdown",
        "shut it down",
        "shut this down",
        "shut the computer",
        "turn off",
        "turn it off",
        "turn this off",
        "turn the computer off",
        "power off",
        "power down",
        "switch off",
        "switch it off",
        "restart",
        "reboot",
        "unplug",
        "close the lid",
        "pull the plug",
        "shut the lid",
    ]) && !has(&[
        "wifi",
        "bluetooth",
        "screen",
        "light",
        "sound",
        "mic",
        "microphone",
        "app",
    ]);
    let may = said(&[
        "can i",
        "may i",
        "could i",
        "is it safe",
        "is it ok",
        "is it okay",
        "safe to",
        "ok to",
        "okay to",
        "ok if i",
        "okay if i",
        "should i wait",
        "do i have to wait",
        "do i need to wait",
        "will it hurt",
        "is it fine",
        "fine to",
        "alright to",
        "bad to",
        "is it bad",
    ]);
    if off && may && !has(&["how", "why", "set", "schedule"]) {
        return Some(Ask::MayItGoOff);
    }
    let doing = has(&["updating", "installing", "upgrading"]);
    let named = has(&[
        "update",
        "updates",
        "upgrade",
        "upgrades",
        "install",
        "installs",
        "installation",
        "installed",
    ]);
    let now = has(&[
        "now",
        "running",
        "happening",
        "currently",
        "still",
        "busy",
        "progress",
        "moment",
    ]) || said(&[
        "going on",
        "in the background",
        "how far",
        "how much is left",
        "how many are left",
    ]);
    let asks = has(&[
        "what",
        "whats",
        "which",
        "is",
        "are",
        "who",
        "whos",
        "anything",
        "something",
        "how",
        "show",
        "see",
        "does",
        "tell",
        "still",
        "where",
    ]);
    // "Why is it updating", "how do I install", "is Gimp installed" and "what
    // needs updating" are about something else.
    let other = has(&[
        "why",
        "when",
        "need",
        "needs",
        "should",
        "can",
        "could",
        "want",
        "please",
        "talkos",
        "after",
        "before",
        "last",
        "yesterday",
        "stop",
        "cancel",
        "dont",
        "my",
        "did",
        "was",
        "were",
        "have",
        "has",
        "available",
        "waiting",
        "new",
        "today",
        "tomorrow",
        "every",
        "always",
        "never",
    ]) || said(&["how do", "how to", "instead"]);
    let fits = asks && !other && (doing || named && now);
    // "Which version of Firefox is installed now" is one name too many.
    let clear = doing || has(&["being"]) || !has(&["installed", "version"]);
    (fits && clear).then_some(Ask::What)
}

// ============================================================================
// Internal Helpers: Reading the System
// ============================================================================

/// Who holds Ubuntu's lock for installing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum By {
    /// Its own updates, a while after starting and once a day.
    ///
    /// This is the program unattended-upgrades.
    Ubuntu,
    /// The updates that TalkOS starts while nobody is there.
    MyUpdates,
    /// Something that was asked for here.
    Mine,
    /// The software store, or the service behind it.
    Store,
    /// Ubuntu's window for updates.
    Updater,
    /// Someone typed it into a terminal.
    Terminal,
    /// Any other program, with its name. The name can be empty.
    Other(String),
}

/// Finds out who holds the lock.
///
/// `holder` has the command that holds it, then the one that started that, and
/// so on: the program that began it stands furthest away. So the names of
/// known starters are looked for in the whole chain.
pub(super) fn who(holder: &Holder) -> By {
    let any = |part: &str| holder.commands.iter().any(|c| c.contains(part));
    let group = holder.group.as_str();
    // First, because these updates run the same program as Ubuntu's own.
    if group.contains("talkos-housekeeping") {
        return By::MyUpdates;
    }
    if any("unattended-upgrade") || any("apt.systemd.daily") || group.contains("apt-daily") {
        return By::Ubuntu;
    }
    if any("update-manager") || any("aptd") || any("software-properties") {
        return By::Updater;
    }
    if any("packagekitd") || any("gnome-software") || any("snap-store") || any("app-center") {
        return By::Store;
    }
    if any("talkosd") {
        return By::Mine;
    }
    let shells = ["bash", "zsh", "fish", "sh", "ptyxis", "gnome-terminal"];
    // Returns the bare name of a program: "bash" for "/bin/bash" or "-bash". A
    // shell that someone signed in with has the "-".
    let program = |command: &String| -> String {
        let first = command.split_whitespace().next().unwrap_or_default();
        first
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .trim_start_matches('-')
            .to_string()
    };
    // The first command holds the lock itself, so a shell only means a terminal
    // when it is further up.
    if holder
        .commands
        .iter()
        .skip(1)
        .any(|c| shells.iter().any(|s| program(c).starts_with(s)))
    {
        return By::Terminal;
    }
    By::Other(holder.commands.first().map(program).unwrap_or_default())
}

/// How far a run is, as far as that is written down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Live {
    /// The one it is working on.
    pub package: Option<String>,
    /// How many packages are done.
    pub done: usize,
    /// How many there are in all. None when that is not known.
    pub of: Option<usize>,
}

/// Returns the time at the start of a line in a log, or None if there is none.
fn time_of(line: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(line.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()
}

/// Reads from the log of dpkg how far a run is.
///
/// A line looks like "2026-12-25 09:37:01 status installed firefox:amd64 1.0".
/// Only lines from `since` on count. `all` has the names that belong to this
/// run: others, such as man-db, are not counted as done.
pub(super) fn from_the_log(
    dpkg: &str,
    since: NaiveDateTime,
    all: Option<&BTreeSet<String>>,
) -> Live {
    let mut done = BTreeSet::new();
    let mut at = None;
    for line in dpkg.lines() {
        if time_of(line).is_none_or(|time| time < since) {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().skip(2).collect();
        let name = |word: &str| word.split(':').next().unwrap_or(word).to_string();
        match words.as_slice() {
            ["status", "installed", package, ..] => {
                let package = name(package);
                // A set, because dpkg can report the same package as installed
                // more than once.
                if all.is_none_or(|all| all.contains(&package)) {
                    done.insert(package);
                }
            }
            ["install" | "upgrade" | "configure" | "remove" | "purge", package, ..] => {
                at = Some(name(package)).filter(|p| p != "<none>");
            }
            _ => {}
        }
    }
    Live {
        package: at,
        done: done.len(),
        of: all.map(BTreeSet::len).filter(|n| *n > 0),
    }
}

/// Returns when Ubuntu's own updates last began and all that they are going to
/// do. They work in small steps, so the log of the packages does not say it.
///
/// The line looks like "2026-12-25 06:12:01,123 INFO Packages that will be
/// upgraded: a b c". `None` without one, or with nothing in it.
fn whole_plan(log: &str) -> Option<(NaiveDateTime, BTreeSet<String>)> {
    let line = log
        .lines()
        .rfind(|line| line.contains("that will be upgraded:"))?;
    let (_, names) = line.split_once("upgraded:")?;
    let names: BTreeSet<String> = names.split_whitespace().map(str::to_string).collect();
    Some((time_of(line)?, names)).filter(|(_, names)| !names.is_empty())
}

/// Returns the snap app that is being changed right now, or None.
///
/// `changes` is the output of `snap changes`, with lines such as
/// `12  Doing  today at 15:01 MST  -  Auto-refresh snap "firefox"`.
fn snap_at_work(changes: &str) -> Option<String> {
    let line = changes
        .lines()
        .rfind(|line| line.split_whitespace().nth(1) == Some("Doing"))?;
    let what = line
        .split("  ")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .last()?;
    // Split at the quotes, every second piece is what stood between two of
    // them.
    let names: Vec<&str> = what.split('"').skip(1).step_by(2).collect();
    Some(match names.is_empty() {
        true => what.to_string(),
        false => names.join(", "),
    })
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns who is at it, and how far, as one sentence. `None` when nothing is
    /// being installed.
    pub(super) fn what_installs(&self) -> Option<String> {
        if let Some(holder) = self.parts.world.who_installs() {
            let by = who(&holder);
            let live = self.how_far(&by, &holder);
            return Some([says_who(&by), says_how_far(&live, &holder)].concat());
        }
        let snap = self.look_up("snap changes 2>/dev/null | tail -n 6").stdout;
        snap_at_work(&snap).map(|what| t!("updating.snap", what = what))
    }

    /// Returns how far the run is that `holder` is doing. What is not written
    /// down stays empty.
    fn how_far(&self, by: &By, holder: &Holder) -> Live {
        let dpkg = self.look_up("tail -n 6000 /var/log/dpkg.log").stdout;
        if matches!(by, By::Ubuntu | By::MyUpdates) {
            let log = self.look_up(
                "tail -c 20000 /var/log/unattended-upgrades/unattended-upgrades.log 2>/dev/null",
            );
            if let Some((since, all)) = whole_plan(&log.stdout) {
                // One from an earlier day says nothing about this run.
                if holder.since.is_none_or(|began| since >= began) {
                    return from_the_log(&dpkg, since, Some(&all));
                }
            }
        }
        let runs = self.package_runs();
        let open = runs.last().filter(|run| !run.has_ended());
        match open.and_then(|run| Some((run.began?, run))) {
            Some((since, run)) => from_the_log(&dpkg, since, Some(&run.all_names())),
            None => Live::default(),
        }
    }

    /// Answers one of the two questions, from a fresh look at the system.
    pub(super) fn updating(&mut self, ask: Ask) -> Reply {
        let busy = self.what_installs();
        match (ask, busy) {
            (Ask::What, Some(says)) => Reply::say(says),
            (Ask::What, None) => {
                let nothing = t!("updating.nothing");
                match self.the_last_one() {
                    Some(last) => Reply::say([nothing, " ", &last].concat()),
                    None => Reply::say(nothing),
                }
            }
            (Ask::MayItGoOff, Some(says)) => Reply::say(t!("updating.better_not_yet", says = says)),
            (Ask::MayItGoOff, None) if self.download.is_going() => {
                Reply::say(t!("updating.a_model_is_on_its_way"))
            }
            (Ask::MayItGoOff, None) => Reply::say(t!("updating.go_ahead"))
                .choice(t!("updating.shut_down"), "shut down the computer"),
        }
    }

    /// Returns a sentence about the last run that ended, such as "The last one
    /// ended today at 2:31 PM: Ubuntu's own, 11 packages." `None` without one.
    fn the_last_one(&self) -> Option<String> {
        let runs = self.package_runs();
        let run = runs.iter().rev().find(|run| run.has_ended())?;
        let when = chats::on_day_and_time(run.over()?);
        let count = run.count(Act::New) + run.count(Act::Newer);
        let gone = run.count(Act::Gone);
        Some(match (count, gone) {
            (0, 0) => return None,
            (0, _) => t!("updating.last_removed", when = when, count = packages(gone)),
            _ if run.by_itself() => t!("updating.last_own", when = when, count = packages(count)),
            _ => t!("updating.last", when = when, count = packages(count)),
        })
    }

    /// Called when something else is installing, and `plan` can't start before that
    /// is done. Asks whether to wait for it.
    ///
    /// Paco's own updates are not worth a question: they step aside.
    pub(super) fn offer_to_wait(
        &mut self,
        session: &mut Session,
        plan: Plan,
        progress: OnProgress,
    ) -> Reply {
        let holder = self.parts.world.who_installs();
        if holder.as_ref().is_none_or(|h| who(h) == By::MyUpdates) {
            // What someone asks for goes before my own updates.
            return self.wait_and_go_on(session, plan, progress);
        }
        let says = self
            .what_installs()
            .unwrap_or_else(|| t!("updating.someone").to_string());
        let shown = plan.commands.join("\n");
        session.pending = Some(Pending::AfterInstalling(plan));
        Reply::ask(t!("updating.shall_i_wait", says = says), "yes").details(shown)
    }

    /// Looks now and then until the lock is free, and then does what was asked for.
    ///
    /// Ends early when the user stops it or when it takes longer than LONGEST.
    /// `progress` shows whom it is waiting for.
    pub(super) fn wait_and_go_on(
        &mut self,
        session: &mut Session,
        plan: Plan,
        progress: OnProgress,
    ) -> Reply {
        let began = Instant::now();
        let pause = LOOK_AGAIN.min(self.patience);
        let (mut free, mut asked_mine, mut shown) = (0, false, String::new());
        // Free twice in a row, because a run in several steps lets go of the
        // lock between them.
        while free < 2 {
            if runner::stopping() {
                return Reply::say(t!("updating.stopped_waiting"));
            }
            if began.elapsed() > LONGEST {
                return Reply::sorry(t!("updating.still_busy"));
            }
            match self.parts.world.who_installs() {
                // Between two steps it lets go for a moment.
                None => free += 1,
                Some(holder) => {
                    free = 0;
                    if who(&holder) == By::MyUpdates && !asked_mine {
                        asked_mine = true;
                        self.my_updates_step_aside();
                    }
                    let says = match who(&holder) {
                        By::MyUpdates => t!("updating.mine_step_aside").to_string(),
                        _ => t!(
                            "updating.waiting",
                            says = self.what_installs().unwrap_or_default()
                        ),
                    };
                    if says != shown {
                        progress(Progress::Doing(says.clone()));
                        shown = says;
                    }
                }
            }
            if free < 2 {
                std::thread::sleep(pause);
            }
        }
        self.propose(session, plan, progress)
    }
}

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// Returns "1 package" or "3 packages", translated.
fn packages(count: usize) -> String {
    match count {
        1 => t!("updating.one_package").to_string(),
        n => t!("updating.packages", count = n),
    }
}

/// Returns the sentence that says who is installing.
fn says_who(by: &By) -> String {
    match by {
        By::Ubuntu => t!("updating.ubuntu").to_string(),
        By::MyUpdates => t!("updating.my_updates").to_string(),
        By::Mine => t!("updating.mine").to_string(),
        By::Store => t!("updating.store").to_string(),
        By::Updater => t!("updating.updater").to_string(),
        By::Terminal => t!("updating.terminal").to_string(),
        By::Other(program) if program.is_empty() => t!("updating.someone").to_string(),
        By::Other(program) => t!("updating.another_program", program = program),
    }
}

/// Returns the sentence that says how far it is, to go behind the one from
/// `says_who`.
fn says_how_far(live: &Live, holder: &Holder) -> String {
    match (&live.package, live.of) {
        (Some(package), Some(of)) if live.done < of => t!(
            "updating.at_package_of",
            at = live.done + 1,
            of = of,
            package = package
        ),
        (Some(_), Some(_)) => t!("updating.finishing").to_string(),
        (Some(package), None) => t!("updating.at_package", package = package),
        (None, _) => {
            // Without a package yet, "apt update" only looks for what is new.
            // Anything else is getting its files.
            let looks = |c: &String| c.contains("update") && !c.contains("upgrade");
            match holder.commands.first().is_some_and(looks) {
                true => t!("updating.only_looking").to_string(),
                false => t!("updating.getting").to_string(),
            }
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Both questions are found, and sentences close to them are not taken for
    /// one.
    #[test]
    fn what_is_asked() {
        for ask in [
            "what's updating?",
            "is something installing right now",
            "what is being installed at the moment?",
            "which program is updating",
            "is an update still running?",
            "how far is the update now",
            "show me what is updating",
        ] {
            assert_eq!(understand(ask), Some(Ask::What), "{ask}");
        }
        for ask in [
            "can I shut down now?",
            "is it safe to turn it off",
            "is it ok if i restart",
            "should i wait before I power off?",
            "may I close the lid",
        ] {
            assert_eq!(understand(ask), Some(Ask::MayItGoOff), "{ask}");
        }
        for other in [
            "why is it updating?",
            "is gimp installed?",
            "which version of firefox is installed now",
            "how do I install gimp",
            "shut down now",
            "what needs updating",
            "can I turn off the wifi?",
            "when did you last update",
            "update everything now",
            "how can I turn off the computer at eight",
        ] {
            assert_eq!(understand(other), None, "{other}");
        }
    }

    /// Makes the holder of a lock for a test, with this chain of commands.
    fn holder(commands: &[&str], group: &str) -> Holder {
        Holder {
            commands: commands.iter().map(|c| c.to_string()).collect(),
            group: group.into(),
            since: None,
        }
    }

    /// Each kind of starter is told from its commands and its service.
    #[test]
    fn who_started_it() {
        let ubuntu = [
            "/usr/bin/python3 /usr/bin/unattended-upgrade",
            "/bin/sh /usr/lib/apt/apt.systemd.daily install",
        ];
        assert_eq!(
            who(&holder(&ubuntu, "/system.slice/apt-daily-upgrade.service")),
            By::Ubuntu
        );
        // The same program, started for me.
        assert_eq!(
            who(&holder(
                &ubuntu,
                "/system.slice/talkos-housekeeping.service"
            )),
            By::MyUpdates
        );
        assert_eq!(
            who(&holder(
                &[
                    "apt-get install -y cowsay",
                    "sudo apt-get install -y cowsay",
                    "/usr/bin/talkosd"
                ],
                ""
            )),
            By::Mine
        );
        assert_eq!(
            who(&holder(
                &["apt install gimp", "sudo apt install gimp", "-bash"],
                ""
            )),
            By::Terminal
        );
        assert_eq!(who(&holder(&["/usr/libexec/packagekitd"], "")), By::Store);
        assert_eq!(
            who(&holder(&["/opt/thing/setup --all"], "")),
            By::Other("setup".into())
        );
    }

    /// The newest plan is used, only its own packages count, and the sentence
    /// has the right numbers.
    #[test]
    fn how_far_it_is() {
        let log = "2026-12-25 06:00:00,001 INFO Packages that will be upgraded: old\n\
                   2026-12-25 09:00:00,001 INFO Packages that will be upgraded: bash cups vim\n";
        let (since, all) = whole_plan(log).unwrap();
        assert_eq!(all.len(), 3);
        let dpkg = "2026-12-25 08:59:59 status installed before:amd64 1\n\
                    2026-12-25 09:00:02 upgrade bash:amd64 5.2 5.3\n\
                    2026-12-25 09:00:04 status installed bash:amd64 5.3\n\
                    2026-12-25 09:00:04 status installed man-db:amd64 2\n\
                    2026-12-25 09:00:05 upgrade cups:amd64 2.4 2.5\n";
        let live = from_the_log(dpkg, since, Some(&all));
        assert_eq!(
            live,
            Live {
                package: Some("cups".into()),
                done: 1,
                of: Some(3)
            }
        );
        let says = says_how_far(&live, &holder(&[], ""));
        assert_eq!(says.trim(), "It's at package 2 of 3, cups.");
        // Nothing of it was touched yet.
        let none = from_the_log("", since, Some(&all));
        assert_eq!((none.package, none.done), (None, 0));
    }

    /// A snap app that is being changed is named, and one that is done is not.
    #[test]
    fn a_snap_at_work() {
        let changes = "11   Done    today at 14:01 MST  today at 14:02 MST  Refresh \"vlc\" snap\n\
                       12   Doing   today at 15:01 MST  -                   Auto-refresh snap \"firefox\"\n";
        assert_eq!(snap_at_work(changes).as_deref(), Some("firefox"));
        assert_eq!(snap_at_work(changes.lines().next().unwrap()), None);
    }
}

// END OF FILE
