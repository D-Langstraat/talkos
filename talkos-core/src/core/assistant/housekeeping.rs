//! Taking care of the computer while nobody is at it: updates, and apart from
//! them what they leave behind, with old things in the trash. Each has a row
//! of its own, see `update_rows`.
//!
//! Off until someone says yes, once and with their password. That yes allows
//! exactly this: starting and stopping the three services that TalkOS brings
//! for it. One runs Ubuntu's own unattended updates, one refreshes the snap
//! apps, one removes what no package needs. No password is kept, and nothing
//! else can be done with it. They begin one after the other when nobody has
//! touched the computer for a while, on mains power and with little else going
//! on, and stop between two packages as soon as someone is back. It never restarts
//! the computer, and settings files someone changed stay as they are.

use chrono::{DateTime, Local, TimeDelta};
use std::time::Duration;

use super::engine::{Assistant, OnProgress, Session};
use super::everyday::together;
use super::reply::Reply;
use super::speaking_up::{self, Topic};
use super::update_rows::{self, Part, There, Which, UPDATES};
use super::upkeep::{Act, Run};
use crate::core::desktop::preferences::how_long;
use crate::core::exec::plan::{Plan, Undo, Upkeep};
use crate::core::settings::{Housekeeping, Settings, Showing};
use crate::core::todos::{Kind, Todo};
use crate::t;

const SERVICE: &str = "talkos-housekeeping.service";
const SNAPS: &str = "talkos-snaps.service";
const TIDIES: &str = "talkos-clean-up.service";
/// Flatpak needs no administrator, so it runs as the person.
const FLATPAKS: &str = "talkos-flatpaks.service";
/// Says that the snaps are held because of TalkOS, so that they go on by
/// themselves when it is removed.
const HOLDS: &str = "/var/lib/talkos/holds-the-snaps";
const RULE: &str = "/etc/polkit-1/rules.d/50-talkos-housekeeping.rules";
/// Where the package puts what the yes copies.
const RULE_FROM: &str = "/usr/share/talkos/housekeeping.rules";
/// Someone is back.
const BACK: Duration = Duration::from_secs(60);
const APART: i64 = 20;
/// After so many days without a chance to run them, he says so.
const LATE: i64 = 3;
const LAST: &str = "housekeeping began";
const NOTED: &str = "housekeeping told";
const OFFERED: &str = "taking care of the computer";
pub(super) const CLEANING: &str = "tidying up on its own";
/// Less than this isn't worth a question.
const WORTH_IT: u64 = 300 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    Set(Which, Housekeeping),
    /// Snap apps update by themselves again, the way of the system.
    Themselves,
    /// "Update my snaps", right now.
    Now(Vec<Part>),
    /// "What would be updated?"
    WhatWaits,
    /// How many minutes without a hand on it count as away.
    Away(u32),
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
    if let Some(wish) = update_rows::understand(&low, &words) {
        return Some(wish);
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
    let alone = by_itself(&low);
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
        return Some(Wish::Set(Which::All, Housekeeping::AskFirst));
    }
    let how = match stops {
        true => Housekeeping::Off,
        false => Housekeeping::EveryDay,
    };
    Some(Wish::Set(Which::All, how))
}

/// Without anyone there, or without anyone asked. `low` has no apostrophes.
pub(super) fn by_itself(low: &str) -> bool {
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let word = |any: &[&str]| {
        low.split(|c: char| !c.is_alphanumeric())
            .any(|w| any.contains(&w))
    };
    word(&[
        "automatically",
        "automatic",
        "yourself",
        "itself",
        "themselves",
        "auto",
        "overnight",
    ]) || said(&[
        "on its own",
        "on your own",
        "without asking",
        "without me",
        "in the background",
        "when im ",
        "while im ",
        "when i sleep",
        "while i sleep",
        "nobody is",
        "nobodys",
        "no one is",
        "at night",
        "every day",
        "every night",
        "keep my",
        "keep the",
        "keep everything",
        "keep this",
        "keep it",
    ])
}

/// The service that does it, for those that need one of the system.
fn service(part: Part) -> &'static str {
    match part {
        Part::Snaps => SNAPS,
        Part::Flatpaks => FLATPAKS,
        Part::CleanUp => TIDIES,
        Part::System | Part::Firmware => SERVICE,
    }
}

