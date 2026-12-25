//! Taking care of the computer while nobody is at it: updates, what they
//! leave behind, and old things in the trash.
//!
//! Off until someone says yes, once and with their password. That yes allows
//! exactly one thing: starting and stopping the service that TalkOS brings
//! for it, which runs Ubuntu's own unattended updates. No password is kept,
//! and nothing else can be done with it. It begins when nobody has touched
//! the computer for a while, on mains power and with little else going on, and
//! stops between two packages as soon as someone is back. It never restarts
//! the computer, and settings files someone changed stay as they are.

use std::time::Duration;

use chrono::{DateTime, Local, TimeDelta};

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use super::speaking_up::{self, Topic};
use super::upkeep::{Act, Run};
use crate::core::exec::plan::{Plan, Undo};
use crate::core::settings::Housekeeping;
use crate::core::todos::{Kind, Todo};
use crate::t;

const SERVICE: &str = "talkos-housekeeping.service";
const UNIT: &str = "/usr/lib/systemd/system/talkos-housekeeping.service";
const RULE: &str = "/etc/polkit-1/rules.d/50-talkos-housekeeping.rules";
/// Where the package puts what the yes copies.
const RULE_FROM: &str = "/usr/share/talkos/housekeeping.rules";
/// Nobody touched the keyboard or the mouse for this long.
const AWAY: Duration = Duration::from_secs(10 * 60);
/// Someone is back.
const BACK: Duration = Duration::from_secs(60);
const APART: i64 = 20;
const LAST: &str = "housekeeping began";
const NOTED: &str = "housekeeping told";
const OFFERED: &str = "taking care of the computer";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Set(Housekeeping),
    /// "Do you keep my computer up to date?"
    HowIsIt,
    /// Take the permission back too.
    TakeBack,
}

const COMPUTER: &[&str] = &[
    "computer",
    "pc",
    "laptop",
    "machine",
    "system",
    "apps",
    "programs",
    "software",
    "everything",
    "it",
    "this",
    "things",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    if words.is_empty() || words.len() > 18 {
        return None;
    }
    if has(&["permission"]) && has(&["updates", "update", "housekeeping"]) {
        let back = said(&["take back", "take the permission", "remove", "revoke"]);
        return back.then_some(Wish::TakeBack);
    }
    let cares = said(&[
        "take care of",
        "look after",
        "taking care of",
        "looking after",
    ]) && has(&["computer", "pc", "laptop", "machine", "system"])
        || has(&["housekeeping", "upkeep"]);
    let updates = has(&[
        "update", "updates", "updating", "updated", "upgrade", "upgrades",
    ]) || said(&["up to date", "uptodate"]);
    let alone = has(&[
        "automatically",
        "automatic",
        "yourself",
        "itself",
        "themselves",
        "auto",
    ]) || said(&[
        "on its own",
        "on your own",
        "without asking",
        "without me",
        "in the background",
    ]) || said(&[
        "when im ",
        "while im ",
        "when i sleep",
        "while i sleep",
        "nobody is",
        "no one is",
        "at night",
        "overnight",
        "every day",
        "every night",
    ]) || said(&[
        "keep my",
        "keep the",
        "keep everything",
        "keep this",
        "keep it",
    ]);
    // "The updates" are the computer's, unless they are about something else.
    let the_updates = has(&["updates", "upgrades", "updating", "upgrading"])
        && !has(&[
            "remind", "about", "from", "on", "project", "send", "write", "news", "status",
        ]);
    let about = cares
        || updates && alone && (has(COMPUTER) || words.len() <= 7)
        || the_updates && (alone || said(&["take care of", "look after", "handle"]));
    if !about {
        return None;
    }
    let asks = [
        "do", "does", "are", "is", "who", "when", "how", "did", "what", "why", "will",
    ];
    let an_order = low.starts_with("do that")
        || !low.contains('?') && (low.starts_with("do the ") || low.starts_with("do all "));
    if asks.contains(&words[0]) && !an_order {
        return Some(Wish::HowIsIt);
    }
    let stops = has(&[
        "stop", "dont", "never", "no", "off", "disable", "quit", "not", "cancel",
    ]);
    let first = has(&["ask", "asking"]) && !said(&["without asking"]);
    if first && said(&["ask me", "ask first", "asking me"]) {
        return Some(Wish::Set(Housekeeping::AskFirst));
    }
    Some(Wish::Set(match stops {
        true => Housekeeping::Off,
        false => Housekeeping::EveryDay,
    }))
}

