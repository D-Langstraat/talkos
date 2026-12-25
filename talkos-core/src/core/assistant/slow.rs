//! "Why is my computer slow?" gets an answer that leads somewhere, also when
//! nothing is wrong at this moment: how busy it is in figures, what was busy
//! earlier today, what makes this computer slow in general, and one short
//! question to go on from.
//!
//! All of it is looked at right then. A cause is only named when it was found
//! on this computer.

use chrono::{Local, TimeDelta};

use super::brain::Task;
use super::engine::{Assistant, Session};
use super::reply::Reply;
use super::running::{self, size};
use crate::core::settings::AiMode;
use crate::t;

/// More than this many causes at once is a list that nobody reads.
const MOST: usize = 3;
pub(super) const ALWAYS: &str = "my computer is slow all the time";
pub(super) const ONE_APP: &str = "only one app is slow";
pub(super) const ANSWERS: &str = "your answers are slow";
/// Said when it is slow right then.
const NOW: &str = "it's slow right now";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// The answer to the question, and people say it unasked too.
    Always,
    OneApp,
    /// The app with that name.
    App(String),
    Answers,
    Now,
}

const SLOW: &[&str] = &[
    "slow",
    "slower",
    "laggy",
    "lagging",
    "lags",
    "sluggish",
    "stutters",
    "stuttering",
    "choppy",
    "hangs",
    "hanging",
    "crawling",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let says = |part: &str| low.contains(part);
    let takes_long = says("take so long")
        || says("takes so long")
        || says("taking so long")
        || says("take forever")
        || says("takes forever")
        || says("taking forever");
    if !(has(SLOW) || takes_long) || words.len() > 14 {
        return None;
    }
    // The network, music and the past have answers of their own.
    if has(&[
        "internet",
        "wifi",
        "wi-fi",
        "network",
        "download",
        "downloads",
        "website",
        "song",
        "music",
        "was",
        "were",
        "yesterday",
        "earlier",
        "morning",
        "down",
        "motion",
        "cooker",
    ]) {
        return None;
    }
    let small = [
        "why",
        "is",
        "are",
        "my",
        "the",
        "it",
        "it's",
        "its",
        "so",
        "very",
        "really",
        "a",
        "bit",
        "too",
        "always",
        "all",
        "time",
        "of",
        "just",
        "when",
        "i",
        "use",
        "in",
        "only",
        "one",
        "me",
        "paco",
        "what",
        "makes",
        "make",
        "this",
        "that",
        "and",
        "gets",
        "getting",
        "takes",
        "take",
        "taking",
        "long",
        "forever",
        "does",
        "do",
        "feels",
        "feel",
        "here",
        "kind",
        "pretty",
        "right",
        "now",
        "app",
        "program",
        "you",
        "your",
        "to",
        "answer",
        "answers",
        "answering",
        "reply",
        "replies",
        "respond",
        "thinking",
        "think",
        "still",
        "again",
        "computer",
        "pc",
        "laptop",
        "machine",
        "everything",
        "ask",
        "you're",
        "ugh",
        "how",
        "come",
        "open",
        "opens",
        "start",
        "starts",
        "opening",
        "starting",
        "run",
        "runs",
        "running",
    ];
    let left: Vec<&str> = words
        .iter()
        .filter(|w| !small.contains(w) && !SLOW.contains(w))
        .copied()
        .collect();
    let machine = has(&["computer", "pc", "laptop", "machine", "everything"]);
    let answers = has(&[
        "answer",
        "answers",
        "answering",
        "reply",
        "replies",
        "respond",
    ]) || !machine && (has(&["you", "you're", "your"]));
    if answers {
        return left.is_empty().then_some(Wish::Answers);
    }
    if left.is_empty() && has(&["app", "program"]) {
        return Some(Wish::OneApp);
    }
    if left.is_empty() && (says("all the time") || has(&["always"])) {
        return Some(Wish::Always);
    }
    if left.is_empty() && has(&["now"]) && (machine || has(&["it", "it's", "its"])) {
        return Some(Wish::Now);
    }
    if has(&[
        "play", "make", "write", "find", "show", "go", "drive", "walk", "too",
    ]) {
        return None;
    }
    // "Firefox is slow", "why does LibreOffice take so long to open".
    let name = left.join(" ");
    (!machine && (1..=3).contains(&left.len())).then_some(Wish::App(name))
}

