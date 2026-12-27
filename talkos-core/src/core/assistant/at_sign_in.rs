//! What opens by itself at the start of a day: "open Slack, my mail and
//! example.com when I turn on my PC, only on workdays".
//!
//! One sentence sets it up, with no name for the bunch and no folder to look
//! for. Each thing is a row in the to-dos, so it can be dropped alone. One
//! program without any conditions goes to the desktop's own list instead, see
//! `defaults.rs`, and "what starts by itself?" shows both.

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, Local};

use super::engine::{Assistant, Session};
use super::everyday::{capital, together};
use super::reply::Reply;
use super::schedule::{content_words, same, Draft, When};
use super::setups::{self, Item, Thing};
use crate::core::exec::plan::quote;
use crate::core::todos::{Back, Kind, State, Todo};
use crate::t;

type Step = (&'static [&'static str], bool);

const PC: &[&str] = &[
    "computer",
    "pc",
    "machine",
    "laptop",
    "desktop",
    "system",
    "it",
    "everything",
    "mac",
    "box",
];
const WHOSE: &[&str] = &["my", "the", "this", "that"];
const ON: &[&str] = &["on", "up", "in", "back"];

const SITS: &[&str] = &[
    "log", "sign", "logged", "signed", "login", "signin", "get", "come", "sit",
];

/// The ways to say that the day starts at the computer. `true` is a word that
/// can be missing.
const CLAUSES: &[&[Step]] = &[
    &[
        (&["i"], false),
        (SITS, false),
        (&["in", "on", "down", "back", "into"], true),
    ],
    &[
        (&["i"], false),
        (SITS, false),
        (&["in", "on", "down", "back", "into"], true),
        (&["to", "at", "on", "from", "into"], false),
        (WHOSE, true),
        (PC, false),
    ],
    &[
        (&["i"], false),
        (
            &[
                "turn", "switch", "power", "boot", "start", "fire", "open", "turned", "started",
                "booted",
            ],
            false,
        ),
        (ON, true),
        (WHOSE, true),
        (PC, false),
        (ON, true),
    ],
    &[
        (WHOSE, true),
        (PC, false),
        (&["is", "has", "gets"], true),
        (
            &[
                "starts", "boots", "turns", "comes", "powers", "started", "booted", "turned",
                "wakes", "on", "up",
            ],
            false,
        ),
        (ON, true),
    ],
];
const LEADS: &[&[&str]] = &[
    &["when"],
    &["whenever"],
    &["once"],
    &["after"],
    &["every", "time"],
    &["each", "time"],
    &["any", "time"],
    &["anytime"],
    &["as", "soon", "as"],
    &["right", "after"],
    &["the", "moment"],
];
const SHORT: &[&str] = &[
    "at login",
    "on login",
    "at log in",
    "at sign in",
    "at sign-in",
    "on sign-in",
    "at startup",
    "on startup",
    "at start up",
    "on start up",
    "at start-up",
    "on start-up",
    "at boot",
    "on boot",
];

/// How many words of these say it, from the first one on.
fn clause(words: &[&str]) -> Option<usize> {
    let two = words.get(..2).map(|w| w.join(" "));
    let three = words.get(..3).map(|w| w.join(" "));
    if three.is_some_and(|w| SHORT.contains(&w.as_str())) {
        return Some(3);
    }
    if two.is_some_and(|w| SHORT.contains(&w.as_str())) {
        return Some(2);
    }
    // "Let the mail start with the computer."
    if matches!(words, ["with", whose, pc, ..] if WHOSE.contains(whose) && PC[..5].contains(pc)) {
        return Some(3);
    }
    let lead = LEADS
        .iter()
        .filter(|lead| words.starts_with(lead))
        .map(|lead| lead.len())
        .max()?;
    let rest = &words[lead..];
    CLAUSES
        .iter()
        .filter_map(|steps| {
            let mut at = 0;
            for (step, missing) in steps.iter() {
                match rest.get(at) {
                    Some(word) if step.contains(word) => at += 1,
                    _ if *missing => {}
                    _ => return None,
                }
            }
            // "When I get mail" and "when I open it" say something else.
            let said = &rest[..at];
            let has = |any: &[&str]| said.iter().any(|w| any.contains(w));
            let vague = has(&["get", "come", "sit", "open"]);
            let clear = !vague || has(&PC[..5]);
            let whole = has(&["login", "signin"]) || said.len() > 2;
            (clear && whole).then_some(lead + at)
        })
        .max()
}

