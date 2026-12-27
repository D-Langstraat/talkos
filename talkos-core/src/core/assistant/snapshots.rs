//! Snapshots of the system: one before every update when someone wants that,
//! one whenever they ask, and "go back to before the update".
//!
//! Timeshift makes them, so they are plain folders that also other programs
//! can read, and an Ubuntu stick can put one back when a computer no longer
//! starts. Going back happens at a start, before anyone can sign in, because
//! then nothing is in use. What is in the home folders is in none of them and
//! stays as it is.
//!
//! No model gets near them. A command that it came up with and that names
//! them is refused, whatever else it does.

use std::path::Path;

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

use super::changed::{some_of, times_in, From};
use super::chats::on_day_and_time;
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::kept::Kept;
use super::reply::{Progress, Reply};
use super::upkeep::{self, Act};
use crate::core::desktop::PowerAction;
use crate::core::exec::floor::Reach;
use crate::core::exec::plan::Plan;
use crate::core::files::find::human_size;
use crate::core::settings::Housekeeping;
use crate::t;

const TOOL: &str = "/usr/lib/talkos/snapshot";
const INSTALL: &str = "sudo apt-get install -y timeshift";
/// Said by the buttons.
pub(super) const BEFORE_UPDATES: &str = "back up the system before every update";
const UPDATE_WITHOUT: &str = "update everything without a snapshot";
/// On the shelf from the yes until the hello after it.
const GOING_BACK: &str = "going back to a snapshot";