/// An answer to "When is it slow?", which leaves out what the question said:
/// "everything", "when I open Firefox", "always, since last week".
pub(super) fn answered(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let since = low.split(" since ").next().unwrap_or(&low);
    let first = since.split([',', '.', ';', '!']).next().unwrap_or(since);
    let words: Vec<&str> = first.split_whitespace().collect();
    // "Open Firefox" is something to do.
    let does = ["open", "start", "run", "close", "make", "show", "play"];
    if words.is_empty() || words.len() > 9 || does.contains(&words[0]) {
        return None;
    }
    if ["everything", "all", "always", "constantly", "everywhere"]
        .iter()
        .any(|w| words.contains(w))
    {
        return Some(Wish::Always);
    }
    understand(&["it is slow ", first].concat())
}

/// Everything about this computer that may make it slow, as "name=value".
const LOOK: &str = r#"# what makes it slow
awk '/^MemTotal|^MemAvailable|^SwapTotal|^SwapFree/ { sub(":", "", $1); print $1 "=" $2 }' /proc/meminfo
echo "cores=$(nproc)"
v=$(systemd-detect-virt --vm 2>/dev/null); [ -n "$v" ] && [ "$v" != none ] && echo "vm=$v"
for c in /sys/class/drm/card[0-9]*/device/driver; do [ -e "$c" ] && d=$(readlink "$c") && echo "card=${d##*/}"; done | sort -u
command -v nvidia-smi >/dev/null && nvidia-smi -L >/dev/null 2>&1 && echo compute=yes
[ -e /dev/kfd ] && echo compute=yes
df -Pk / | awk 'NR == 2 { sub("%", "", $5); print "full=" $5; print "free=" $4 }'
echo "spins=$(lsblk -snro ROTA "$(findmnt -nro SOURCE /)" 2>/dev/null | tail -n 1)"
echo "power=$(powerprofilesctl get 2>/dev/null)"
echo "starts=$(ls "${XDG_CONFIG_HOME:-$HOME/.config}"/autostart/*.desktop 2>/dev/null | wc -l)"
awk '/^some/ { sub("avg300=", "", $4); print "waits=" $4 }' /proc/pressure/memory 2>/dev/null
for t in /sys/class/thermal/thermal_zone*/temp; do cat "$t" 2>/dev/null; done | sort -n | tail -n 1 | sed 's/^/heat=/'"#;

#[derive(Debug, Default, PartialEq)]
struct Found {
    total_kb: u64,
    free_kb: u64,
    swap_used_kb: u64,
    cores: u64,
    vm: Option<String>,
    cards: Vec<String>,
    /// A card that a model can think on.
    compute: bool,
    full: u64,
    disk_free_kb: u64,
    spins: bool,
    saves_power: bool,
    starts: u64,
    /// How much of the last five minutes something waited for memory, in
    /// percent.
    waits: f64,
    degrees: u64,
}

impl Found {
    fn read(said: &str) -> Self {
        let mut found = Self::default();
        let mut swap = (0, 0);
        for (name, value) in said.lines().filter_map(|line| line.split_once('=')) {
            let number = value.trim().parse::<u64>().unwrap_or(0);
            match name {
                "MemTotal" => found.total_kb = number,
                "MemAvailable" => found.free_kb = number,
                "SwapTotal" => swap.0 = number,
                "SwapFree" => swap.1 = number,
                "cores" => found.cores = number,
                "vm" => found.vm = Some(value.trim().to_string()),
                "card" => found.cards.push(value.trim().to_string()),
                "compute" => found.compute = true,
                "full" => found.full = number,
                "free" => found.disk_free_kb = number,
                "spins" => found.spins = number == 1,
                "power" => found.saves_power = value.trim() == "power-saver",
                "starts" => found.starts = number,
                "waits" => found.waits = value.trim().parse().unwrap_or(0.0),
                "heat" => found.degrees = number / 1000,
                _ => {}
            }
        }
        found.swap_used_kb = swap.0.saturating_sub(swap.1);
        found
    }

    /// Nothing but the processor draws what is on the screen.
    fn draws_by_itself(&self) -> bool {
        const PLAIN: &[&str] = &["vmwgfx", "bochs-drm", "qxl", "simple-framebuffer", "cirrus"];
        self.cards.is_empty() || self.cards.iter().all(|c| PLAIN.contains(&c.as_str()))
    }

