//! What is running, in words: which program takes the memory or the work.
//!
//! One program is many processes, so they are added up. And a computer that
//! speaks has to know itself: what thinks for Paco is Paco.

use std::collections::HashMap;
use std::time::Duration;

use super::engine::{Assistant, Session};
use super::reply::Reply;
use crate::core::desktop::apps::App;
use crate::core::exec::plan::quote;
use crate::core::text::shorten;
use crate::t;

/// Size, work, the group it belongs to and its name. Then all there is.
const ALL: &str = "ps -eo rss=,pcpu=,cgroup:300=,comm=; echo ==; grep MemTotal /proc/meminfo";

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Using {
    pub name: String,
    me: bool,
    pub kb: u64,
    pub work: f64,
    /// The name is that of a process, which says little to most people.
    is_process: bool,
}

pub(super) struct AtWork {
    pub all: Vec<Using>,
    pub free_kb: u64,
    pub total_kb: u64,
}

/// Parts of the desktop and the system that nobody knows by name.
const KNOWN: &[(&str, &str)] = &[
    ("gnome-shell", "the desktop"),
    ("Xwayland", "the desktop"),
    ("mutter-x11-fram", "the desktop"),
    ("ding", "the desktop"),
    ("gjs", "the desktop"),
    ("localsearch-3", "the search for files"),
    ("tracker-miner-f", "the search for files"),
    ("snapd", "the store for apps"),
    ("snap-store", "the store for apps"),
    ("packagekitd", "software updates"),
    ("unattended-upgr", "software updates"),
    ("apt-get", "software updates"),
    ("apt", "software updates"),
    ("dpkg", "software updates"),
    ("pipewire", "sound"),
    ("wireplumber", "sound"),
    ("NetworkManager", "the network"),
];

fn read(out: &str, apps: &[App]) -> (Vec<Using>, u64) {
    let (lines, total) = out.split_once("\n==").unwrap_or((out, ""));
    let total = total
        .split_whitespace()
        .find_map(|w| w.parse().ok())
        .unwrap_or(0);
    let mut all: Vec<Using> = Vec::new();
    for line in lines.lines() {
        let mut words = line.split_whitespace();
        let (Some(kb), Some(work), Some(group)) = (
            words.next().and_then(|w| w.parse::<u64>().ok()),
            words.next().and_then(|w| w.parse::<f64>().ok()),
            words.next(),
        ) else {
            continue;
        };
        let program = words.collect::<Vec<_>>().join(" ");
        // The kernel's own have no size.
        if kb == 0 || program == "ps" {
            continue;
        }
        let (name, me) = whose(group, &program, apps);
        match all.iter_mut().find(|one| one.name == name) {
            Some(one) => {
                one.kb += kb;
                one.work += work;
            }
            None => all.push(Using {
                is_process: name == program,
                name,
                me,
                kb,
                work,
            }),
        }
    }
    (all, total)
}

/// The app that a process belongs to, and whether that is me.
pub(super) fn whose(group: &str, program: &str, apps: &[App]) -> (String, bool) {
    let unit = group.rsplit('/').next().unwrap_or(group);
    let mine = [
        "talkosd",
        "talkos-overlay",
        "talkos",
        "ollama",
        "llama-server",
    ];
    if mine.contains(&program) || unit.contains("ollama") || unit.starts_with("talkosd") {
        return ("me".to_string(), true);
    }
    // "app-gnome-org.gnome.Nautilus-2301.scope", "snap.firefox.firefox-….scope"
    let unit = unit.replace("\\x2d", "-");
    let app = apps.iter().find(|app| {
        let id = app.id.trim_end_matches(".desktop");
        let snap = id.split('_').next().unwrap_or(id);
        unit.contains(&format!("-{id}-"))
            || unit.contains(&format!("-{id}@"))
            || unit.starts_with(&format!("snap.{snap}."))
    });
    let app = app.or_else(|| {
        apps.iter().find(|app| {
            // The system cuts the name of a process short.
            let short: String = app.program.chars().take(15).collect();
            !short.is_empty() && short == program
        })
    });
    if let Some(app) = app {
        return (app.name.clone(), false);
    }
    let known = KNOWN.iter().find(|(name, _)| *name == program);
    let helps = [
        "gsd-",
        "xdg-",
        "at-spi",
        "ibus-",
        "goa-",
        "gvfs",
        "evolution-",
    ];
    let name = match known {
        Some((_, name)) => name,
        None if group.contains("/session.slice/") => "the desktop",
        None if helps.iter().any(|start| program.starts_with(start)) => "the desktop",
        None if group.contains("/system.slice/") || group.ends_with("/init.scope") => {
            "the system itself"
        }
        None => program,
    };
    (name.to_string(), false)
}

pub(super) fn size(kb: u64) -> String {
    match kb as f64 / 1_048_576.0 {
        gb if gb >= 0.95 => t!("running.gb", gb = format!("{:.1}", gb)),
        gb => t!("running.mb", gb = format!("{:.0}", gb * 1024.0)),
    }
}