/// The sentence without "when I turn on my PC", when it says that.
pub(super) fn without_the_clause(text: &str) -> Option<String> {
    if text.trim_end().ends_with('?') {
        return None;
    }
    let typed: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = typed
        .iter()
        .map(|w| w.to_lowercase().replace('\u{2019}', "'"))
        .map(|w| w.trim_matches([',', '.', '!', ':']).to_string())
        .collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let (at, long) = (0..low.len()).find_map(|at| Some((at, clause(&low[at..])?)))?;
    let rest = [&typed[..at], &typed[at + long..]].concat();
    let rest = rest.join(" ");
    let rest = rest.trim().trim_matches(',').trim().to_string();
    (!rest.is_empty()).then_some(rest)
}

/// "I want Slack, my mail and example.com open" is a list of things to open.
/// `None` when it asks for something else.
pub(super) fn things_to_open(request: &str) -> Option<Vec<String>> {
    const OPENS: &[&str] = &[
        "open", "opens", "opened", "start", "starts", "started", "launch", "launches", "launched",
        "run", "running", "load", "loaded", "ready", "bring", "up",
    ];
    const AROUND: &[&str] = &[
        "i",
        "i'd",
        "id",
        "want",
        "need",
        "like",
        "to",
        "have",
        "make",
        "let",
        "should",
        "always",
        "automatically",
        "please",
        "be",
        "also",
        "can",
        "could",
        "would",
        "you",
        "all",
        "both",
        "of",
        "them",
        "these",
        "for",
        "me",
        "and",
        "sure",
        "that",
        "it",
        "get",
        "just",
        "also,",
        "then",
        "by",
        "itself",
        "themselves",
        "only",
        "already",
        "there",
        "waiting",
    ];
    let words: Vec<&str> = request.split_whitespace().collect();
    let bare = |w: &str| w.trim_matches([',', '.', ':']).to_lowercase();
    let is = |w: &str, any: &[&str]| any.contains(&bare(w).as_str());
    let opens = words.iter().position(|w| is(w, OPENS))?;
    // The verb is close to the start or the end, never inside of the list.
    let (mut from, mut to) = (0, words.len());
    while from < to && (is(words[from], AROUND) || is(words[from], OPENS)) {
        from += 1;
    }
    while to > from && (is(words[to - 1], AROUND) || is(words[to - 1], OPENS)) {
        to -= 1;
    }
    let list = words[from..to].join(" ");
    if list.is_empty() || (from..to).contains(&opens) && opens != from {
        return None;
    }
    // "My work apps" is the name of a bunch.
    if setups::understand(&format!("open {list}")).is_some() {
        return Some(vec![list]);
    }
    let things = setups::split_list(&list);
    let fine = !things.is_empty() && things.iter().all(|t| t.split_whitespace().count() <= 5);
    fine.then_some(things)
}

/// "What starts by itself?"
pub(super) fn asks_what_starts(low: &str) -> bool {
    let low = low.trim().trim_end_matches(['?', '.', '!']);
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 14 || has(&["why", "how", "service", "services"]) {
        return false;
    }
    let asks = has(&[
        "what", "which", "what's", "whats", "show", "list", "see", "anything",
    ]);
    let starts = has(&[
        "start", "starts", "open", "opens", "launch", "launches", "run", "runs", "starting",
        "opening", "load", "loads",
    ]);
    let alone = low.contains("by itself")
        || low.contains("by themselves")
        || low.contains("on its own")
        || low.contains("on their own")
        || has(&["automatically"])
        || (0..words.len()).any(|at| clause(&words[at..]).is_some());
    let named = has(&["startup", "start-up", "autostart"])
        && has(&["apps", "programs", "app", "list", "programmes"])
        && !has(&["add", "remove", "open", "from", "to"]);
    let first = words.first().copied().unwrap_or_default();
    asks && starts && alone && !["open", "start", "launch", "run"].contains(&first) || named
}

impl When {
    /// Whether a sign-in at this moment is one of these.
    pub(super) fn is_now(&self, now: DateTime<Local>) -> bool {
        match self {
            When::SignIn { days, from, until } => {
                let time = now.time();
                (days.is_empty() || days.contains(&now.weekday()))
                    && from.is_none_or(|from| time >= from)
                    && until.is_none_or(|until| time < until)
            }
            _ => false,
        }
    }
}