    /// What was found, the heaviest first, each with something to do about it
    /// where there is something.
    fn causes(&self, thinks_here: bool) -> Vec<Cause> {
        let gb = |kb: u64| kb as f64 / 1_048_576.0;
        let mut all = Vec::new();
        if self.waits >= 5.0 || gb(self.swap_used_kb) >= 1.0 && self.free_kb * 8 < self.total_kb {
            all.push(
                Cause::new(t!("slow.memory_ran_out", used = size(self.swap_used_kb)))
                    .with(t!("slow.what_takes_memory"), "what uses the most memory"),
            );
        }
        if self.full >= 92 {
            all.push(
                Cause::new(t!(
                    "slow.disk_is_full",
                    part = self.full,
                    free = size(self.disk_free_kb)
                ))
                .with(t!("snapshots.free_up"), "free up disk space"),
            );
        }
        if self.saves_power {
            all.push(
                Cause::new(t!("slow.saves_power").to_string())
                    .with(t!("slow.power_settings"), "open power settings"),
            );
        }
        if self.total_kb > 0 && gb(self.total_kb) < 7.0 {
            all.push(Cause::new(t!(
                "slow.little_memory",
                total = size(self.total_kb)
            )));
        }
        // In a virtual machine every disk says that it spins.
        if self.spins && self.vm.is_none() {
            all.push(Cause::new(t!("slow.old_disk").to_string()));
        }
        if thinks_here && !self.compute {
            all.push(Cause::new(t!("slow.i_think_on_the_processor").to_string()));
        }
        if self.draws_by_itself() {
            all.push(Cause::new(match self.vm.is_some() {
                true => t!("slow.a_computer_in_a_computer").to_string(),
                false => t!("slow.no_card").to_string(),
            }));
        }
        if self.starts >= 5 {
            all.push(
                Cause::new(t!("slow.many_start", count = self.starts))
                    .with(t!("at_sign_in.what_starts"), "what starts by itself?"),
            );
        }
        all
    }
}

struct Cause {
    text: String,
    todo: Option<(&'static str, &'static str)>,
}

impl Cause {
    fn new(text: String) -> Self {
        Self { text, todo: None }
    }

    fn with(self, label: &'static str, say: &'static str) -> Self {
        Self {
            todo: Some((label, say)),
            ..self
        }
    }
}

impl Assistant {
    fn thinks_here(&self) -> bool {
        self.settings.ai.mode != AiMode::Cloud
    }

    fn found_slow(&self) -> Found {
        Found::read(&self.look_up(LOOK).stdout)
    }

    /// `text` says how it is at this moment, and `quiet` that nothing works
    /// hard. What was found goes under it, and one question to go on from.
    pub(super) fn and_what_else(&self, text: String, quiet: bool) -> Reply {
        let found = self.found_slow();
        let mut text = text;
        if quiet {
            if let Some(earlier) = self.busy_earlier() {
                text.push_str("\n\n");
                text.push_str(&earlier);
            }
        }
        let causes = found.causes(self.thinks_here());
        let lines: Vec<String> = causes
            .iter()
            .take(MOST)
            .map(|cause| format!("- {}", cause.text))
            .collect();
        text.push_str("\n\n");
        match lines.is_empty() {
            true => text.push_str(t!("slow.nothing_in_general")),
            false => {
                text.push_str(t!("slow.in_general"));
                text.push('\n');
                text.push_str(&lines.join("\n"));
            }
        }
        text.push_str("\n\n");
        text.push_str(t!("slow.when_is_it"));
        Reply::say(text)
            .choice(t!("slow.all_the_time"), ALWAYS)
            .choice(t!("slow.in_one_app"), ONE_APP)
            .choice(t!("slow.when_you_answer"), ANSWERS)
    }

    /// The hardest worker of the last hours, in a sentence.
    fn busy_earlier(&self) -> Option<String> {
        let now = Local::now();
        let minutes = self
            .parts
            .system
            .busy_between(now - TimeDelta::hours(6), now);
        self.the_busiest(&minutes)
    }