fn how_it_is_now(what: &str, how: Housekeeping) -> String {
    match how {
        Housekeeping::Off => t!("updates.now_never", what = what),
        Housekeeping::AskFirst => t!("updates.now_ask", what = what),
        Housekeeping::EveryDay => t!("updates.now_away", what = what),
    }
}

impl Assistant {
    pub(super) fn housekeeping(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        match wish {
            Wish::Set(which, how) => self.choose_updates(session, &which, how, progress),
            Wish::Themselves => self.snaps_by_themselves(session, progress),
            Wish::Now(parts) => self.update_these(session, &parts, progress),
            Wish::WhatWaits => self.what_waits(),
            Wish::Away(minutes) => self.away_after(minutes),
            Wish::HowIsIt => self.how_is_the_housekeeping(),
            Wish::TakeBack => {
                let mut settings = self.settings.clone();
                for how in [
                    &mut settings.paco.housekeeping,
                    &mut settings.paco.snaps,
                    &mut settings.paco.flatpaks,
                    &mut settings.paco.clean_up,
                ] {
                    if *how == Housekeeping::EveryDay {
                        *how = Housekeeping::AskFirst;
                    }
                }
                let mut plan = Plan::new(
                    t!("housekeeping.take_it_back"),
                    vec![format!("sudo rm -f {RULE}")],
                );
                plan.sets = Some(Box::new(Upkeep {
                    paco: settings.paco,
                    // With the permission the trash stops emptying itself.
                    parts: vec![Part::CleanUp],
                    how: Housekeeping::AskFirst,
                }));
                self.propose(session, plan, progress)
            }
        }
    }

    fn keep_settings(&mut self, settings: Settings) -> bool {
        if let Err(e) = settings.save() {
            self.log("WARN", &format!("the housekeeping isn't saved: {e}"));
            return false;
        }
        self.settings = settings;
        true
    }

    /// The rows as they were picked, with what each of them brings along. The
    /// rest of the settings may have changed since the question.
    pub(super) fn keep_upkeep(&mut self, upkeep: &Upkeep) -> bool {
        let mut settings = self.settings.clone();
        let (now, picked) = (&mut settings.paco, &upkeep.paco);
        now.housekeeping = picked.housekeeping;
        now.snaps = picked.snaps;
        now.flatpaks = picked.flatpaks;
        now.clean_up = picked.clean_up;
        now.firmware = picked.firmware;
        if !self.keep_settings(settings) {
            return false;
        }
        let away = upkeep.how == Housekeeping::EveryDay;
        for part in &upkeep.parts {
            match part {
                Part::CleanUp => self.empties_the_trash(away),
                part if !away => self.steps_aside(*part),
                _ => {}
            }
            if away {
                // From now on it counts how long it takes to get to them.
                self.got_to(*part, Local::now());
            }
        }
        true
    }

    /// Whether this one service may be started without a password.
    fn may_start(&self, service: &str) -> bool {
        // Only the system may look into that folder on some computers, so
        // this asks what counts: whether it may.
        let asked = format!(
            "pkcheck --action-id org.freedesktop.systemd1.manage-units --process $$ \
             --detail unit {service} --detail verb start >/dev/null 2>&1"
        );
        self.look_up(&asked).success()
    }

    pub(super) fn has_the_permission(&self) -> bool {
        self.may_start(SERVICE)
    }