impl Assistant {
    pub(super) fn housekeeping(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            Wish::Set(Housekeeping::EveryDay) => self.take_care(session, progress),
            Wish::Set(how) => self.set_housekeeping(how),
            Wish::HowIsIt => self.how_is_the_housekeeping(),
            Wish::TakeBack => {
                self.keep_housekeeping(Housekeeping::Off);
                let plan = Plan::new(
                    t!("housekeeping.take_it_back"),
                    vec![format!("sudo rm -f {RULE}")],
                );
                self.propose(session, plan, progress)
            }
        }
    }

    fn keep_housekeeping(&mut self, how: Housekeeping) -> bool {
        let mut settings = self.settings.clone();
        settings.paco.housekeeping = how;
        if let Err(e) = settings.save() {
            self.log("WARN", &format!("the housekeeping isn't saved: {e}"));
            return false;
        }
        self.settings = settings;
        true
    }

    fn set_housekeeping(&mut self, how: Housekeeping) -> Reply {
        // A no is a no for good, also when nobody had asked yet.
        self.offers_once(OFFERED);
        let was = self.settings.paco.housekeeping;
        if !self.keep_housekeeping(how) {
            return Reply::sorry(t!("housekeeping.not_saved"));
        }
        if how != Housekeeping::EveryDay {
            self.look_up(&format!(
                "systemctl --no-ask-password stop --no-block {SERVICE}"
            ));
        }
        let reply = Reply::say(match how {
            Housekeeping::Off => t!("housekeeping.off"),
            Housekeeping::AskFirst => t!("housekeeping.asks_first"),
            Housekeeping::EveryDay => t!("housekeeping.on"),
        });
        match (was, how) {
            (Housekeeping::EveryDay, Housekeeping::Off) if self.has_the_permission() => reply
                .choice(
                    t!("housekeeping.the_permission_too"),
                    "take back the permission for updates",
                ),
            _ => reply,
        }
    }

    fn has_the_permission(&self) -> bool {
        // Only the system may look into that folder on some computers, so
        // this asks what counts: whether it may.
        let asked = format!(
            "pkcheck --action-id org.freedesktop.systemd1.manage-units --process $$ \
             --detail unit {SERVICE} --detail verb start >/dev/null 2>&1"
        );
        self.look_up(&asked).success()
    }

    /// The one yes. The password is asked for in the box, and goes nowhere
    /// else.
    fn take_care(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        self.offers_once(OFFERED);
        if !self.look_up(&format!("test -f {UNIT}")).success() {
            return Reply::sorry(t!("housekeeping.not_here"));
        }
        if self.has_the_permission() {
            return self.set_housekeeping(Housekeeping::EveryDay);
        }
        let commands = vec![
            format!("sudo install -m 644 {RULE_FROM} {RULE}"),
            "gsettings set org.gnome.desktop.privacy remove-old-trash-files true".to_string(),
        ];
        // Kept right away, and it does nothing without the permission.
        self.keep_housekeeping(Housekeeping::EveryDay);
        let mut plan = Plan::new(t!("housekeeping.let_me"), commands);
        plan.show_first = true;
        plan.undo = Some(Undo {
            done: t!("housekeeping.from_now_on").to_string(),
            commands: vec![
                format!("sudo rm -f {RULE}"),
                "gsettings set org.gnome.desktop.privacy remove-old-trash-files false".to_string(),
            ],
        });
        let mut reply = self.propose(session, plan, progress);
        if reply.asks {
            reply.text = [t!("housekeeping.what_it_does"), "\n\n", &reply.text].concat();
        }
        reply
    }

    fn how_is_the_housekeeping(&self) -> Reply {
        let how = self.settings.paco.housekeeping;
        let last = self.last_housekeeping();
        let reply = match (how, last) {
            (Housekeeping::EveryDay, _) if !self.has_the_permission() => {
                Reply::say(t!("housekeeping.lacks_the_permission"))
                    .choice(t!("housekeeping.yes_do"), "take care of my computer")
            }
            (Housekeeping::EveryDay, Some(run)) => {
                let when = run.when().map(super::chats::on_day_and_time);
                Reply::say(t!(
                    "housekeeping.does_it",
                    when = when.unwrap_or_default(),
                    count = run.count(Act::Newer)
                ))
            }
            (Housekeeping::EveryDay, None) => Reply::say(t!("housekeeping.does_it_soon")),
            (Housekeeping::AskFirst, _) => Reply::say(t!("housekeeping.asks_first")),
            (Housekeeping::Off, _) => Reply::say(t!("housekeeping.doesnt"))
                .choice(t!("housekeeping.yes_do"), "take care of my computer"),
        };
        match how {
            Housekeeping::Off => reply,
            _ => reply.choice(
                t!("housekeeping.stop"),
                "stop taking care of my computer by yourself",
            ),
        }
    }

    /// The last run of the package tools that came without anyone asking.
    fn last_housekeeping(&self) -> Option<Run> {
        let mut runs = self.package_runs();
        runs.retain(|run| run.by_itself() && run.count(Act::Newer) > 0);
        runs.pop()
    }

    /// The question for the hello, once ever.
    pub(super) fn may_i_take_care(&self) -> bool {
        self.settings.paco.housekeeping == Housekeeping::Off
            && !self.was_offered(OFFERED)
            && self.look_up(&format!("test -f {UNIT}")).success()
            && self.offers_once(OFFERED)
    }

    /// "Ask me first": when something waits, with the hello, once a day.
    pub(super) fn updates_that_wait(&self) -> Option<String> {
        const SAID: &str = "said that updates wait";
        let topic = Topic::all(speaking_up::Kind::Updates);
        let ask = self.settings.paco.housekeeping == Housekeeping::AskFirst;
        if !ask || self.is_private() || !self.may_bring_up(&topic, true) {
            return None;
        }
        let today = Local::now().date_naive().to_string();
        let said = self.parts.memory.get_value(SAID).ok()?;
        if said.as_deref() == Some(today.as_str()) {
            return None;
        }
        let list = self.look_up("apt list --upgradable 2>/dev/null").stdout;
        let count = list.lines().filter(|l| l.contains("[upgradable")).count();
        if count == 0 || self.parts.memory.set(SAID, &today).is_err() {
            return None;
        }
        self.brought_up.replace(Some(topic));
        Some(t!("housekeeping.updates_wait", count = count))
    }

    /// How long nobody touched the keyboard or the mouse. `None` when the
    /// desktop doesn't say.
    fn untouched_for(&self) -> Option<Duration> {
        let said = self.look_up(
            "gdbus call --session --timeout 2 --dest org.gnome.Mutter.IdleMonitor \
             --object-path /org/gnome/Mutter/IdleMonitor/Core \
             --method org.gnome.Mutter.IdleMonitor.GetIdletime",
        );
        // "(uint64 61423,)"
        let ms = said
            .stdout
            .split(|c: char| !c.is_ascii_digit())
            .filter(|n| !n.is_empty() && *n != "64")
            .find_map(|n| n.parse().ok())?;
        Some(Duration::from_millis(ms))
    }

    fn housekeeping_began(&self) -> Option<DateTime<Local>> {
        let kept = self.parts.memory.get_value(LAST).ok()??;
        let began = DateTime::parse_from_rfc3339(&kept).ok()?;
        Some(began.with_timezone(&Local))
    }

    /// Called now and then while nobody asks for anything. Begins, ends or
    /// says what came of it.
    pub fn keep_house(&mut self) {
        if self.settings.paco.housekeeping != Housekeeping::EveryDay {
            return;
        }
        let state = self
            .look_up(&format!("systemctl is-active {SERVICE}"))
            .stdout;
        let at_work = ["active", "activating", "deactivating"].contains(&state.trim());
        let Some(untouched) = self.untouched_for() else {
            return;
        };
        if at_work {
            if untouched < BACK && state.trim() != "deactivating" {
                self.my_updates_step_aside();
            }
            self.keeps_house = true;
            return;
        }
        if std::mem::take(&mut self.keeps_house) {
            self.note_the_housekeeping();
        }
        let now = Local::now();
        let lately = self
            .housekeeping_began()
            .is_some_and(|began| now - began < TimeDelta::hours(APART) && began <= now);
        if lately || untouched < AWAY || !self.has_little_to_do() {
            return;
        }
        // Written down first. When it can't start, it isn't tried all night.
        if self.parts.memory.set(LAST, &now.to_rfc3339()).is_err() {
            return;
        }
        let began = self.look_up(&format!(
            "systemctl --no-ask-password start --no-block {SERVICE}"
        ));
        self.keeps_house = began.success();
        if !began.success() {
            self.log("WARN", "the housekeeping may not start");
        }
    }

    /// It ends between two packages. The rest waits for the next time nobody
    /// is here.
    pub(super) fn my_updates_step_aside(&self) {
        self.look_up(&format!(
            "systemctl --no-ask-password stop --no-block {SERVICE}"
        ));
        let again = Local::now() - TimeDelta::hours(APART);
        let _ = self.parts.memory.set(LAST, &again.to_rfc3339());
    }

    /// Enough memory is free, and nothing else works hard.
    fn has_little_to_do(&self) -> bool {
        let said = self.look_up(
            "cut -d' ' -f1 /proc/loadavg; nproc; \
             awk '/^MemAvailable/ {print int($2/1024)}' /proc/meminfo",
        );
        let numbers: Vec<f64> = said
            .stdout
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        match numbers.as_slice() {
            [load, cores, free] => *load < cores * 0.5 && *free > 400.0,
            _ => false,
        }
    }

    /// For "what did you do while I was gone?" and the hello.
    fn note_the_housekeeping(&self) {
        // Only what came since the last time this was said.
        let earliest = Local::now() - TimeDelta::hours(6);
        let kept = self.parts.memory.get_value(NOTED).ok().flatten();
        let since = kept
            .and_then(|kept| DateTime::parse_from_rfc3339(&kept).ok())
            .map_or(earliest, |last| last.with_timezone(&Local).max(earliest));
        let mut names: Vec<String> = Vec::new();
        for run in self.package_runs() {
            if run.by_itself() && run.when().is_some_and(|when| when > since) {
                names.extend(run.named(Act::Newer));
            }
        }
        names.sort();
        names.dedup();
        if names.is_empty() {
            return;
        }
        let restart = self.look_up("test -f /var/run/reboot-required").success();
        let outcome = match restart {
            true => t!("housekeeping.a_restart_finishes_it"),
            false => "",
        };
        let names = super::changed::some_of(&names, 6);
        let did = t!("housekeeping.i_updated", names = names);
        self.note_run(&Todo::new(Kind::Do, &did), true, outcome);
        let _ = self.parts.memory.set(NOTED, &Local::now().to_rfc3339());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (wanted, text) = line.split_once('\t').unwrap();
            let got = match understand(text) {
                None => "no",
                Some(Wish::Set(Housekeeping::EveryDay)) => "on",
                Some(Wish::Set(Housekeeping::AskFirst)) => "ask",
                Some(Wish::Set(Housekeeping::Off)) => "off",
                Some(Wish::HowIsIt) => "how",
                Some(Wish::TakeBack) => "back",
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/housekeeping.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/housekeeping_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }
}
