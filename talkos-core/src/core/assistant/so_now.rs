//! "How many desktops are there?", "which app is in front?", "is firefox still
//! open?": what is so on the screen at this moment, read there and then.
//!
//! A sentence is taken apart into what it is about and what it wants to know.
//! It has an answer here only when nothing is left over, so "how many icons are
//! on my desktop?" is about something else and goes on. A model gets the same
//! state to read for anything that this doesn't answer.

use serde::Deserialize;

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use super::windows::call;
use super::work::Job;
use crate::core::desktop::apps::{self, Found};
use crate::core::hands_off;
use crate::t;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Desktop {
    /// TalkOS has one of them to itself.
    pub(super) own: bool,
    desktops: u32,
    /// The number of the one they look at.
    pub(super) here: u32,
    /// The desktop makes them as they are needed, and keeps an empty one last.
    grows: bool,
    screens: Vec<(u32, u32)>,
    pub(super) windows: Vec<Open>,
    /// From left to right.
    pub(super) spaces: Vec<Space>,
    /// An older part of the desktop only counts them from left to right.
    #[serde(skip)]
    pub(super) keeps_numbers: bool,
}

/// One desktop.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Space {
    pub(super) number: u32,
    pub(super) name: String,
    /// Stays when nothing is on it.
    pub(super) kept: bool,
    /// The empty one that always waits at the end.
    pub(super) spare: bool,
    /// Where TalkOS is.
    pub(super) home: bool,
    /// What it is for, when TalkOS has one of its own: "paco", "web", "work".
    pub(super) role: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Open {
    pub(super) id: u64,
    pub(super) app: String,
    title: String,
    pub(super) desktop: u32,
    pub(super) everywhere: bool,
    hidden: bool,
    front: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Thing {
    Desktops,
    Windows,
    Apps,
    Screens,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asked {
    HowMany(Thing),
    /// "How many apps do I have?"
    Installed,
    /// "Which desktop is this?", "which app is in front?"
    Which(Thing),
    /// "Is there a third desktop?", or only "another one".
    IsThere(Thing, u32),
    /// "Is firefox still open?"
    IsOpen(String),
}

/// Words that only hold such a question together.
const AROUND: &[&str] = &[
    "the",
    "a",
    "an",
    "my",
    "your",
    "our",
    "this",
    "that",
    "these",
    "those",
    "there",
    "here",
    "of",
    "on",
    "in",
    "at",
    "to",
    "for",
    "do",
    "does",
    "did",
    "i",
    "you",
    "we",
    "it",
    "have",
    "has",
    "had",
    "got",
    "get",
    "is",
    "are",
    "am",
    "be",
    "been",
    "being",
    "was",
    "now",
    "right",
    "just",
    "currently",
    "current",
    "moment",
    "all",
    "total",
    "altogether",
    "any",
    "virtual",
    "work",
    "computer",
    "pc",
    "machine",
    "still",
    "already",
    "one",
    "ones",
    "exist",
    "available",
    "using",
    "use",
    "used",
    "connected",
    "attached",
    "plugged",
    "hooked",
    "up",
    "going",
    "and",
    "with",
    "me",
    "us",
    "see",
    "exactly",
    "actually",
    "really",
    "even",
    "or",
    "not",
    "else",
    "running",
    "open",
    "opened",
    "active",
    "showing",
    "shown",
    "front",
    "top",
    "focused",
    "focus",
    "so",
    "paco",
    "please",
    "many",
    "number",
    "count",
    "how",
    "what",
    "which",
    "where",
    "whats",
    "tell",
    "know",
    "if",
    "whether",
    "can",
    "could",
    "ok",
    "okay",
    "hey",
    "different",
    "separate",
];

const DONE: &[&str] = &["open", "opened", "running", "started", "active", "up"];

fn thing(word: &str) -> Option<Thing> {
    Some(match word {
        "desktop" | "desktops" | "workspace" | "workspaces" | "desk" | "desks" | "spaces" => {
            Thing::Desktops
        }
        "window" | "windows" => Thing::Windows,
        "app" | "apps" | "application" | "applications" | "program" | "programs" => Thing::Apps,
        "screen" | "screens" | "monitor" | "monitors" | "display" | "displays" => Thing::Screens,
        _ => return None,
    })
}

/// "A third one", "desktop 4", "another one".
fn which_one(words: &[&str]) -> Option<u32> {
    words.iter().find_map(|word| {
        Some(match *word {
            "another" | "other" | "more" | "extra" | "second" | "2nd" | "two" => 2,
            "third" | "3rd" | "three" => 3,
            "fourth" | "4th" | "four" => 4,
            "fifth" | "5th" | "five" => 5,
            word => word.parse().ok().filter(|n| (1..=36).contains(n))?,
        })
    })
}

/// `before` is what was talked about last, for "and how many are there?".
pub(super) fn understand(text: &str, before: &str) -> Option<Asked> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.?!".contains(c))
        .map(|w| w.strip_suffix("'s").unwrap_or(w))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    let of = |words: &[&str]| words.iter().find_map(|w| thing(w));
    let known = |w: &&str| AROUND.contains(w) || thing(w).is_some() || which_one(&[w]).is_some();
    if !words.iter().all(known) {
        return is_open(&words);
    }
    let many = has(&["many", "number", "count"]);
    let named = of(&words);
    // Right after "go to desktop 2", they are about desktops.
    let about = named.or_else(|| {
        let before = before.to_lowercase();
        let before: Vec<&str> = before
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let place = many || has(&["where"]) && has(&["am", "are"]) && has(&["i", "we"]);
        of(&before).filter(|_| place)
    })?;
    if many {
        let open = has(DONE) || has(&["now", "currently", "moment", "going"]);
        return Some(match about {
            Thing::Apps if !open => Asked::Installed,
            about => Asked::HowMany(about),
        });
    }
    let front = has(&["front", "top", "focused", "focus", "active", "using"]);
    let me = has(&["am", "are"]) && has(&["i", "we"]);
    match about {
        Thing::Windows | Thing::Apps if front => return Some(Asked::Which(about)),
        Thing::Desktops | Thing::Screens => {
            let this = words.windows(2).any(|w| {
                ["which", "what"].contains(&w[0]) && thing(w[1]).is_some()
                    || w[0] == "is" && w[1] == "this"
            });
            if about == Thing::Desktops && (this || me) && !has(&["there"]) {
                return Some(Asked::Which(about));
            }
        }
        _ => {}
    }
    let there = has(&["there"]) || has(&["have", "got"]);
    let number = which_one(&words)?;
    (there && matches!(about, Thing::Desktops | Thing::Screens))
        .then_some(Asked::IsThere(about, number))
}

/// "Is the calculator still open?"
fn is_open(words: &[&str]) -> Option<Asked> {
    let start = words.iter().position(|w| ["is", "are"].contains(w))?;
    let (end, last) = words.iter().enumerate().next_back()?;
    let end = match *last {
        "now" | "moment" | "currently" => words.iter().rposition(|w| DONE.contains(w))?,
        last if DONE.contains(&last) => end,
        _ => return None,
    };
    let around = ["the", "my", "still", "already", "app", "currently", "now"];
    let name: Vec<&str> = words.get(start + 1..end)?.to_vec();
    let name: Vec<&str> = name.into_iter().filter(|w| !around.contains(w)).collect();
    (start == 0 && (1..=4).contains(&name.len())).then(|| Asked::IsOpen(name.join(" ")))
}

/// Read `('{"desktops":2}',)`.
fn read(text: &str) -> Option<Desktop> {
    let inside = text.trim().strip_prefix('(')?.strip_suffix(",)")?;
    let mark = inside.chars().next().filter(|c| ['\'', '"'].contains(c))?;
    let inside = inside.strip_prefix(mark)?.strip_suffix(mark)?;
    let mut plain = String::new();
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => plain.extend(chars.next()),
            c => plain.push(c),
        }
    }
    let mut now: Desktop = serde_json::from_str(&plain).ok()?;
    now.keeps_numbers = !now.spaces.is_empty();
    if !now.keeps_numbers {
        let empty = |n: u32| now.windows.iter().all(|w| w.desktop != n);
        let spare = |n: u32| now.grows && n > 1 && n == now.desktops && n != now.here && empty(n);
        now.spaces = (1..=now.desktops)
            .map(|number| Space {
                number,
                spare: spare(number),
                ..Space::default()
            })
            .collect();
    }
    Some(now)
}