    /// One row, or all of them. Where it takes the password, there is one yes
    /// for everything together.
    fn choose_updates(
        &mut self,
        session: &mut Session,
        which: &Which,
        how: Housekeeping,
        progress: OnProgress,
    ) -> Reply {
        // A no is a no for good, also when nobody had asked yet.
        self.offers_once(OFFERED);
        self.offers_once(CLEANING);
        if matches!(which, Which::These(named) if named.contains(&Part::Firmware)) {
            self.look_at_the_hardware();
        }
        let there = self.what_gets_updated();
        let updates = || UPDATES.into_iter().filter(|part| there.has(*part));
        let parts: Vec<Part> = match which {
            Which::All => updates().collect(),
            Which::These(named) | Which::Only(named) => named.clone(),
            Which::AllBut(spared) => updates().filter(|part| !spared.contains(part)).collect(),
        };
        if let Some(part) = parts.iter().find(|part| !there.has(**part)) {
            return Reply::say(match part {
                Part::Firmware => t!("firmware.nothing").to_string(),
                part => t!("updates.none_here", what = part.in_words()),
            });
        }
        let mut settings = self.settings.clone();
        let mut asks_for_the_rest = false;
        for part in [UPDATES.as_slice(), &[Part::CleanUp, Part::Firmware]].concat() {
            let set = match part {
                Part::System => &mut settings.paco.housekeeping,
                Part::Snaps => &mut settings.paco.snaps,
                Part::Flatpaks => &mut settings.paco.flatpaks,
                Part::CleanUp => &mut settings.paco.clean_up,
                Part::Firmware => &mut settings.paco.firmware,
            };
            if parts.contains(&part) {
                // Firmware is never put in while nobody watches.
                *set = match how {
                    Housekeeping::EveryDay if part == Part::Firmware => Housekeeping::AskFirst,
                    how => how,
                };
            } else if matches!(which, Which::Only(_)) && *set == Housekeeping::EveryDay {
                *set = Housekeeping::AskFirst;
                asks_for_the_rest = true;
            }
        }
        let away = how == Housekeeping::EveryDay;
        let runs = |part: &&Part| [Part::System, Part::Snaps, Part::CleanUp].contains(part) && away;
        let services: Vec<&str> = parts.iter().filter(runs).map(|p| service(*p)).collect();
        if services.iter().any(|unit| {
            let file = format!("test -f /usr/lib/systemd/system/{unit}");
            !self.look_up(&file).success()
        }) {
            return Reply::sorry(t!("housekeeping.not_here"));
        }
        let lacks = services.iter().any(|unit| !self.may_start(unit));
        let upkeep = Upkeep {
            paco: settings.paco,
            parts: parts.clone(),
            how,
        };
        let mut commands = Vec::new();
        let mut back = Vec::new();
        if lacks {
            commands.push(format!("sudo install -m 644 {RULE_FROM} {RULE}"));
            back.push(format!("sudo rm -f {RULE}"));
        }
        // They would come at any time otherwise, whatever was picked here.
        let holds = parts.contains(&Part::Snaps) && !there.held;
        if holds {
            commands.push("sudo snap refresh --hold".to_string());
            commands.push(format!("sudo install -D -m 644 /dev/null {HOLDS}"));
            back.push("sudo snap refresh --unhold".to_string());
            back.push(format!("sudo rm -f {HOLDS}"));
        }
        let mut now = match (which, parts.as_slice()) {
            (_, [Part::Firmware]) if away => t!("updates.firmware_only_asks").to_string(),
            _ => how_it_is_now(&update_rows::in_words(&parts), how),
        };
        if asks_for_the_rest {
            now.push_str(t!("updates.asks_for_the_rest"));
        }
        if how == Housekeeping::Off && parts.contains(&Part::System) {
            now.push_str(&self.what_comes_anyway());
        }
        if commands.is_empty() {
            if !self.keep_upkeep(&upkeep) {
                return Reply::sorry(t!("housekeeping.not_saved"));
            }
            let reply = Reply::say(now);
            let gives_back = !away && self.runs_while_away(there).is_empty();
            return match gives_back && self.has_the_permission() {
                true => reply.choice(
                    t!("housekeeping.the_permission_too"),
                    "take back the permission for updates",
                ),
                false => reply,
            };
        }
        let mut plan = Plan::new(
            match lacks {
                true => t!("housekeeping.let_me"),
                false => t!("updates.hold_the_snaps"),
            },
            commands,
        );
        plan.show_first = true;
        plan.sets = Some(Box::new(upkeep));
        plan.undo = Some(Undo {
            done: now,
            commands: back,
        });
        let mut reply = self.propose(session, plan, progress);
        if reply.asks {
            let also = match holds {
                true => t!("updates.also_holds", days = LATE),
                false => String::new(),
            };
            reply.text = match lacks {
                // The question first, and the way back on the same page.
                true => [
                    t!("housekeeping.shall_i_while_away"),
                    "\n\n",
                    t!("housekeeping.what_it_does"),
                    &also,
                    "\n\n",
                    t!("housekeeping.taken_back_by"),
                ]
                .concat(),
                false => [t!("updates.why_hold"), &also, "\n\n", &reply.text].concat(),
            };
            // For who wants to see them. A yes covers them all the same.
            if self.settings.commands.show != Showing::Always {
                reply.all_details = reply.details.take();
            }
        }
        reply
    }

    /// Ubuntu puts its security fixes in by itself, whoever says what here.
    fn what_comes_anyway(&self) -> String {
        let said = self.look_up("apt-config dump APT::Periodic::Unattended-Upgrade 2>/dev/null");
        match said.stdout.contains("\"1\"") {
            true => t!("updates.security_comes_anyway").to_string(),
            false => String::new(),
        }
    }