pub(super) fn first_up(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

impl Assistant {
    /// The list behind the answer: the point first, then a line for each, with
    /// headings and names that are whole.
    fn listed(&self, now: &AtWork, by_memory: bool) -> String {
        let top: Vec<&Using> = now.all.iter().take(LISTED).collect();
        let about = self.what_they_are(&top);
        let name = |one: &Using| match (one.me, about.get(one.name.as_str())) {
            (true, _) => t!("running.me_with_the_model").to_string(),
            (_, Some(about)) => shorten(&[about, " (", &one.name, ")"].concat(), WIDE),
            _ => shorten(&first_up(&one.name), WIDE),
        };
        let busy: f64 = now.all.iter().map(|one| one.work).sum();
        let head = match by_memory {
            true => t!(
                "running.by_memory",
                free = size(now.free_kb),
                total = size(now.total_kb)
            ),
            false => t!(
                "running.by_work",
                part = format!("{:.0}", busy.min(100.0)),
                free = size(now.free_kb),
                total = size(now.total_kb)
            ),
        };
        let row = |name: &str, work: &str, kb: &str| {
            let gap = " ".repeat(WIDE.saturating_sub(name.chars().count()));
            [name.to_string(), gap, format!("{work:>10}{kb:>9}")].concat()
        };
        let mut lines = vec![
            head,
            String::new(),
            row(
                t!("running.program"),
                t!("running.processor"),
                t!("running.memory"),
            ),
        ];
        lines.extend(
            top.iter()
                .map(|one| row(&name(one), &format!("{:.0}%", one.work), &size(one.kb))),
        );
        lines.join("\n")
    }

    /// What the package says that a process belongs to: "tracker-extract-3" is
    /// "metadata database, indexer and search tool".
    fn what_they_are(&self, all: &[&Using]) -> HashMap<String, String> {
        let names: Vec<String> = all
            .iter()
            .filter(|one| one.is_process)
            .map(|one| quote(&one.name))
            .collect();
        if names.is_empty() {
            return HashMap::new();
        }
        let ask = [
            "for n in ",
            &names.join(" "),
            "; do e=$(readlink \"/proc/$(pgrep -o -- \"^${n:0:15}\")/exe\"); \
             [ -n \"$e\" ] || e=$(command -v -- \"$n\") || continue; \
             p=$(dpkg -S \"$e\" 2>/dev/null | head -n 1 | cut -d: -f1); [ -n \"$p\" ] || continue; \
             printf '%s\\t%s\\n' \"$n\" \"$(dpkg-query -W -f '${binary:Summary}' \"$p\" 2>/dev/null)\"; \
             done",
        ]
        .concat();
        let said = self.look_up(&ask).stdout;
        said.lines()
            .filter_map(|line| line.split_once('\t'))
            .filter(|(_, about)| !about.trim().is_empty())
            .map(|(name, about)| (name.to_string(), first_up(about.trim())))
            .collect()
    }

    pub(super) fn runs_by_name(&self, name: &str) -> bool {
        let look = self.parts.system.look_at_work();
        let apps = (self.parts.apps)();
        let low = name.to_lowercase();
        look.since(&look).iter().any(|share| {
            let (name, me) = whose(&share.unit, &share.program, &apps);
            !me && name.to_lowercase().contains(&low)
        })
    }

    /// What each program does at this moment, the hardest worker first.
    pub(super) fn at_work(&self) -> AtWork {
        let before = self.parts.system.look_at_work();
        std::thread::sleep(A_MOMENT);
        let now = self.parts.system.look_at_work();
        let apps = (self.parts.apps)();
        let mut all: Vec<Using> = Vec::new();
        for share in now.since(&before) {
            let (name, me) = whose(&share.unit, &share.program, &apps);
            let work = share.cores / now.cores() * 100.0;
            match all.iter_mut().find(|one| one.name == name) {
                Some(one) => {
                    one.kb += share.kb;
                    one.work += work;
                }
                None => all.push(Using {
                    is_process: name == share.program,
                    name,
                    me,
                    kb: share.kb,
                    work,
                }),
            }
        }
        all.sort_by(|a, b| b.work.total_cmp(&a.work));
        AtWork {
            all,
            free_kb: now.free_kb(),
            total_kb: now.total_kb(),
        }
    }

    /// "What is slowing the computer down?": who works hard at this moment, not
    /// on average since it was opened.
    pub(super) fn what_works_the_hardest(&mut self, session: &mut Session) -> Reply {
        let now = self.at_work();
        let [first, rest @ ..] = now.all.as_slice() else {
            return Reply::sorry(t!("running.i_couldnt_see_whats_running"));
        };
        session.behind = Some(self.listed(&now, false));
        let busy: f64 = now.all.iter().map(|one| one.work).sum();
        let part = |one: &Using| format!("{:.0}", one.work);
        let hard = first.work >= HARD;
        let mut text = match (hard, first.me) {
            (false, _) => t!(
                "slow.quiet",
                part = format!("{:.0}", busy.min(100.0)),
                free = size(now.free_kb),
                total = size(now.total_kb)
            ),
            (true, true) => t!("running.thats_me_thinking_is_the_hardest").to_string(),
            (true, false) => t!(
                "running.works_the_hardest_right_now",
                name = first_up(&first.name),
                part = part(first)
            ),
        };
        let next = rest.first().filter(|next| hard && next.work >= HARD);
        if let Some(next) = next {
            let name = match next.me {
                true => t!("running.i_come_next").to_string(),
                false => t!("running.comes_next", name = first_up(&next.name)),
            };
            text.push_str(&t!("running.with_part", name = name, part = part(next)));
        }
        let mut reply = self.and_what_else(text, !hard);
        if hard && !first.me && !first.is_process && first.name != "the desktop" {
            // What it is about is right there.
            let close = t!("slow.close_it", name = first_up(&first.name));
            reply = reply.choice(close, format!("close {}", first.name));
        }
        reply.choice(t!("running.show_me"), SHOW)
    }

    /// "What is running?": the windows, and what works behind them.
    pub(super) fn what_runs(&mut self) -> Reply {
        let now = self.at_work();
        if now.all.is_empty() {
            return Reply::sorry(t!("running.i_couldnt_see_whats_running"));
        }
        let mut open: Vec<String> = self.windows().into_iter().map(|w| w.app).collect();
        open.sort();
        open.dedup();
        let open = match open.is_empty() {
            true => String::new(),
            false => t!("running.these_are_open", apps = open.join(", ")) + " ",
        };
        Reply::say([&open, t!("running.the_busiest_first")].concat())
            .details(self.listed(&now, false))
    }

    pub(super) fn what_takes_the_most(&mut self, session: &mut Session) -> Reply {
        let out = self.run_quietly(ALL).stdout;
        let (mut all, total) = read(&out, &(self.parts.apps)());
        all.sort_by_key(|one| std::cmp::Reverse(one.kb));
        let [first, rest @ ..] = all.as_slice() else {
            return Reply::sorry(t!("running.i_couldnt_see_whats_running"));
        };
        let text = match first.me {
            true => t!(
                "running.thats_me_with_of_the_there",
                kb = size(first.kb),
                total = size(total)
            ),
            false => t!(
                "running.uses_the_most_memory_of_the",
                name = first_up(&first.name),
                kb = size(first.kb),
                total = size(total)
            ),
        };
        let then = rest.first().map_or(String::new(), |next| {
            let name = match next.me {
                true => t!("running.i_come_next").to_string(),
                false => t!("running.comes_next", name = first_up(&next.name)),
            };
            t!("running.with", name = name, kb = size(next.kb))
        });
        let free_kb = self.parts.system.look_at_work().free_kb();
        let now = AtWork {
            all,
            free_kb,
            total_kb: total,
        };
        session.behind = Some(self.listed(&now, true));
        Reply::say(format!("{text}{then}")).choice(t!("running.show_me"), SHOW)
    }
}

/// Long enough to tell who works now.
const A_MOMENT: Duration = Duration::from_millis(900);
/// From this much of the whole processor on, someone may notice.
const HARD: f64 = 8.0;
const LISTED: usize = 8;
/// As wide as a name may be, so that all three columns fit the window.
const WIDE: usize = 44;

/// Behind an answer that said it in words.
pub(super) const SHOW: &str = "show me the list";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_what_belongs_together_and_knows_itself() {
        let app = |id: &str, name: &str, program: &str| App {
            id: id.into(),
            name: name.into(),
            program: program.into(),
            ..App::default()
        };
        let apps = [
            app("firefox_firefox", "Firefox", "firefox"),
            app("org.gnome.Nautilus", "Files", "nautilus"),
            app("org.gnome.TextEditor", "Text Editor", "gnome-text-editor"),
        ];
        let (all, total) = read(
            "6000000 15.6 0::/system.slice/ollama.service llama-server\n\
             90000 0.1 0::/system.slice/ollama.service ollama\n\
             500000 0.1 0::/user.slice/app.slice/snap.firefox.firefox-1a.scope firefox\n\
             300000 0.1 0::/user.slice/app.slice/snap.firefox.firefox-1a.scope Privileged Cont\n\
             250000 0.0 0::/user.slice/app.slice/app-gnome-org.gnome.Nautilus-23.scope nautilus\n\
             240000 0.0 0::/user.slice/x.scope gnome-text-edit\n\
             280000 0.9 0::/user.slice/session.slice/org.gnome.Shell@user.service gnome-shell\n\
             0 0.0 - kworker/0:1\n\
             ==\n\
             MemTotal:       16321000 kB\n",
            &apps,
        );
        let of = |name: &str| all.iter().find(|one| one.name == name).unwrap().kb;
        assert_eq!((of("me"), of("Firefox")), (6_090_000, 800_000));
        assert_eq!((of("Files"), of("Text Editor")), (250_000, 240_000));
        assert_eq!(
            (of("the desktop"), all.len(), total),
            (280_000, 5, 16_321_000)
        );
        assert_eq!(
            (size(6_090_000).as_str(), size(250_000).as_str()),
            ("5.8 GB", "244 MB")
        );
    }
}