pub(super) fn state_command() -> String {
    call("State", "")
}

pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => t!("so_now.and", first = first.join(", "), last = last),
    }
}

impl Desktop {
    fn apps(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for window in self.windows.iter().filter(|w| !w.app.is_empty()) {
            if !names.contains(&window.app) {
                names.push(window.app.clone());
            }
        }
        names
    }

    fn sizes(&self) -> String {
        let size = |(wide, high): &(u32, u32)| t!("so_now.size", wide = wide, high = high);
        listed(&self.screens.iter().map(size).collect::<Vec<_>>())
    }

    /// The empty one at the end waits to be used. The list of desktops leaves
    /// it out too.
    fn one_waits(&self) -> bool {
        let last = self.desktops;
        let empty = self.windows.iter().all(|w| w.desktop != last);
        self.grows && empty && last > 1 && self.here != last
    }

    fn how_many_desktops(&self) -> String {
        let (waits, here) = (self.one_waits(), self.here);
        let all = self.desktops - u32::from(waits);
        let count = match all {
            1 => t!("so_now.one_desktop").to_string(),
            _ => t!("so_now.desktops", all = all, here = here),
        };
        match waits {
            true => [&count, t!("so_now.an_empty_one_waits")].join(" "),
            false => count,
        }
    }