    /// What was in the trash for 30 days goes with the tidying up. Where it
    /// was on before, it stays on.
    fn empties_the_trash(&self, on: bool) {
        const MINE: &str = "the trash empties because of me";
        const KEY: &str = "org.gnome.desktop.privacy remove-old-trash-files";
        let is_on = self.look_up(&format!("gsettings get {KEY}"));
        let is_on = is_on.stdout.trim() == "true";
        let mine = matches!(self.parts.memory.get_value(MINE), Ok(Some(is)) if is == "yes");
        if on && !is_on || !on && is_on && mine {
            self.look_up(&format!("gsettings set {KEY} {on}"));
            let _ = self.parts.memory.set(MINE, if on { "yes" } else { "no" });
        }
    }

    fn snaps_by_themselves(&mut self, session: &mut Session, progress: OnProgress) -> Reply {
        let there = self.what_gets_updated();
        if !there.snaps {
            return Reply::say(t!("updates.none_here", what = Part::Snaps.in_words()));
        }
        if !there.held {
            return Reply::say(t!("updates.snaps_do_already"));
        }
        let mut plan = Plan::new(
            t!("updates.let_the_snaps"),
            vec![
                "sudo snap refresh --unhold".to_string(),
                format!("sudo rm -f {HOLDS}"),
            ],
        );
        plan.undo = Some(Undo {
            done: t!("updates.snaps_on_their_own").to_string(),
            commands: vec!["sudo snap refresh --hold".to_string()],
        });
        self.propose(session, plan, progress)
    }

    /// For now, and only these.
    pub(super) fn update_these(
        &mut self,
        session: &mut Session,
        parts: &[Part],
        progress: OnProgress,
    ) -> Reply {
        let there = self.what_gets_updated();
        if let Some(part) = parts.iter().find(|part| !there.has(**part)) {
            return Reply::say(t!("updates.none_here", what = part.in_words()));
        }
        let commands: Vec<String> = parts.iter().flat_map(|part| self.newest(*part)).collect();
        let what = update_rows::in_words(parts);
        let plan = Plan::new(t!("updates.get_the_newest", what = what), commands);
        self.propose(session, plan, progress)
    }

    pub(super) fn newest(&self, part: Part) -> Vec<String> {
        match part {
            Part::System => self.update_commands(),
            Part::Snaps => vec!["sudo snap refresh".to_string()],
            Part::Flatpaks => vec!["flatpak update -y --noninteractive".to_string()],
            Part::CleanUp => vec![super::upkeep::CLEAN_UP.to_string()],
            Part::Firmware => Vec::new(),
        }
    }

    fn away_after(&mut self, minutes: u32) -> Reply {
        let mut settings = self.settings.clone();
        settings.paco.away_minutes = minutes;
        if !self.keep_settings(settings) {
            return Reply::sorry(t!("housekeeping.not_saved"));
        }
        let mut says = t!("updates.away_is", time = how_long(minutes));
        if self.runs_while_away(self.what_gets_updated()).is_empty() {
            says.push_str(t!("updates.nothing_runs_then"));
        }
        Reply::say(says)
    }

    /// "What would be updated?"
    pub(super) fn what_waits(&self) -> Reply {
        let there = self.what_gets_updated();
        let mut counts = Vec::new();
        let mut names = Vec::new();
        let mut all = 0;
        for part in UPDATES.into_iter().filter(|part| there.has(*part)) {
            let found = self.what_waits_for(part);
            if found.is_empty() {
                continue;
            }
            all += found.len();
            counts.push(match part {
                Part::Snaps => t!("updates.snap_apps", count = found.len()),
                Part::Flatpaks => t!("updates.flatpak_apps", count = found.len()),
                _ => t!("updates.of_the_system", count = found.len()),
            });
            names.push(found.join(", "));
        }
        if all == 0 {
            return Reply::say(t!("everyday.nothing_new_this_computer_looks_for"));
        }
        let mut says = t!("everyday.ready", count = all);
        if counts.len() > 1 {
            says = t!("updates.ready_of_each", counts = together(&counts));
        }
        Reply::say(says)
            .details(names.join("\n\n"))
            .choice(t!("everyday.install_them"), "update everything")
    }