    pub(super) fn about_being_slow(&mut self, session: &mut Session, wish: &Wish) -> Reply {
        match wish {
            Wish::Now => self.what_works_the_hardest(session),
            Wish::Always => {
                let found = self.found_slow();
                let causes = found.causes(self.thinks_here());
                let todo = causes.iter().find_map(|cause| cause.todo);
                let mut text = match causes.first() {
                    Some(cause) => t!("slow.most_likely", cause = cause.text),
                    None => t!("slow.no_cause_found").to_string(),
                };
                text.push_str("\n\n");
                text.push_str(t!("slow.tell_me_when"));
                let reply = Reply::say(text);
                let reply = match todo {
                    Some((label, say)) => reply.choice(label, say),
                    None => reply,
                };
                reply.choice(t!("slow.its_slow_now"), NOW)
            }
            Wish::Answers => {
                let found = self.found_slow();
                let model = self.brain.model_for(Task::Chat).to_string();
                let mut text = match (self.thinks_here(), found.compute) {
                    (false, _) => t!("slow.the_cloud_thinks").to_string(),
                    (true, true) => t!("slow.answers_with_a_card", model = model),
                    (true, false) => t!(
                        "slow.answers_without_a_card",
                        model = model,
                        cores = found.cores.max(1)
                    ),
                };
                text.push_str("\n\n");
                text.push_str(t!("slow.quicker_answers"));
                Reply::say(text)
                    .choice(t!("slow.short_answers"), "keep your answers short")
                    .choice(t!("slow.other_models"), "get a model")
            }
            Wish::OneApp => {
                let mut open: Vec<String> = self.windows().into_iter().map(|w| w.app).collect();
                open.sort();
                open.dedup();
                let reply = Reply::say(t!("slow.which_app"));
                open.iter().take(5).fold(reply, |all, name| {
                    all.choice(name.clone(), [name, " is slow"].concat())
                })
            }
            Wish::App(name) => self.about_a_slow_app(name),
        }
    }

    /// What one app has of the processor and the memory at this moment, and
    /// had before.
    fn about_a_slow_app(&mut self, name: &str) -> Reply {
        let all = self.at_work();
        let low = name.to_lowercase();
        let one = all
            .all
            .iter()
            .find(|one| one.name.to_lowercase().contains(&low));
        let Some(one) = one else {
            return Reply::say(t!("slow.app_isnt_open", name = running::first_up(name)))
                .choice(t!("slow.whole_computer"), "why is my computer slow");
        };
        let name = running::first_up(&one.name);
        let mut text = t!(
            "slow.the_app_has",
            name = name,
            part = format!("{:.0}", one.work),
            memory = size(one.kb),
            free = size(all.free_kb)
        );
        text.push_str("\n\n");
        // Less than an eighth of all memory left, and big itself.
        text.push_str(&match (one.work >= 20.0, all.free_kb * 8 < all.total_kb) {
            (true, _) => t!("slow.app_works_hard", name = name),
            (false, true) => t!("slow.app_lacks_memory", name = name),
            (false, false) => t!("slow.app_isnt_busy", name = name),
        });
        Reply::say(text)
            .choice(
                t!("slow.close_it", name = name),
                format!("close {}", one.name),
            )
            .choice(t!("slow.its_slow_now"), [&one.name, " is slow"].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_slow() {
        for (text, wanted) in [
            (ALWAYS, Some(Wish::Always)),
            (ONE_APP, Some(Wish::OneApp)),
            (ANSWERS, Some(Wish::Answers)),
            (NOW, Some(Wish::Now)),
            ("why are you so slow", Some(Wish::Answers)),
            ("why do you take so long to answer?", Some(Wish::Answers)),
            ("Firefox is slow", Some(Wish::App("firefox".into()))),
            (
                "why does LibreOffice Writer take forever to open",
                Some(Wish::App("libreoffice writer".into())),
            ),
            ("it's always slow", Some(Wish::Always)),
            ("why is my computer slow", None),
            ("the internet is slow", None),
            ("why was it slow this morning", None),
            ("slow down", None),
            ("play something slow", None),
        ] {
            assert_eq!(understand(text), wanted, "{text}");
        }
    }

    #[test]
    fn only_what_is_there_is_a_cause() {
        let good = "MemTotal=33554432\nMemAvailable=20000000\nSwapTotal=0\nSwapFree=0\ncores=16\n\
                    card=amdgpu\ncompute=yes\nfull=40\nfree=90000000\nspins=0\npower=balanced\n\
                    starts=2\nwaits=0.00\n";
        assert!(Found::read(good).causes(true).is_empty());
        let poor = "MemTotal=4000000\nMemAvailable=200000\nSwapTotal=4000000\nSwapFree=1000000\n\
                    cores=2\nvm=vmware\ncard=vmwgfx\nfull=95\nfree=1500000\nspins=1\n\
                    power=power-saver\nstarts=9\nwaits=12.5\nheat=91000\n";
        let found = Found::read(poor);
        assert_eq!(found.degrees, 91);
        let causes: Vec<String> = found.causes(true).into_iter().map(|c| c.text).collect();
        assert_eq!(causes.len(), 7, "{causes:?}");
        assert!(causes[0].contains("2.9 GB"), "{causes:?}");
    }
}