pub(super) fn is_at_sign_in(todo: &Todo) -> bool {
    todo.kind == Kind::Do
        && todo.state.is_open()
        && matches!(todo.repeat, Some(When::SignIn { .. }))
}

/// "open Slack" is about Slack.
fn thing_of(todo: &Todo) -> &str {
    todo.text.strip_prefix("open ").unwrap_or(&todo.text)
}

/// Prints the names of what the desktop starts at sign-in.
pub(super) fn list_of_starts(home: &Path) -> String {
    let own = quote(&home.join(".config/autostart").to_string_lossy());
    format!(
        "for f in {own}/*.desktop /etc/xdg/autostart/*.desktop; do \
         [ -f \"$f\" ] || continue; b=${{f##*/}}; \
         case \"$f\" in /etc/*) [ -f {own}/\"$b\" ] && continue ;; esac; \
         grep -qiE '^(Hidden|NoDisplay)=true|^X-GNOME-Autostart-enabled=false|^X-GNOME-Autostart-Phase=|^OnlyShowIn=' \"$f\" && continue; \
         grep -m1 '^Name=' \"$f\" | cut -d= -f2-; done"
    )
}

impl Assistant {
    pub(super) fn at_sign_in(&self) -> Vec<Todo> {
        let all = self.parts.todos.open().unwrap_or_default();
        all.into_iter().filter(is_at_sign_in).collect()
    }

    /// Plan it. A sentence can name many things, and each is kept by itself.
    pub(super) fn open_at_sign_in(&mut self, session: &mut Session, draft: &Draft) -> Reply {
        // One program that always starts is the desktop's own to start.
        if !draft.is_more_than_one_app() {
            let thing = things_to_open(&draft.request).and_then(|mut all| all.pop());
            let app = thing.and_then(|thing| self.find_thing(&thing));
            if let Some(Item {
                name,
                thing: Thing::App(_),
            }) = app
            {
                return self.start_at_login(&name, true);
            }
        }
        let when = draft.sign_in();
        let in_words = when.in_words();
        let mut ask = None;
        let (mut items, mut missing) = (Vec::new(), Vec::new());
        match things_to_open(&draft.request) {
            None => items.push(draft.request.clone()),
            Some(things) => {
                for thing in things {
                    let request = format!("open {thing}");
                    if let Some((name, _)) = setups::understand(&request) {
                        if !self.parts.setups.all().contains_key(&name) {
                            ask = Some(name);
                        }
                        items.push(request);
                    } else if let Some(item) = self.find_thing(&thing) {
                        items.push(format!("open {}", item.name));
                    } else {
                        missing.push(thing);
                    }
                }
            }
        }
        if items.is_empty() {
            return Reply::sorry(t!(
                "engine.i_cant_find_on_this_computer",
                missing = missing.join(" or ")
            ));
        }
        let there = self.at_sign_in();
        let mut back = Back::default();
        for text in &items {
            let old = there.iter().find(|t| t.text.eq_ignore_ascii_case(text));
            let kept = match old {
                // Said again, it is about when.
                Some(old) => {
                    back.rows.push(old.clone());
                    let mut new = old.clone();
                    new.repeat = Some(when.clone());
                    self.parts.todos.keep(&new)
                }
                None => {
                    let mut new = Todo::new(Kind::Do, text);
                    new.repeat = Some(when.clone());
                    self.parts.todos.add(new).map(|new| {
                        session.just_planned = Some(new.id);
                        back.added.push(new.id);
                    })
                }
            };
            if let Err(e) = kept {
                return Reply::sorry(t!("schedule.i_couldnt_write_that_down", e = e));
            }
        }
        let names: Vec<String> = items
            .iter()
            .map(|text| text.strip_prefix("open ").unwrap_or(text).to_string())
            .collect();
        let opens = items.iter().all(|text| text.starts_with("open "));
        let mut says = match opens {
            true => t!(
                "at_sign_in.ill_open",
                when = in_words,
                what = together(&names)
            ),
            false => t!(
                "schedule.ill_do_that",
                in_words = in_words,
                request = names.join(", ")
            ),
        };
        if !missing.is_empty() {
            let missing = missing.join(" or ");
            says += &t!("engine.i_cant_find_on_this_computer_2", missing = missing);
        }
        let mut reply = self.with_a_way_back(&says, t!("schedule.the_plans"), &back);
        if let Some(name) = ask {
            reply.text += " ";
            reply.text += &t!("engine.i_dont_know_what_you_need", name = name);
            reply.asks = true;
            session.pending = Some(super::engine::Pending::Setup(name));
            return reply;
        }
        reply.choice(t!("at_sign_in.what_starts"), "what starts by itself?")
    }