    fn how_is_the_housekeeping(&self) -> Reply {
        let there = self.what_gets_updated();
        let set: Vec<(Part, Option<Housekeeping>)> = UPDATES
            .into_iter()
            .filter(|part| there.has(*part))
            .map(|part| (part, self.is_set(part, there)))
            .collect();
        let of = |how: Option<Housekeeping>| -> Vec<Part> {
            let same = set.iter().filter(|(_, is)| *is == how);
            same.map(|(part, _)| *part).collect()
        };
        let away = of(Some(Housekeeping::EveryDay));
        if away.contains(&Part::System) && !self.has_the_permission() {
            return Reply::say(t!("housekeeping.lacks_the_permission"))
                .choice(t!("housekeeping.yes_do"), "take care of my computer");
        }
        let mut says = Vec::new();
        for (parts, key) in [
            (away.clone(), "away"),
            (of(Some(Housekeeping::AskFirst)), "ask"),
            (of(None), "themselves"),
            (of(Some(Housekeeping::Off)), "never"),
        ] {
            if parts.is_empty() {
                continue;
            }
            let what = update_rows::in_words(&parts);
            says.push(match key {
                "away" => t!("updates.does_away", what = what),
                "ask" => t!("updates.does_ask", what = what),
                "themselves" => t!("updates.does_themselves", what = what),
                _ => t!("updates.does_never", what = what),
            });
        }
        if let Some(run) = self.last_housekeeping().filter(|_| !away.is_empty()) {
            let when = run.when().map(super::chats::on_day_and_time);
            says.push(t!(
                "housekeeping.last_time",
                when = when.unwrap_or_default(),
                count = run.count(Act::Newer)
            ));
        }
        let reply = Reply::say(says.join(" "));
        match away.is_empty() {
            true => reply.choice(t!("housekeeping.yes_do"), "take care of my computer"),
            false => reply.choice(
                t!("housekeeping.stop"),
                "stop taking care of my computer by yourself",
            ),
        }
    }

    /// The parts that he takes care of while nobody is there.
    pub(super) fn runs_while_away(&self, there: There) -> Vec<Part> {
        let on = |part: &Part| self.is_set(*part, there) == Some(Housekeeping::EveryDay);
        let all = [Part::System, Part::Snaps, Part::Flatpaks, Part::CleanUp];
        all.into_iter()
            .filter(|part| there.has(*part))
            .filter(on)
            .collect()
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
            && self.has_the_service()
            && self.offers_once(OFFERED)
    }

    fn has_the_service(&self) -> bool {
        let there = format!("test -f /usr/lib/systemd/system/{SERVICE}");
        self.look_up(&there).success()
    }

    /// Who said yes to updates before tidying up had a row of its own said it
    /// to both. It asks first until there is an answer, once ever.
    pub(super) fn may_i_go_on_tidying(&self) -> bool {
        self.settings.paco.housekeeping == Housekeeping::EveryDay
            && self.settings.paco.clean_up == Housekeeping::AskFirst
            && !self.was_offered(CLEANING)
            && self.has_the_service()
            && self.offers_once(CLEANING)
    }

    /// "Ask me first": when something waits, with the hello. Updates once a
    /// day, the rest once a week.
    pub(super) fn updates_that_wait(&self) -> Option<String> {
        let paco = &self.settings.paco;
        let asks = [
            paco.housekeeping,
            paco.snaps,
            paco.flatpaks,
            paco.clean_up,
            paco.firmware,
        ];
        if let Some(says) = self.late_ones() {
            return Some(says);
        }
        // Nobody who left everything alone gets asked about tidying up.
        let chose = self.was_offered(OFFERED) && asks.contains(&Housekeeping::AskFirst);
        if !chose || self.is_private() {
            return None;
        }
        let there = self.what_gets_updated();
        self.newer_ones(there)
            .or_else(|| self.left_over_ones())
            .or_else(|| self.newer_hardware(there))
    }

    /// Those that run while nobody is here, on a computer that is never left
    /// alone, or is off whenever it is.
    fn late_ones(&self) -> Option<String> {
        const SAID: &str = "said that updates are late";
        let paco = &self.settings.paco;
        let on = [paco.housekeeping, paco.snaps, paco.flatpaks];
        if self.is_private() || !on.contains(&Housekeeping::EveryDay) {
            return None;
        }
        let there = self.what_gets_updated();
        let late = self.late_parts(there);
        let topic = about_updates("late");
        if late.is_empty() || !self.may_ask_again(&topic, SAID, 1) || !self.asks_now(topic, SAID) {
            return None;
        }
        let mut says = t!(
            "updates.late",
            what = update_rows::in_words(&late),
            days = LATE
        );
        if late.contains(&Part::Snaps) && there.held {
            says.push_str(t!("updates.or_the_snaps_themselves"));
        }
        Some(says)
    }