    fn answer(&self, asked: &Asked) -> Option<String> {
        Some(match asked {
            Asked::HowMany(Thing::Desktops) => self.how_many_desktops(),
            Asked::HowMany(Thing::Screens) => match self.screens.len() {
                0 => return None,
                1 => t!("so_now.one_screen", size = self.sizes()),
                n => t!("so_now.screens", n = n, sizes = self.sizes()),
            },
            Asked::HowMany(Thing::Windows) => match self.windows.len() {
                0 => t!("so_now.nothing_open").into(),
                1 => t!("so_now.one_window", app = self.apps().join("")),
                n => t!("so_now.windows", n = n, apps = listed(&self.apps())),
            },
            Asked::HowMany(Thing::Apps) => match self.apps().len() {
                0 => t!("so_now.nothing_open").into(),
                1 => t!("so_now.one_app", app = self.apps().join("")),
                n => t!("so_now.apps", n = n, apps = listed(&self.apps())),
            },
            Asked::Which(Thing::Desktops) => match self.desktops - u32::from(self.one_waits()) {
                1 => t!("so_now.one_desktop").into(),
                all => t!("so_now.this_desktop", here = self.here, all = all),
            },
            Asked::Which(Thing::Windows | Thing::Apps) => {
                match self.windows.iter().find(|w| w.front) {
                    Some(w) if w.title.is_empty() || w.title == w.app => {
                        t!("so_now.in_front", app = w.app)
                    }
                    Some(w) => t!("so_now.in_front_with", app = w.app, title = w.title),
                    None => t!("so_now.only_me_in_front").into(),
                }
            }
            Asked::IsThere(Thing::Desktops, n) => {
                let word = match *n <= self.desktops {
                    true => t!("so_now.yes"),
                    false => t!("so_now.no"),
                };
                [word, &self.how_many_desktops()].join(" ")
            }
            Asked::IsThere(Thing::Screens, n) if !self.screens.is_empty() => {
                let (word, rest) = match *n as usize <= self.screens.len() {
                    true => (t!("so_now.yes"), Asked::HowMany(Thing::Screens)),
                    false => (t!("so_now.no"), Asked::HowMany(Thing::Screens)),
                };
                [word, &self.answer(&rest)?].join(" ")
            }
            Asked::Which(Thing::Screens)
            | Asked::IsThere(..)
            | Asked::IsOpen(_)
            | Asked::Installed => return None,
        })
    }
}

impl Assistant {
    /// Whether the only wish in it is an answer. What someone taught for these
    /// words is their word for a deed.
    pub(super) fn only_wants_to_know(&self, text: &str) -> bool {
        !self.by_menu
            && !self.pressed
            && self.learned.wants(text).is_none()
            && hands_off::only_asks(text)
    }

    pub(super) fn desktop_now(&self) -> Option<Desktop> {
        let outcome = self.look_up(&state_command());
        outcome.success().then(|| read(&outcome.stdout)).flatten()
    }

    pub(super) fn what_is_so(&mut self, text: &str) -> Option<Reply> {
        let before = self.before.as_ref().map(|b| b.text.clone());
        // "What's open on desktop 2?" is about what is on it.
        if self.is_about_desktops(text) {
            return None;
        }
        let asked = understand(text, before.as_deref().unwrap_or_default())?;
        if asked == Asked::Installed {
            let count = (self.parts.apps)().len();
            return Some(Reply::say(t!("so_now.installed", count = count)));
        }
        if !self.parts.desktop.has_preferences() {
            return None;
        }
        if let Asked::IsOpen(name) = &asked {
            return self.is_it_open(name);
        }
        let now = self.desktop_now()?;
        Some(Reply::say(now.answer(&asked)?))
    }