    /// Once for each sign-in, and never for a restart of this program alone.
    pub fn greet_a_sign_in(&mut self) {
        self.look_for_the_late_ones();
        if self.signed_in {
            return;
        }
        // The desktop gets a moment to be there.
        let looked = self.look_up(
            "s=$(systemctl --user show graphical-session.target \
             -p ActiveEnterTimestampMonotonic --value) && \
             n=$(cut -d. -f1 /proc/uptime) && [ \"${s:-0}\" -gt 0 ] && \
             [ $((n - s / 1000000)) -ge 8 ] && \
             echo \"$(cat /proc/sys/kernel/random/boot_id) $s\"",
        );
        let this = looked.stdout.trim().to_string();
        if !looked.success() || this.is_empty() {
            return;
        }
        self.signed_in = true;
        match self.parts.todos.mark("sign_in", &this) {
            // The first time ever is the middle of someone's day.
            Ok(Some(before)) if before != this => {
                self.opens_next = self.planned_for(Local::now());
            }
            Ok(_) => {}
            Err(e) => self.log("WARN", &format!("this sign-in isn't noted: {e}")),
        }
    }

    fn planned_for(&self, now: DateTime<Local>) -> VecDeque<Todo> {
        let fits = |todo: &Todo| todo.repeat.as_ref().is_some_and(|when| when.is_now(now));
        self.at_sign_in().into_iter().filter(fits).collect()
    }

    /// Open what is planned for now, and say what didn't open.
    pub fn start_the_day(&mut self, now: DateTime<Local>) -> usize {
        self.opens_next = self.planned_for(now);
        let mut opened = 0;
        while let Some(ok) = self.open_the_next() {
            opened += usize::from(ok);
        }
        opened
    }

    /// One of what is planned for this sign-in. Right after it every app takes
    /// its time, and whoever types something meanwhile shouldn't wait for all
    /// of them. `None` when nothing is left.
    pub fn open_the_next(&mut self) -> Option<bool> {
        let mut opened = false;
        if let Some(todo) = self.opens_next.pop_front() {
            if self.is_open_already(thing_of(&todo)) {
                return Some(false);
            }
            let reply = self.do_alone(&todo.text);
            let ok = reply.ok && !reply.asks;
            // Kept as what happened, and the words only when it went wrong.
            let done = Todo {
                text: t!("at_sign_in.opened", what = capital(thing_of(&todo))),
                ..todo.clone()
            };
            match ok {
                true => {
                    self.note_run(&done, ok, "");
                    opened = true;
                }
                // With everything starting at once it may only be late.
                false => {
                    let why = reply.text.clone();
                    self.late.push((todo.clone(), why, Instant::now()));
                }
            }
            if let Err(e) = self.parts.todos.change(todo, State::Open, &reply.text) {
                self.log("WARN", &format!("what came of a to-do wasn't kept: {e}"));
            }
            return Some(opened);
        }
        None
    }