    fn late_parts(&self, there: There) -> Vec<Part> {
        let now = Local::now();
        let long_ago = |part: &Part| match self.got_there(*part) {
            Some(when) => now - when >= TimeDelta::days(LATE),
            // It was chosen before this was written down.
            None => {
                self.got_to(*part, now);
                false
            }
        };
        let mut parts = self.runs_while_away(there);
        parts.retain(|part| *part != Part::CleanUp && long_ago(part));
        parts
    }

    /// When a part was last looked after to the end, or chosen.
    fn got_there(&self, part: Part) -> Option<DateTime<Local>> {
        let kept = self.parts.memory.get_value(&got(part)).ok()??;
        let when = DateTime::parse_from_rfc3339(&kept).ok()?;
        Some(when.with_timezone(&Local))
    }

    fn got_to(&self, part: Part, when: DateTime<Local>) {
        let _ = self.parts.memory.set(&got(part), &when.to_rfc3339());
    }

    fn newer_ones(&self, there: There) -> Option<String> {
        let parts = self.asks_first_about(there);
        let topic = Topic::all(speaking_up::Kind::Updates);
        if parts.is_empty() || !self.may_ask_again(&topic, "said that updates wait", 1) {
            return None;
        }
        let count: usize = parts.iter().map(|p| self.what_waits_for(*p).len()).sum();
        if count == 0 || !self.asks_now(topic, "said that updates wait") {
            return None;
        }
        Some(t!("housekeeping.updates_wait", count = count))
    }

    fn left_over_ones(&self) -> Option<String> {
        const SAID: &str = "said that something is left over";
        let topic = about_updates("left over");
        if self.settings.paco.clean_up != Housekeeping::AskFirst
            || !self.may_ask_again(&topic, SAID, 7)
        {
            return None;
        }
        let left = self
            .left_over()
            .ok()
            .filter(|left| left.bytes >= WORTH_IT)?;
        let size = crate::core::files::find::human_size(left.bytes);
        self.asks_now(topic, SAID)
            .then(|| t!("updates.left_over", count = left.names.len(), size = size))
    }

    fn newer_hardware(&self, there: There) -> Option<String> {
        const SAID: &str = "said that firmware waits";
        let topic = about_updates("firmware");
        if self.settings.paco.firmware != Housekeeping::AskFirst
            || !there.firmware
            || !self.may_ask_again(&topic, SAID, 7)
        {
            return None;
        }
        let names = self.hardware_with_updates();
        (!names.is_empty() && self.asks_now(topic, SAID))
            .then(|| t!("updates.firmware_waits", names = together(&names)))
    }

    fn may_ask_again(&self, topic: &Topic, said: &str, days: i64) -> bool {
        let last = self.parts.memory.get_value(said).ok().flatten();
        let last = last.and_then(|day| day.parse::<chrono::NaiveDate>().ok());
        let today = Local::now().date_naive();
        let long_ago = last.is_none_or(|day| (today - day).num_days() >= days);
        long_ago && self.may_bring_up(topic, true)
    }

    fn asks_now(&self, topic: Topic, said: &str) -> bool {
        let today = Local::now().date_naive().to_string();
        if self.parts.memory.set(said, &today).is_err() {
            return false;
        }
        self.brought_up.replace(Some(topic));
        true
    }