    fn is_it_open(&mut self, said: &str) -> Option<Reply> {
        let app = match apps::find(&(self.parts.apps)(), said) {
            Found::One(app) => app.name,
            _ => return None,
        };
        let open = self.windows();
        let mine = self.named(&open, said).len();
        let there = self.desktop_now().and_then(|now| {
            let one = now.windows.into_iter().find(|w| w.app == app)?;
            (one.desktop != now.here).then_some(one.desktop)
        });
        Some(Reply::say(match (mine, there) {
            (0, _) if self.runs_by_name(said) => t!("so_now.runs_unseen", app = app),
            (0, _) => t!("so_now.not_open", app = app),
            (_, Some(desktop)) => t!("so_now.open_there", app = app, desktop = desktop),
            _ => t!("so_now.is_open", app = app),
        }))
    }

    /// Something took a question for an order. Nothing came of that, and now it
    /// gets its answer, by looking only.
    pub(super) fn by_what_is_so(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        self.log(
            "INFO",
            "a question was taken for an order, and nothing was done",
        );
        session.pending = None;
        self.hunch = None;
        self.acted = None;
        self.ran.borrow_mut().clear();
        let look = || self.work_on(session, Job::question(text), progress);
        hands_off::while_asked(true, look).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two() -> Desktop {
        read(
            r#"('{"desktops":3,"here":2,"grows":true,"screens":[[1280,800]],"windows":[{"app":"Files","title":"Bob\'s things","desktop":2,"front":true},{"app":"Firefox","title":"News","desktop":1},{"app":"Files","title":"Home","desktop":1}]}',)"#,
        )
        .unwrap()
    }

    #[test]
    fn it_is_about_what_it_says() {
        for (said, asked) in [
            (
                "how many desktops are there?",
                Some(Asked::HowMany(Thing::Desktops)),
            ),
            (
                "How many workspaces do I have",
                Some(Asked::HowMany(Thing::Desktops)),
            ),
            (
                "how many desktop spaces are there?",
                Some(Asked::HowMany(Thing::Desktops)),
            ),
            (
                "which desktop am I on right now?",
                Some(Asked::Which(Thing::Desktops)),
            ),
            ("What desktop is this?", Some(Asked::Which(Thing::Desktops))),
            (
                "is there a third desktop?",
                Some(Asked::IsThere(Thing::Desktops, 3)),
            ),
            (
                "do I have a second monitor",
                Some(Asked::IsThere(Thing::Screens, 2)),
            ),
            (
                "how many windows are open",
                Some(Asked::HowMany(Thing::Windows)),
            ),
            ("How many apps do I have?", Some(Asked::Installed)),
            ("which app is in front?", Some(Asked::Which(Thing::Apps))),
            (
                "Is Firefox still open?",
                Some(Asked::IsOpen("firefox".into())),
            ),
            ("how many icons are on my desktop?", None),
            ("what is on my desktop?", None),
            ("what files are on my desktop?", None),
            ("how many files do I have", None),
            ("where is my budget?", None),
        ] {
            assert_eq!(understand(said, ""), asked, "{said}");
        }
        let after = "change to desktop 2";
        let how_many = Some(Asked::HowMany(Thing::Desktops));
        assert_eq!(understand("and how many are there?", after), how_many);
        assert_eq!(
            understand("where am i?", after),
            Some(Asked::Which(Thing::Desktops))
        );
        assert_eq!(understand("where am i?", ""), None);
    }

    #[test]
    fn it_says_what_is_there() {
        let now = two();
        let says = |asked| now.answer(&asked).unwrap();
        assert!(says(Asked::HowMany(Thing::Desktops)).starts_with("There are 2 desktops"));
        assert_eq!(says(Asked::Which(Thing::Desktops)), "Desktop 2 of 2.");
        assert_eq!(
            says(Asked::HowMany(Thing::Windows)),
            "3 windows are open, from Files and Firefox."
        );
        assert_eq!(
            says(Asked::Which(Thing::Apps)),
            "Files, with \"Bob's things\"."
        );
        assert!(says(Asked::IsThere(Thing::Desktops, 4)).starts_with("No."));
    }
}