    /// What wasn't open right after the sign-in gets some time. Then it either
    /// is there, or that is said.
    pub(super) fn look_for_the_late_ones(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(75);
        let all = std::mem::take(&mut self.late);
        let (over, still): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|(.., since)| since.elapsed() > PATIENCE);
        self.late = still;
        let mut failed = Vec::new();
        for (todo, why, _) in over {
            let name = capital(thing_of(&todo));
            if self.is_open_already(thing_of(&todo)) {
                let done = Todo {
                    text: t!("at_sign_in.opened", what = name),
                    ..todo
                };
                self.note_run(&done, true, "");
            } else {
                self.note_run(&todo, false, &why);
                failed.push(name);
            }
        }
        if !failed.is_empty() {
            let says = t!(
                "at_sign_in.didnt_open",
                count = failed.len(),
                what = together(&failed)
            );
            self.notify(&says, false);
        }
    }

    fn is_open_already(&self, thing: &str) -> bool {
        match self.find_thing(thing) {
            Some(Item {
                thing: Thing::App(_),
                name,
            }) => self.windows().iter().any(|window| window.app == name),
            _ => false,
        }
    }

    /// "Stop starting Slack": the rows about it. The desktop's own list is
    /// another matter.
    pub(super) fn drop_from_sign_in(&mut self, name: &str) -> Option<Reply> {
        let said = content_words(name);
        let about = |todo: &Todo| {
            let own = content_words(thing_of(todo));
            !said.is_empty() && said.iter().all(|w| own.iter().any(|o| same(o, w)))
        };
        let rows: Vec<Todo> = self.at_sign_in().into_iter().filter(about).collect();
        (!rows.is_empty()).then(|| self.no_longer_starts(rows))
    }

    pub(super) fn no_longer_starts(&mut self, rows: Vec<Todo>) -> Reply {
        for todo in &rows {
            if let Err(e) = self.parts.todos.change(todo.clone(), State::Dropped, "") {
                return Reply::sorry(t!("schedule.i_couldnt_cancel_it", e = e));
            }
        }
        let names: Vec<String> = rows.iter().map(|t| thing_of(t).to_string()).collect();
        let says = t!(
            "defaults.no_longer_starts_by_itself",
            name = capital(&together(&names))
        );
        let back = Back {
            rows,
            ..Back::default()
        };
        self.with_a_way_back(&says, t!("schedule.the_plans"), &back)
    }

    /// The desktop's own list, without what belongs to the desktop itself:
    /// the name of each program.
    pub(super) fn started_by_the_desktop(&self) -> Vec<String> {
        let looked = self.look_up(&list_of_starts(&self.parts.home));
        let mut names: Vec<String> = Vec::new();
        for name in looked.stdout.lines().map(str::trim) {
            if !name.is_empty() && !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
        names
    }

    pub(super) fn what_starts(&self) -> Reply {
        let mut lines = Vec::new();
        let mut names = Vec::new();
        for todo in self.at_sign_in() {
            let when = todo.repeat.as_ref().map(When::in_words).unwrap_or_default();
            let name = thing_of(&todo).to_string();
            lines.push(t!(
                "schedule.what_and_when",
                what = capital(&name),
                when = when
            ));
            names.push(name);
        }
        for name in self.started_by_the_desktop() {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                lines.push(name.clone());
                names.push(name);
            }
        }
        if names.is_empty() {
            return Reply::say(t!("at_sign_in.nothing_starts"));
        }
        let reply = Reply::say(t!("at_sign_in.these_start", count = names.len()));
        names
            .iter()
            .take(4)
            .fold(reply.details(lines.join("\n")), |reply, name| {
                reply.choice(
                    t!("at_sign_in.stop", name = name),
                    format!("stop {name} from starting by itself"),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_of_a_day_in_many_words() {
        for (text, rest) in [
            (
                "start my work apps when I turn on my PC",
                "start my work apps",
            ),
            (
                "When I sign in, open Slack and Outlook",
                "open Slack and Outlook",
            ),
            ("open slack as soon as i log in on my laptop", "open slack"),
            ("every time my computer starts open my mail", "open my mail"),
            ("Open the news once the PC is started", "Open the news"),
            ("open my mail at startup", "open my mail"),
            ("when i start my computer open slack", "open slack"),
        ] {
            assert_eq!(without_the_clause(text).as_deref(), Some(rest), "{text}");
        }
        for text in [
            "tell me when i get mail",
            "what starts when I sign in?",
            "open it when i say so",
            "start the timer when i open the oven",
            "when is the next login",
        ] {
            assert_eq!(without_the_clause(text), None, "{text}");
        }
    }

    #[test]
    fn a_list_in_any_place() {
        let list = |text: &str| things_to_open(text).unwrap_or_default();
        assert_eq!(
            list("open Slack, Outlook and Excel"),
            ["Slack", "Outlook", "Excel"]
        );
        assert_eq!(list("I want Slack and my mail open"), ["Slack", "mail"]);
        assert_eq!(list("please have slack, excel ready"), ["slack", "excel"]);
        assert_eq!(list("start my work apps"), ["my work apps"]);
        assert_eq!(list("open slack and open outlook"), ["slack", "outlook"]);
        assert_eq!(things_to_open("turn on bluetooth"), None);
        assert_eq!(things_to_open("mute the sound"), None);
    }

    #[test]
    fn asks_about_what_starts() {
        for text in [
            "what starts by itself?",
            "which apps open when i turn on my computer",
            "show my startup apps",
            "what's opening automatically",
            "which programs start by themselves",
        ] {
            assert!(asks_what_starts(text), "{text}");
        }
        for text in [
            "open slack when i log in",
            "why does slack start by itself",
            "what opens pdfs",
            "add slack to the startup apps",
        ] {
            assert!(!asks_what_starts(text), "{text}");
        }
    }
}