    /// The yes to one of these.
    pub(super) fn do_what_waits(
        &mut self,
        session: &mut Session,
        about: &str,
        progress: OnProgress,
    ) -> Reply {
        match about {
            "left over" => self.upkeep(session, super::upkeep::Upkeep::CleanUp, progress),
            "firmware" => self.newer_firmware(),
            "late" => {
                let parts = self.late_parts(self.what_gets_updated());
                let reply = self.update_these(session, &parts, progress);
                if reply.ok && !reply.asks {
                    for part in parts {
                        self.got_to(part, Local::now());
                    }
                }
                reply
            }
            _ => {
                let there = self.what_gets_updated();
                let parts = self.asks_first_about(there);
                self.update_these(session, &parts, progress)
            }
        }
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

    fn began(&self, part: Part) -> Option<DateTime<Local>> {
        let kept = self.parts.memory.get_value(&last(part)).ok()??;
        let began = DateTime::parse_from_rfc3339(&kept).ok()?;
        Some(began.with_timezone(&Local))
    }

    fn began_at(&self, part: Part, when: DateTime<Local>) -> bool {
        let when = when.to_rfc3339();
        self.parts.memory.set(&last(part), &when).is_ok()
    }

    /// Those that are at work right now.
    fn parts_at_work(&self, runs: &[Part]) -> Vec<(Part, bool)> {
        let of_the_system = [Part::System, Part::Snaps, Part::CleanUp];
        let units: Vec<&str> = of_the_system.iter().map(|part| service(*part)).collect();
        let said = self
            .look_up(&format!("systemctl is-active {}", units.join(" ")))
            .stdout;
        let mut found: Vec<(Part, String)> = of_the_system
            .into_iter()
            .zip(said.lines().map(|line| line.trim().to_string()))
            .collect();
        if runs.contains(&Part::Flatpaks) {
            let said = self.look_up(&format!("systemctl --user is-active {FLATPAKS}"));
            found.push((Part::Flatpaks, said.stdout.trim().to_string()));
        }
        found
            .into_iter()
            .filter(|(_, state)| ["active", "activating", "deactivating"].contains(&&**state))
            .map(|(part, state)| (part, state == "deactivating"))
            .collect()
    }

    /// Something of it runs, and may have to step aside soon.
    pub fn is_keeping_house(&self) -> bool {
        self.keeps_house
    }

    /// Called now and then while nobody asks for anything. Begins, ends or
    /// says what came of it.
    pub fn keep_house(&mut self) {
        let paco = &self.settings.paco;
        let any = [paco.housekeeping, paco.snaps, paco.flatpaks, paco.clean_up];
        let any = any.contains(&Housekeeping::EveryDay);
        let away = Duration::from_secs(u64::from(paco.away_minutes.max(1)) * 60);
        if !any && !self.wonders_about_the_hardware() {
            return;
        }
        let Some(untouched) = self.untouched_for() else {
            return;
        };
        if untouched > BACK {
            self.look_at_the_hardware();
        }
        // Someone is at the keys. There is only something to end then, and
        // what another run of the service began is seen the first time.
        let first = !std::mem::replace(&mut self.has_seen_the_house, true);
        if !any || untouched < BACK && !self.keeps_house && !first {
            return;
        }
        let runs = self.runs_while_away(self.what_gets_updated());
        let at_work = self.parts_at_work(&runs);
        if !at_work.is_empty() {
            for (part, ends) in at_work {
                // Tidying up takes seconds, and halfway is the worst place.
                if untouched < BACK && !ends && part != Part::CleanUp {
                    self.steps_aside(part);
                    self.again_soon(part);
                    // Halfway doesn't count.
                    if let Some(when) = self.cut_short.take() {
                        self.got_to(part, when);
                    }
                }
            }
            self.keeps_house = true;
            return;
        }
        if std::mem::take(&mut self.keeps_house) {
            self.note_the_housekeeping();
        }
        if untouched < away || !self.has_little_to_do() {
            return;
        }
        let now = Local::now();
        // One after the other. What updates leave behind goes last.
        for part in runs {
            let lately = self
                .began(part)
                .is_some_and(|began| now - began < TimeDelta::hours(APART) && began <= now);
            // Written down first. When it can't start, it isn't tried all
            // night.
            if lately || !self.began_at(part, now) {
                continue;
            }
            if !self.has_something_to_do(part) {
                if !self.is_metered() {
                    self.got_to(part, now);
                }
                continue;
            }
            self.keeps_house = self.starts(part);
            if self.keeps_house {
                self.cut_short = self.got_there(part);
                self.got_to(part, now);
                return;
            }
            self.log("WARN", &format!("not allowed to start {}", service(part)));
        }
    }

    fn has_something_to_do(&self, part: Part) -> bool {
        match part {
            Part::System | Part::Firmware => true,
            // Never when the running system is on the list.
            Part::CleanUp => self.left_over().is_ok_and(|left| !left.names.is_empty()),
            Part::Snaps | Part::Flatpaks => {
                !self.is_metered() && !self.what_waits_for(part).is_empty()
            }
        }
    }

    /// A phone's connection, or one that is paid for by the byte. The updates
    /// of the system look at that themselves.
    fn is_metered(&self) -> bool {
        self.look_up("nmcli -t -f GENERAL.METERED device show 2>/dev/null")
            .stdout
            .contains(":yes")
    }

    fn starts(&self, part: Part) -> bool {
        if let Some(command) = versions(part) {
            let now = self.look_up(command).stdout;
            let _ = self.parts.memory.set(&before(part), &now);
        }
        let unit = service(part);
        self.look_up(&match part {
            Part::Flatpaks => format!(
                "systemd-ac-power && systemd-run --user --quiet --collect --no-block \
                 --unit={unit} --property=Nice=19 flatpak update -y --noninteractive"
            ),
            _ => format!("systemctl --no-ask-password start --no-block {unit}"),
        })
        .success()
    }

    /// It ends between two packages.
    fn steps_aside(&self, part: Part) {
        let unit = service(part);
        self.look_up(&match part {
            Part::Flatpaks => format!("systemctl --user stop --no-block {unit}"),
            _ => format!("systemctl --no-ask-password stop --no-block {unit}"),
        });
    }

    /// The rest waits for the next time nobody is here.
    fn again_soon(&self, part: Part) {
        self.began_at(part, Local::now() - TimeDelta::hours(APART));
    }

    pub(super) fn my_updates_step_aside(&self) {
        self.steps_aside(Part::System);
        self.again_soon(Part::System);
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
        for part in [Part::Snaps, Part::Flatpaks] {
            names.extend(self.newer_since_it_began(part));
        }
        names.sort();
        names.dedup();
        let gone = self.package_runs().into_iter().rev();
        let gone: usize = gone
            .filter(|run| run.tidied_by_itself() && run.when().is_some_and(|when| when > since))
            .map(|run| run.count(Act::Gone))
            .sum();
        if names.is_empty() && gone == 0 {
            return;
        }
        let restart = self.look_up("test -f /var/run/reboot-required").success();
        let outcome = match restart {
            true => t!("housekeeping.a_restart_finishes_it"),
            false => "",
        };
        let updated = match names.is_empty() {
            true => String::new(),
            false => t!(
                "housekeeping.i_updated",
                names = super::changed::some_of(&names, 6)
            ),
        };
        let did = match (updated.is_empty(), gone) {
            (_, 0) => updated,
            (true, _) => t!("updates.i_tidied", count = gone),
            (false, _) => [&*updated, &t!("updates.i_tidied", count = gone)].join("; "),
        };
        self.note_run(&Todo::new(Kind::Do, &did), true, outcome);
        let _ = self.parts.memory.set(NOTED, &Local::now().to_rfc3339());
    }

    /// The apps that have another version than when it began, once.
    fn newer_since_it_began(&self, part: Part) -> Vec<String> {
        let Some(command) = versions(part) else {
            return Vec::new();
        };
        let Ok(Some(old)) = self.parts.memory.get_value(&before(part)) else {
            return Vec::new();
        };
        if old.is_empty() || self.parts.memory.set(&before(part), "").is_err() {
            return Vec::new();
        }
        let now = self.look_up(command).stdout;
        let changed = now.lines().filter(|line| !old.lines().any(|o| o == *line));
        changed
            .filter_map(|line| line.split('\t').next())
            .map(str::to_string)
            .collect()
    }
}

/// Where it is written down when a part ran.
fn last(part: Part) -> String {
    match part {
        Part::System => LAST.to_string(),
        part => format!("{LAST}: {}", service(part)),
    }
}

fn got(part: Part) -> String {
    format!("got to {}", service(part))
}

fn before(part: Part) -> String {
    format!("versions before {}", service(part))
}

/// Each app with what tells one version from the next. The packages of the
/// system have a log of their own.
fn versions(part: Part) -> Option<&'static str> {
    match part {
        Part::Snaps => Some("snap list 2>/dev/null | awk 'NR > 1 {print $1 \"\\t\" $3}'"),
        Part::Flatpaks => Some("flatpak list --app --columns=name,active 2>/dev/null"),
        _ => None,
    }
}

fn about_updates(what: &str) -> Topic {
    Topic {
        kind: speaking_up::Kind::Updates,
        about: what.to_string(),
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
                Some(Wish::Set(_, Housekeeping::EveryDay)) => "on",
                Some(Wish::Set(_, Housekeeping::AskFirst)) => "ask",
                Some(Wish::Set(_, Housekeeping::Off)) => "off",
                Some(Wish::HowIsIt) => "how",
                Some(Wish::TakeBack) => "back",
                Some(_) => "else",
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