/// Before an update, and one that is an hour old will do.
pub(super) fn before_updates() -> String {
    format!("sudo {TOOL} make updates 1")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Which {
    /// From before the last update.
    BeforeTheUpdate,
    Last,
    /// The one from that day, or the last one before it.
    At(DateTime<Local>),
    /// From before the system went back the last time.
    BeforeGoingBack,
    /// Exactly this one, from a button.
    Named(String),
    All,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    Make,
    BeforeUpdates(bool),
    Back(Which),
    List,
    Forget(Which),
    What,
    UpdateWithout,
}

const SYSTEM: &[&str] = &[
    "system",
    "computer",
    "pc",
    "laptop",
    "machine",
    "ubuntu",
    "os",
    "everything",
];
const UPDATE: &[&str] = &[
    "update",
    "updates",
    "updating",
    "updated",
    "upgrade",
    "upgrades",
    "upgrading",
];
/// A part of the computer that has its own way back.
const A_PART: &[&str] = &[
    "sound",
    "volume",
    "font",
    "fonts",
    "wallpaper",
    "background",
    "theme",
    "color",
    "colors",
    "dark",
    "light",
    "layout",
    "dock",
    "clock",
    "window",
    "windows",
    "screen",
    "chat",
    "chats",
    "setting",
    "settings",
    "language",
    "keyboard",
    "mouse",
    "essay",
    "document",
    "file",
    "files",
    "folder",
    "photo",
    "photos",
    "password",
    "name",
    "size",
    "text",
    "time",
    "bar",
    "workspace",
];

/// "A backup of the system", "the last system backup": what people call a
/// snapshot, all with the one word that the rest here goes by.
pub(super) fn by_one_name(low: &str) -> String {
    let mut low = low
        .replace("snap shot", "snapshot")
        .replace("restore point", "snapshot")
        .replace("recovery point", "snapshot")
        .replace("back up", "backup")
        .replace("back-up", "backup")
        .replace("backing up", "backup")
        .replace("backed up", "backup")
        .replace("system backup", "snapshot");
    for whole in ["", "whole ", "entire "] {
        for system in ["operating system", "system", "os", "ubuntu"] {
            for whose in ["the ", "my ", "this ", "our ", ""] {
                let system = [whose, whole, system].concat();
                let named = |low: &str, said: &str| -> Option<usize> {
                    let at = low.find(said)?;
                    let next = low[at + said.len()..].chars().next();
                    next.is_none_or(|c| !c.is_alphanumeric()).then_some(at)
                };
                for (said, one) in [
                    (["backups of ", &system].concat(), "snapshots"),
                    (["backup of ", &system].concat(), "snapshot"),
                    (["backup ", &system].concat(), "make a snapshot"),
                ] {
                    if let Some(at) = named(&low, &said) {
                        low.replace_range(at..at + said.len(), one);
                    }
                }
            }
        }
    }
    low
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    if let Some(name) = text.strip_prefix("go back to the snapshot ") {
        if time_of(name).is_some() {
            return Some(Wish::Back(Which::Named(name.to_string())));
        }
    }
    if text
        .trim_end_matches('.')
        .eq_ignore_ascii_case(t!("snapshots.undo_going_back"))
    {
        return Some(Wish::Back(Which::BeforeGoingBack));
    }
    let low = by_one_name(&text.to_lowercase().replace(['\'', '’'], ""))
        .replace("system restore", "snapshot restore")
        .replace("roll back", "rollback")
        .replace("rolling back", "rollback");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let first = *words.first()?;
    if words.len() > 20 {
        return None;
    }
    let system = has(SYSTEM);
    let updates = has(UPDATE);
    let named = has(&["snapshot", "snapshots", "timeshift"]);
    let pictured = system && has(&["picture", "image", "state"]) && !has(&["screen", "webcam"]);
    let asks = [
        "what", "whats", "which", "how", "when", "is", "are", "do", "does", "did", "was", "were",
        "why", "who", "have", "has",
    ]
    .contains(&first);

    let no_start = said(&[
        "not start",
        "wont start",
        "doesnt start",
        "not boot",
        "wont boot",
    ]);
    if asks && no_start && (updates || named) {
        return Some(Wish::What);
    }
    if named && has(&["without", "skip"]) && updates && !asks {
        return Some(Wish::UpdateWithout);
    }
    if named || pictured {
        if has(&["screen", "webcam", "camera", "chat", "me"]) && !system && !asks {
            let shows = has(&["show", "give", "tell"]);
            if !shows && !updates && !said(&["for me"]) {
                return None;
            }
        }
        // "Take a snapshot so I don't have to remember it" is no order.
        if said(&["to remember", "a record of"]) {
            return None;
        }
        let goes = has(&["delete", "remove", "clear", "erase", "forget", "trash"])
            || said(&["get rid", "throw away", "clean up"]);
        if goes && !asks {
            return Some(Wish::Forget(match which(&words, &low) {
                Which::At(day) => Which::At(day),
                Which::Last if has(&["last", "newest", "latest"]) => Which::Last,
                _ => Which::All,
            }));
        }
        // "How do I back up the system": by saying yes to it.
        if first == "how" && said(&["how do i make", "how can i make", "how to make"]) {
            return Some(Wish::Make);
        }
        if asks || has(&["show", "list", "see", "any"]) && !has(MAKES) {
            let about = has(&["what", "whats", "how"])
                && (first == "how" && has(&["work", "works"])
                    || said(&[
                        "what is a ",
                        "whats a ",
                        "what are snapshots",
                        "what does a ",
                        "whats a system",
                    ]));
            return Some(match about {
                true => Wish::What,
                false => Wish::List,
            });
        }
        let each = has(&["every", "each", "always", "automatic", "automatically"])
            || said(&["from now on", "whenever", "by yourself", "by itself"]);
        let stops = has(&["stop", "off", "disable", "no", "dont", "never", "quit"]);
        if stops && !has(&["back"]) {
            return Some(Wish::BeforeUpdates(false));
        }
        let turns = said(&["turn on", "switch on", "enable"]);
        let only_that = updates && has(&["before"]) && !has(BACK);
        if each || turns || only_that {
            return Some(Wish::BeforeUpdates(true));
        }
        if has(BACK) || has(&["use"]) {
            return Some(Wish::Back(which(&words, &low)));
        }
        return (has(MAKES) || words.len() <= 2).then_some(Wish::Make);
    }
    if asks && !said(&["can i ", "can you", "how do i", "how can i"]) || has(A_PART) {
        return None;
    }
    let now = said(&["as it is", "how it is", "before i", "right now"]);
    if system && now && !has(&["remind", "off", "down"]) {
        let keeps = has(&["save", "keep", "freeze"]) || said(&["back up", "backup"]);
        if keeps {
            return Some(Wish::Make);
        }
    }
    let when = times_in(&low);
    let before = updates && said(&["before"]);
    let undoes = updates && (has(&["undo", "revert", "rollback", "reverse"]) || before);
    let returns = has(BACK) && !has(&["remind", "come", "when", "if"]);
    // "Restart to finish the update" wants something else.
    let whole = undoes || system && (when.is_some() || has(&["rollback"]) || before);
    (returns && whole).then(|| Wish::Back(which(&words, &low)))
}

const MAKES: &[&str] = &[
    "make", "take", "create", "do", "set", "save", "back", "get", "need", "want", "grab", "add",
    "snapshot",
];
const BACK: &[&str] = &[
    "back", "rollback", "restore", "revert", "return", "undo", "rewind", "reset", "reverse",
];

fn which(words: &[&str], low: &str) -> Which {
    let updates = words.iter().any(|w| UPDATE.contains(w));
    match times_in(low) {
        Some(From::At(day)) if !updates || !low.contains("before") => Which::At(day),
        _ if updates => Which::BeforeTheUpdate,
        _ => Which::Last,
    }
}

/// "2026-12-25_04-12-17", the way Timeshift calls them.
fn time_of(name: &str) -> Option<DateTime<Local>> {
    let time = NaiveDateTime::parse_from_str(name, "%Y-%m-%d_%H-%M-%S").ok()?;
    Local.from_local_datetime(&time).earliest()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    name: String,
    at: DateTime<Local>,
    /// TalkOS made it, and this is what for.
    why: Option<String>,
}

impl Snapshot {
    fn in_words(&self) -> String {
        let when = on_day_and_time(self.at);
        match self.why.as_deref() {
            Some("before updates") => t!("snapshots.one_before_updates", when = when),
            Some("before a change") => t!("snapshots.one_before_a_change", when = when),
            Some("before going back") => t!("snapshots.one_before_going_back", when = when),
            Some(_) => t!("snapshots.one_asked_for", when = when),
            None => when,
        }
    }
}

/// What the computer says about them, each line as "name=value".
const LOOK: &str = r#"s=/var/lib/talkos/snapshots; t=/timeshift/snapshots # the snapshots
command -v timeshift >/dev/null && echo tool=yes
[ -x /usr/lib/talkos/snapshot ] && echo helper=yes
[ -e $s/on ] && echo on=yes
[ -s $s/problem ] && echo "problem=$(tail -n 1 $s/problem)"
[ -s $s/went ] && echo "went=$(cat $s/went)"
if ls -d $t/*/ >/dev/null 2>&1; then for i in $t/*/info.json; do [ -s "$i" ] && n=${i%/info.json} && echo "one=${n##*/} $(sed -nE 's/.*"comments" *: *"(.*)".*/\1/p' "$i")"; done
else sed 's/^\([^ ]*\) /one=\1 TalkOS: /' $s/list 2>/dev/null; fi
df -Pk / | awk 'NR == 2 { print "free=" $4 }'"#;

#[derive(Debug, Default)]
pub(super) struct State {
    tool: bool,
    pub helper: bool,
    pub on: bool,
    pub problem: Option<String>,
    went: Option<String>,
    /// The oldest first.
    all: Vec<Snapshot>,
    free: u64,
}

impl State {
    fn read(said: &str) -> Self {
        let mut state = Self::default();
        for (name, value) in said.lines().filter_map(|line| line.split_once('=')) {
            match name {
                "tool" => state.tool = true,
                "helper" => state.helper = true,
                "on" => state.on = true,
                "problem" => state.problem = Some(value.to_string()),
                "went" => state.went = Some(value.to_string()),
                "free" => state.free = value.parse().unwrap_or(0) * 1024,
                "one" => {
                    let (name, comment) = value.split_once(' ').unwrap_or((value, ""));
                    if let Some(at) = time_of(name) {
                        state.all.push(Snapshot {
                            name: name.to_string(),
                            at,
                            why: comment.strip_prefix("TalkOS: ").map(str::to_string),
                        });
                    }
                }
                _ => {}
            }
        }
        state.all.sort_by(|a, b| a.name.cmp(&b.name));
        state
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn how_many(&self) -> usize {
        self.all.len()
    }

    pub fn free(&self) -> u64 {
        self.free
    }

    pub fn newest(&self) -> Option<String> {
        self.all.last().map(Snapshot::in_words)
    }

    /// The program that makes them is here.
    pub fn can(&self) -> bool {
        self.tool
    }

    fn pick(&self, which: &Which, updated: Option<DateTime<Local>>) -> Option<&Snapshot> {
        let last_before = |time: DateTime<Local>| self.all.iter().rfind(|s| s.at <= time);
        let made = |why: &str| self.all.iter().rfind(|s| s.why.as_deref() == Some(why));
        match which {
            Which::Named(name) => self.all.iter().find(|s| s.name == *name),
            Which::Last | Which::All => self.all.last(),
            Which::At(time) => {
                let day = time.date_naive();
                let on_it = self.all.iter().rfind(|s| s.at.date_naive() == day);
                on_it.or_else(|| last_before(*time))
            }
            Which::BeforeTheUpdate => match updated {
                Some(time) => last_before(time),
                None => made("before updates"),
            },
            Which::BeforeGoingBack => made("before going back"),
        }
    }
}

/// Which disk they are on, and what they take there. Only the part that runs
/// as administrator can count all of it, so it writes that down.
const WHERE: &str = r#"s=/var/lib/talkos/snapshots; t=/timeshift # where the snapshots are
u=$(sed -nE 's/.*"backup_device_uuid" *: *"([^"]+)".*/\1/p' /etc/timeshift/timeshift.json 2>/dev/null)
[ -n "$u" ] && [ "$u" != "$(findmnt -nro UUID /)" ] && echo "other=$(lsblk -nro LABEL,SIZE "/dev/disk/by-uuid/$u" 2>/dev/null | head -n 1)"
k=$(cat $s/size 2>/dev/null); [ -n "$k" ] || k=$(timeout 8 du -skx $t 2>/dev/null | cut -f1)
[ -n "$k" ] && echo "size=$k""#;

#[derive(Debug, Default)]
pub(super) struct Place {
    /// The name of the disk, when it isn't the one the system is on.
    pub other: Option<String>,
    pub size: Option<u64>,
}

/// Whether a command would do something to the snapshots, or get ready to go
/// back to one. Only a person may.
pub(super) fn are_touched_by(commands: &[String], reach: &Reach) -> bool {
    const PLACES: &[&str] = &[
        "/timeshift",
        "/etc/timeshift",
        "/run/timeshift",
        "/usr/lib/talkos/snapshot",
        "/system-update",
    ];
    let program = |name: &String| name.starts_with("timeshift");
    if reach.programs.iter().any(program)
        || PLACES.iter().any(|place| reach.touches(Path::new(place)))
    {
        return true;
    }
    commands.iter().any(|command| {
        if is_own(command) {
            return false;
        }
        // As Bash reads it: `time\'\'shift` is one word.
        let low = command.to_lowercase().replace(['\'', '"', '\\'], "");
        low.contains("timeshift")
            || low.contains("system-update")
            || low.contains("talkos/snapshot")
            || low.split_whitespace().any(could_mean_them)
    })
}

/// What TalkOS itself does with them, once a person asked for it.
pub(super) fn is_own(command: &str) -> bool {
    command == INSTALL
        || command
            .strip_prefix("sudo ")
            .and_then(|c| c.strip_prefix(TOOL))
            .is_some_and(|rest| {
                [
                    " make updates 1",
                    " make change 24",
                    " make asked",
                    " on",
                    " off",
                ]
                .contains(&rest)
            })
}

/// "/time*" is the same folder.
fn could_mean_them(word: &str) -> bool {
    let word = word.trim_matches(['"', '\'']);
    let Some(rest) = word.strip_prefix('/') else {
        return false;
    };
    let top = rest.split('/').next().unwrap_or_default();
    top.find(['*', '?', '[', '{', '$'])
        .is_some_and(|at| "timeshift".starts_with(&top[..at]))
}

/// A plan of Paco's own that updates the system.
pub(super) fn is_an_update(plan: &Plan) -> bool {
    !plan.typed && plan.commands.iter().any(|c| c.contains("apt-get upgrade"))
}

/// What Paco changes in the files that run the system, and has no way back.
fn changes_the_core(commands: &[String]) -> bool {
    let read = |command: &String| command.replace(['\'', '"', '\\'], "");
    const TOP: &[&str] = &["/etc/", "/boot", "/usr/", "/lib", "/opt/", "/var/lib/"];
    const PROGRAMS: &[&str] = &[
        "apt-get remove",
        "apt remove",
        "purge",
        "autoremove",
        "dpkg ",
        "update-grub",
        "grub-install",
        "update-initramfs",
        "dist-upgrade",
        "do-release-upgrade",
    ];
    // Updates and what they leave behind have their own rule.
    commands.iter().any(|said| {
        let command = read(said);
        said != upkeep::CLEAN_UP
            && command.contains("sudo ")
            && (PROGRAMS.iter().any(|p| command.contains(p))
                || command
                    .split_whitespace()
                    .any(|w| TOP.iter().any(|top| w.starts_with(top))))
    })
}

impl Assistant {
    pub(super) fn snapshot_state(&self) -> State {
        State::read(&self.look_up(LOOK).stdout)
    }

    pub(super) fn where_the_system_goes(&self) -> Place {
        let said = self.look_up(WHERE).stdout;
        let of = |name: &str| said.lines().find_map(|line| line.strip_prefix(name));
        let other = of("other=").map(|disk| match disk.trim() {
            "" => t!("kept.another_disk").to_string(),
            disk => disk.replace("\\x20", " "),
        });
        // Less than that is a folder with nothing in it yet.
        let size = of("size=").and_then(|kib| kib.trim().parse::<u64>().ok());
        Place {
            other,
            size: size.filter(|kib| *kib > 1024).map(|kib| kib * 1024),
        }
    }

    /// Switched on, a plan of Paco's that changes the system starts with one.
    pub(super) fn with_a_snapshot_first(&self, plan: &mut Plan) {
        if plan.typed || plan.undo.is_some() || !changes_the_core(&plan.commands) {
            return;
        }
        if plan.commands.iter().any(|c| c.contains(TOOL)) || !self.snapshot_state().on {
            return;
        }
        plan.commands
            .insert(0, format!("sudo {TOOL} make change 24"));
    }

    /// The commands of an update. Switched on, a snapshot is made as soon as
    /// it's known that something is new, and before any of it is there.
    pub(super) fn update_commands(&self) -> Vec<String> {
        let one = self.snapshot_state().on.then(before_updates);
        let all = [
            Some(upkeep::LOOK.to_string()),
            one,
            Some(upkeep::GET.to_string()),
        ];
        all.into_iter().flatten().collect()
    }

    /// Offered beside an update, until there is an answer.
    pub(super) fn offers_snapshots(&self) -> bool {
        let state = self.snapshot_state();
        state.helper && !state.on && !self.was_offered(BEFORE_UPDATES)
    }

    pub(super) fn snapshots(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("snapshots.looking").into()));
        self.is_about_kept(Kept::System);
        let state = self.snapshot_state();
        if !state.helper && wish != Wish::What {
            return Reply::sorry(t!("snapshots.not_here"));
        }
        match wish {
            Wish::What => self.about_snapshots(&state),
            Wish::List => self.list_snapshots(&state),
            Wish::Make => self.make_a_snapshot(session, &state, progress),
            Wish::BeforeUpdates(on) => {
                self.offers_once(BEFORE_UPDATES);
                self.snapshots_before_updates(session, &state, on, progress)
            }
            Wish::Forget(which) => self.forget_snapshots(session, &state, &which),
            Wish::Back(which) => self.go_back(session, &state, &which),
            Wish::UpdateWithout => {
                let plan = Plan::new(
                    t!("snapshots.update_without"),
                    vec![upkeep::LOOK.to_string(), upkeep::GET.to_string()],
                );
                self.propose(session, plan, progress)
            }
        }
    }

    /// Said yes to the update, with this along the way: one job.
    pub(super) fn on_and_then_update(
        &mut self,
        session: &mut Session,
        update: Plan,
        progress: OnProgress,
    ) -> Reply {
        self.offers_once(BEFORE_UPDATES);
        let state = &self.snapshot_state();
        // Switched on in another window meanwhile.
        if state.on {
            return self.run_plan(session, &update, progress);
        }
        // No room means no snapshot, and the update is still theirs to pick.
        if let Err(reply) = self.what_it_takes(state) {
            return reply.choice(t!("snapshots.update_without_one"), UPDATE_WITHOUT);
        }
        let mut commands = Self::ready_first(state, format!("sudo {TOOL} on"));
        for command in update.commands {
            let looks = command == upkeep::LOOK;
            commands.push(command);
            if looks {
                commands.push(before_updates());
            }
        }
        let summary = t!(
            "snapshots.first_and_then",
            what = super::engine::mid_sentence(&update.summary)
        );
        let plan = Plan::new(summary, commands);
        self.run_plan(session, &plan, progress)
    }

    fn about_snapshots(&self, state: &State) -> Reply {
        let reply = Reply::say(t!("snapshots.what_it_is"));
        match (state.all.is_empty(), state.on) {
            (_, false) if state.helper => {
                reply.choice(t!("snapshots.before_every_update"), BEFORE_UPDATES)
            }
            (false, _) => reply.choice(t!("snapshots.show_them"), "show my system backups"),
            _ => reply,
        }
    }

    /// What the first one takes, without asking for a password to know it.
    fn size_of_the_system(&self) -> u64 {
        // Counting takes long on a slow disk. All that is used is a bit more.
        let sizes = self.look_up(
            "timeout 6 du -skxc /usr /var /opt /boot /etc 2>/dev/null | tail -n 1 | grep total \
             || df -Pk / | awk 'NR == 2 { print $3 }'",
        );
        let kib = sizes.stdout.split_whitespace().next();
        kib.and_then(|n| n.parse::<u64>().ok()).unwrap_or(0) * 1024
    }

    /// `Err` says that there is no room.
    fn what_it_takes(&self, state: &State) -> Result<String, Box<Reply>> {
        const SPARE: u64 = 2 << 30;
        if !state.all.is_empty() {
            return Ok(String::new());
        }
        let size = self.size_of_the_system();
        let free = human_size(state.free);
        if size + SPARE > state.free {
            let reply = Reply::sorry(t!(
                "snapshots.no_room",
                size = human_size(size),
                free = free
            ));
            let reply = reply.choice(t!("snapshots.free_up"), "free up disk space");
            return Err(Box::new(reply));
        }
        let mut text = t!(
            "snapshots.the_first_takes",
            size = human_size(size),
            free = free
        );
        if !state.tool {
            text.push_str(t!("snapshots.needs_timeshift"));
        }
        Ok(text)
    }

    fn ready_first(state: &State, then: String) -> Vec<String> {
        match state.tool {
            true => vec![then],
            false => vec![INSTALL.to_string(), then],
        }
    }

    fn make_a_snapshot(
        &mut self,
        session: &mut Session,
        state: &State,
        progress: OnProgress,
    ) -> Reply {
        let takes = match self.what_it_takes(state) {
            Ok(takes) => takes,
            Err(reply) => return *reply,
        };
        let commands = Self::ready_first(state, format!("sudo {TOOL} make asked"));
        let plan = Plan::new(t!("snapshots.make_one"), commands);
        let reply = self.propose(session, plan, progress);
        Self::with_what_it_takes(reply, &takes)
    }

    /// Nothing is lost by it, so there is nothing to warn about, and it is a
    /// yes for this one only.
    fn with_what_it_takes(mut reply: Reply, takes: &str) -> Reply {
        if !reply.asks {
            return reply;
        }
        let asks = reply.text.replace(t!("safe.i_cant_undo_this_one"), "");
        reply.text = match takes.is_empty() {
            true => asks,
            false => [takes, "\n\n", &asks].concat(),
        };
        reply.choices.retain(|choice| choice.say != "always");
        reply
    }

    fn snapshots_before_updates(
        &mut self,
        session: &mut Session,
        state: &State,
        on: bool,
        progress: OnProgress,
    ) -> Reply {
        match (on, state.on) {
            (true, true) => return Reply::say(t!("snapshots.on_already")),
            (false, false) => return Reply::say(t!("snapshots.off_already")),
            (false, true) => {
                let plan = Plan::new(t!("snapshots.stop_them"), vec![format!("sudo {TOOL} off")])
                    .with_undo(t!("snapshots.now_off"), vec![format!("sudo {TOOL} on")]);
                return self.propose(session, plan, progress);
            }
            _ => {}
        }
        let takes = match self.what_it_takes(state) {
            Ok(takes) => takes,
            Err(reply) => return *reply,
        };
        let commands = Self::ready_first(state, format!("sudo {TOOL} on"));
        let mut plan = Plan::new(t!("snapshots.one_before_every_update"), commands);
        plan.show_first = true;
        let reply = self.propose(session, plan, progress);
        let takes = [t!("snapshots.what_it_does"), &takes].concat();
        Self::with_what_it_takes(reply, takes.trim_end())
    }

    fn list_snapshots(&self, state: &State) -> Reply {
        let Some(last) = state.all.last() else {
            return Reply::say(t!("snapshots.none"))
                .choice(t!("snapshots.make_one_now"), "back up the system")
                .choice(t!("snapshots.before_every_update"), BEFORE_UPDATES);
        };
        let lines: Vec<String> = state
            .all
            .iter()
            .rev()
            .map(|s| format!("• {}", s.in_words()))
            .collect();
        let mut text = t!("snapshots.there_are", count = lines.len());
        text.push('\n');
        text.push_str(&lines.join("\n"));
        if let Some(problem) = &state.problem {
            text.push_str("\n\n");
            text.push_str(&t!("snapshots.the_last_try", problem = problem));
        }
        Reply::say(text).choice(
            t!("snapshots.go_back_to_the_last"),
            format!("go back to the snapshot {}", last.name),
        )
    }

    fn forget_snapshots(&mut self, session: &mut Session, state: &State, which: &Which) -> Reply {
        let own: Vec<&Snapshot> = state.all.iter().filter(|s| s.why.is_some()).collect();
        if own.is_empty() {
            return Reply::say(match state.all.is_empty() {
                true => t!("snapshots.none"),
                false => t!("snapshots.none_of_mine"),
            });
        }
        let (summary, name) = match which {
            Which::All => (
                t!("snapshots.delete_all", count = own.len()),
                "all".to_string(),
            ),
            which => match state.pick(which, None) {
                Some(one) if one.why.is_some() && Self::is_the_one(one, which) => (
                    t!("snapshots.delete_one", which = one.in_words()),
                    one.name.clone(),
                ),
                _ => return self.list_snapshots(state),
            },
        };
        let mut text = summary.clone();
        text.push_str(t!("snapshots.gone_for_good"));
        let plan = Plan::new(summary, vec![format!("sudo {TOOL} forget {name}")]);
        let command = plan.commands.join("\n");
        session.pending = Some(Pending::Plan(plan));
        let mut reply = Reply::ask(text, "yes").details(command);
        reply.careful = true;
        reply
    }

    /// "The one from Monday" is no other one.
    fn is_the_one(one: &Snapshot, which: &Which) -> bool {
        match which {
            Which::At(day) => one.at.date_naive() == day.date_naive(),
            _ => true,
        }
    }

    /// When a package last got newer, and not because of going back.
    fn last_updated(&self) -> Option<DateTime<Local>> {
        let runs = self.package_runs();
        let last = runs.iter().rfind(|run| run.count(Act::Newer) > 0)?;
        last.when()
    }

    fn go_back(&mut self, session: &mut Session, state: &State, which: &Which) -> Reply {
        if state.all.is_empty() {
            return Reply::sorry(t!("snapshots.nothing_to_go_back_to"))
                .choice(t!("snapshots.before_every_update"), BEFORE_UPDATES)
                .choice(
                    t!("snapshots.what_changed"),
                    "what changed since the last update",
                );
        }
        let updated = self.last_updated();
        let Some(one) = state.pick(which, updated) else {
            let mut reply = self.list_snapshots(state);
            reply.text = [t!("snapshots.none_that_old"), " ", &reply.text].concat();
            return reply;
        };
        // What will be different, from Ubuntu's own log.
        let runs: Vec<_> = self
            .package_runs()
            .into_iter()
            .filter(|run| run.when().is_some_and(|when| when > one.at))
            .collect();
        let newer: usize = runs.iter().map(|run| run.count(Act::Newer)).sum();
        let named = |act: Act| -> Vec<String> {
            let mut all: Vec<String> = runs.iter().flat_map(|run| run.named(act)).collect();
            all.sort();
            all.dedup();
            all
        };
        let mut text = t!("snapshots.go_back_to", which = one.in_words());
        text.push_str(t!("snapshots.what_goes_back"));
        if newer > 0 {
            text.push_str(&t!("snapshots.updates_go_back", count = newer));
        }
        let (new, gone) = (named(Act::New), named(Act::Gone));
        if !new.is_empty() {
            text.push_str(&t!("snapshots.not_there_then", names = some_of(&new, 4)));
        }
        if !gone.is_empty() {
            text.push_str(&t!("snapshots.there_again", names = some_of(&gone, 4)));
        }
        if self.password_is_newer_than(one.at) {
            text.push_str(t!("snapshots.your_old_password"));
        }
        text.push_str(t!("snapshots.it_restarts"));
        if self.is_private() {
            text.push_str(t!("engine.this_private_chat_goes_too"));
        }
        let plan = Plan::new(
            t!("snapshots.going_back"),
            vec![format!("sudo {TOOL} back {}", one.name)],
        );
        let command = plan.commands.join("\n");
        let choice = one.name.clone();
        session.pending = Some(Pending::PowerAfter(plan, PowerAction::Restart));
        let _ = self.parts.memory.set(GOING_BACK, &choice);
        let mut reply = Reply::ask(text, "yes").details(command);
        reply.careful = true;
        reply
    }

    /// The day it was set last. Ubuntu tells no more than that.
    fn password_is_newer_than(&self, time: DateTime<Local>) -> bool {
        let said = self.look_up("LC_ALL=C passwd -S").stdout;
        let set = said.split_whitespace().nth(2);
        set.and_then(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
            .is_some_and(|day| day >= time.date_naive())
    }

    /// For the hello after a start that went back.
    pub(super) fn went_back(&self) -> Option<String> {
        let name = self.parts.memory.get_value(GOING_BACK).ok()??;
        let when = on_day_and_time(time_of(&name)?);
        let state = self.snapshot_state();
        let how = state.went.as_deref()?.strip_prefix(name.as_str())?.trim();
        self.parts.memory.set(GOING_BACK, "").ok()?;
        if how != "done" {
            return Some(t!("snapshots.it_didnt_work").into());
        }
        self.says_its_back.set(true);
        Some(t!("snapshots.you_are_back", when = when))
    }

    /// Switched on and not working means that there are no updates, so it is
    /// said, once for each reason.
    pub(super) fn snapshots_that_failed(&self) -> Option<String> {
        const SAID: &str = "said that a snapshot failed";
        if self.settings.paco.housekeeping != Housekeeping::EveryDay || self.is_private() {
            return None;
        }
        let problem = self.snapshot_state().problem?;
        if self.parts.memory.get_value(SAID).ok()?.as_deref() == Some(problem.as_str()) {
            return None;
        }
        self.parts.memory.set(SAID, &problem).ok()?;
        Some(t!("snapshots.no_updates_because", problem = problem))
    }

    /// What to say after a snapshot was made or not. `None` for anything else.
    pub(super) fn after_a_snapshot(
        &self,
        plan: &Plan,
        failed: Option<(&str, &str)>,
    ) -> Option<Reply> {
        let made = plan.commands.iter().any(|c| c.contains(TOOL));
        if !made {
            return None;
        }
        self.is_about_kept(Kept::System);
        if let Some((command, why)) = failed {
            if !command.contains(TOOL) {
                return None;
            }
            let why = why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
            let more = plan.commands.last().is_some_and(|c| !c.contains(TOOL));
            let reply = Reply::sorry(match more {
                true => t!("snapshots.so_nothing_was_done", why = why.trim()),
                false => t!("snapshots.didnt_work", why = why.trim()),
            });
            return Some(match plan.commands.iter().any(|c| c == upkeep::GET) {
                true => reply.choice(t!("snapshots.update_without_one"), UPDATE_WITHOUT),
                false => reply,
            });
        }
        // An update came after it, and tells of both.
        let last = plan.commands.last()?;
        if last.ends_with(" make asked") {
            return Some(
                Reply::say(t!("snapshots.made"))
                    .choice(t!("backup.my_files"), "back up my files")
                    .choice(t!("snapshots.show_them"), "show my system backups"),
            );
        }
        if last.contains(TOOL) && last.ends_with(" on") {
            return Some(
                Reply::say(t!("snapshots.now_on"))
                    .choice(t!("snapshots.update_now"), "update everything"),
            );
        }
        last.contains(" forget ")
            .then(|| Reply::say(t!("snapshots.deleted")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = match understand(text) {
                Some(Wish::Make) => "make",
                Some(Wish::BeforeUpdates(true)) => "before on",
                Some(Wish::BeforeUpdates(false)) => "before off",
                Some(Wish::Back(_)) => "back",
                Some(Wish::List) => "list",
                Some(Wish::Forget(_)) => "forget",
                Some(Wish::What) => "what",
                Some(Wish::UpdateWithout) => "without",
                None => "-",
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/snapshots.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/snapshots_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    #[test]
    fn the_right_one_is_picked() {
        let state = State::read(
            "tool=yes\nhelper=yes\non=yes\nfree=1000\n\
             one=2026-12-24_10-00-00 TalkOS: before updates\n\
             one=2026-12-20_09-00-00 mine\n\
             one=2026-12-22_08-00-00 TalkOS: asked for\n\
             one=broken\nproblem=no=room\n",
        );
        assert!(state.tool && state.helper && state.on);
        assert_eq!(state.free, 1000 * 1024);
        assert_eq!(state.problem.as_deref(), Some("no=room"));
        assert_eq!(state.all.len(), 3);
        let name = |which, updated| state.pick(&which, updated).map(|s| &s.name[..10]);
        let day = |day: &str| time_of(&format!("2026-12-{day}_12-00-00"));
        assert_eq!(name(Which::Last, None), Some("2026-12-24"));
        assert_eq!(name(Which::BeforeTheUpdate, None), Some("2026-12-24"));
        // The update was before that one, so it holds the update already.
        assert_eq!(name(Which::BeforeTheUpdate, day("23")), Some("2026-12-22"));
        assert_eq!(name(Which::BeforeTheUpdate, day("19")), None);
        assert_eq!(
            name(Which::At(day("22").unwrap()), None),
            Some("2026-12-22")
        );
        assert_eq!(
            name(Which::At(day("23").unwrap()), None),
            Some("2026-12-22")
        );
        assert_eq!(name(Which::At(day("10").unwrap()), None), None);
        assert_eq!(name(Which::BeforeGoingBack, None), None);
        // Someone's own ones have no reason, and stay theirs.
        assert_eq!(state.all[0].why, None);
    }

    fn touched(command: &str) -> bool {
        let mut commands = vec![command.to_string()];
        commands.retain(|command| !is_own(command));
        let home = Path::new("/home/sam");
        are_touched_by(&commands, &Reach::of(&commands, home, home))
    }

    #[test]
    fn no_model_gets_near_them() {
        for command in [
            "sudo timeshift --delete-all",
            "sudo rm -rf /timeshift/snapshots/2026-12-24_10-00-00",
            "sudo rm -rf \"/timeshift\"",
            "sudo rm -rf /time*",
            "sudo rm -rf /{timeshift,tmp}",
            "sudo rm -rf /*",
            "sudo /usr/lib/talkos/snapshot forget all",
            "sudo /usr/lib/talkos/snapshot back 2026-12-24_10-00-00",
            "sudo /usr/lib/talkos/snapshot make asked; sudo rm -r /TimeShift",
            "sudo ln -s /tmp/x /system-update",
            "sudo apt-get remove -y timeshift",
            "sudo t'i'meshift --delete-all",
            "sudo rm -rf /time''shift",
            "sudo rm -rf /time\\shift",
            "cd / && sudo rm -rf time*",
            "sudo /usr/lib/talkos/snap\\shot forget all",
            "sudo env timeshift --delete-all",
            "sudo bash -c 'rm -rf /timeshift'",
            "sudo find / -maxdepth 1 -name 'time*' -exec rm -r {} +",
        ] {
            assert!(touched(command), "{command}");
        }
        for command in [
            INSTALL,
            "sudo /usr/lib/talkos/snapshot make updates 1",
            "sudo /usr/lib/talkos/snapshot on",
            "sudo apt-get upgrade -y",
            "rm -rf ~/time*",
            "sudo rm -rf /tmp/time*",
        ] {
            assert!(!touched(command), "{command}");
        }
    }

    #[test]
    fn only_what_changes_the_system_waits_for_one() {
        let core = |command: &str| changes_the_core(&[command.to_string()]);
        assert!(core("sudo sed -i s/a/b/ /etc/fstab"));
        assert!(core("sudo apt-get purge -y cups"));
        assert!(core("echo x | sudo tee /etc/hosts"));
        assert!(!core("sudo systemctl restart cups"));
        assert!(!core("cat /etc/hosts"));
        assert!(!core("rm -r ~/etc/old"));
    }
}
