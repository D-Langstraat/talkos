//! What the model may ask our code for before it answers.
//!
//! A small model talks well and knows nothing of this computer, and it guesses
//! at sums. So when it reads what somebody wants, it can say what to look up:
//! what is on this computer, which programs there are for something, where
//! TalkOS keeps things, how the computer is doing, or a sum. Code answers
//! that, and the model answers with it in hand. When a number is still
//! missing it can ask for a sum once more. All of this only looks. What it
//! then advises to do is on a button, and goes through the same checks as if
//! somebody had said it.

use super::brain::{Carries, NoAnswer, Question, Source, Task};
use super::engine::{Assistant, OnProgress, Pending, Session};
use super::front::is_small;
use super::gate::Personal;
use super::reply::{Progress, Reply};
use super::said_at::by_the_clock;
use super::sense;
use super::work::Job;
use crate::core::ai_router::LlmChatMessage;
use crate::core::calc::asked::{self, Ask, Missing};
use crate::core::calc::stats::{Cant, Like};
use crate::core::calc::steps::{self, Worked};
use crate::core::desktop::apps::{App, Found};
use crate::core::paths;
use crate::core::stores;
use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lookup {
    Sum(String),
    /// Something about this computer: "disk space".
    Here(String),
    /// Programs for something, here and to be had: "sqlite viewer".
    Programs(String),
    /// Where TalkOS keeps things.
    Kept,
    Health,
    /// What was worked out for them just before.
    Worked,
}

/// What was asked, and what came out.
pub(super) struct LastWorked {
    ask: Ask,
    worked: Worked,
}

/// How often it may ask for a sum after it saw what was looked up.
const MORE_SUMS: usize = 2;
/// As many programs that could be had are named.
const TO_BE_HAD: usize = 6;
/// With so many that people know, there is no search by words as well.
const ENOUGH_KNOWN: usize = 2;
/// What the button under such an answer says.
pub(super) const SHOW_HOW: &str = "show me how you worked that out";
/// How it asks for a sum.
const SUM: &str = "calc";

/// "programs sqlite viewer; pc disk space".
pub(super) fn read(line: &str) -> Vec<Lookup> {
    let one = |part: &str| {
        let part = part.trim().trim_end_matches('.');
        let (what, rest) = part.split_once(' ').unwrap_or((part, ""));
        let rest = rest.trim().to_string();
        Some(match what.trim_end_matches(':').to_lowercase().as_str() {
            SUM if !rest.is_empty() => Lookup::Sum(rest),
            _ if asked::read(part).is_some_and(|ask| ask.is_ok()) => Lookup::Sum(part.into()),
            "pc" if !rest.is_empty() => Lookup::Here(rest),
            "programs" => Lookup::Programs(rest),
            "kept" => Lookup::Kept,
            "health" => Lookup::Health,
            // Only what it is about: that is how a program is looked for.
            _ if (2..=6).contains(&part.split_whitespace().count()) => {
                Lookup::Programs(part.to_string())
            }
            _ => return None,
        })
    };
    // "calc differ 7 8 | 5 6" is one thing to work out, with two rows.
    let parts = line
        .split(';')
        .flat_map(|part| match part.trim().starts_with(SUM) {
            true => vec![part],
            false => part.split('|').collect(),
        });
    parts.filter_map(one).collect()
}

/// "calc differ 4 8 | 5 9".
pub(super) fn is_worked_out(request: &str) -> bool {
    matches!(read(request).as_slice(), [Lookup::Sum(_), ..])
}

/// "sure 45 of 60", when every number in it is one that they gave.
pub(super) fn of_their_numbers(call: &str, theirs: &str) -> Option<Result<Ask, Missing>> {
    let ask = asked::read(call).or_else(|| asked::held_against(call, theirs))?;
    let ask = ask.map(|ask| ask.as_they_said(theirs));
    let gave = asked::figures(theirs);
    // "More than 7" is 8 and up. That goes for the count, which comes first,
    // and not for what it is held against.
    let next_to = |ask: &Ask, nth: usize, figure: f64| {
        nth == 0
            && matches!(ask, Ask::Odds(..) | Ask::Events(..))
            && (gave.contains(&(figure - 1.0)) || gave.contains(&(figure + 1.0)))
    };
    let is_theirs = |ask: &Ask| {
        let mut rows = ask.rows().into_iter().enumerate();
        rows.all(|(nth, figure)| gave.contains(&figure) || next_to(ask, nth, figure))
    };
    match &ask {
        Ok(fits) if !is_theirs(fits) => None,
        _ => Some(ask),
    }
}

/// A sum, or a day so many days from now. What stands around the figures goes.
fn worked_out(sum: &str) -> Option<String> {
    let low = sum.to_lowercase().replace(',', "");
    if let Some(rest) = low.trim().strip_prefix("today") {
        let rest = rest.trim();
        let (sign, rest) = match rest.split_at_checked(1)? {
            ("+", rest) => (1.0, rest),
            ("-", rest) => (-1.0, rest),
            _ => return None,
        };
        let unit_at = rest.find(|c: char| c.is_alphabetic())?;
        let count = meval::eval_str(rest[..unit_at].trim()).ok()?;
        let days = match rest[unit_at..].trim().trim_end_matches('s') {
            "day" => 1.0,
            "week" => 7.0,
            "month" => 30.44,
            "year" => 365.25,
            _ => return None,
        };
        let days = (sign * count * days).round() as i64;
        let day = chrono::Local::now().date_naive() + chrono::Duration::try_days(days)?;
        return Some(day.format("%A, %B %-d, %Y").to_string());
    }
    let low = with_percents(&low.replace("percent", "%").replace(" %", "%"));
    let kept: String = low
        .chars()
        .filter(|c| c.is_ascii_digit() || " .+-*/^()".contains(*c))
        .collect();
    let value = meval::eval_str(kept.trim())
        .ok()
        .filter(|v| v.is_finite())?;
    Some(short(value))
}

/// "How much is that together: 14.20, 8.75 and 31". The sum has every number
/// that they gave and none besides, and they ask for nothing but what it comes
/// to. Nobody has to put that into words.
fn is_only_that_sum(text: &str, sum: &str) -> bool {
    let sorted = |text: &str| {
        let mut all = asked::figures(text);
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    };
    let low = text.trim().to_lowercase();
    let first = low.split(' ').next().unwrap_or_default();
    let yes_or_no = [
        "is", "are", "can", "will", "do", "does", "did", "should", "would", "could", "have", "am",
    ];
    let wants_words = yes_or_no.contains(&first)
        || [" can i ", " enough", " why", " should ", " afford", " if "]
            .iter()
            .any(|word| low.contains(word))
        || super::front::asks_for_advice(text);
    let theirs = sorted(text);
    theirs.len() > 1 && theirs == sorted(sum) && !wants_words
}

/// The average was asked for, and only the first half of it was written:
/// "10 + 12 + 100".
fn as_an_average(sum: &str, ask: &str) -> Option<String> {
    let low = ask.to_lowercase();
    let mut words = low.split(|c: char| !c.is_alphanumeric());
    if !words.any(|word| ["average", "avg", "mean"].contains(&word)) {
        return None;
    }
    let bare = sum.trim().trim_start_matches('(').trim_end_matches(')');
    let figures: Vec<String> = bare.split('+').map(|f| f.trim().to_string()).collect();
    let all = figures.iter().all(|f| f.parse::<f64>().is_ok());
    (all && figures.len() > 1).then(|| super::understand::average_of(&figures))
}

/// "80 + 15%" is 15 percent of the 80 more, and "120 - 15% - 5%" takes the 5
/// from what is left by then.
fn with_percents(sum: &str) -> String {
    let mut sum = sum.to_string();
    let mut from = 0;
    while let Some(at) = sum[from..].find('%').map(|at| at + from) {
        let figure = sum[..at].rfind(|c: char| !c.is_ascii_digit() && c != '.' && c != ' ');
        let sign = figure.filter(|sign| matches!(sum.as_bytes()[*sign], b'+' | b'-'));
        let Some(sign) = sign else {
            from = at + 1;
            continue;
        };
        // Inside of brackets it is about what is in them.
        let mut open = Vec::new();
        for (at, c) in sum[..sign].char_indices() {
            match c {
                '(' => open.push(at + 1),
                ')' => drop(open.pop()),
                _ => {}
            }
        }
        let start = open.pop().unwrap_or(0);
        let (first, percent) = (sum[start..sign].trim(), sum[sign + 1..at].trim());
        if first.is_empty() || percent.is_empty() {
            from = at + 1;
            continue;
        }
        let done = format!("(({first}) * (1 {} {percent} / 100))", &sum[sign..=sign]);
        let done = [&sum[..start], &done].concat();
        from = done.len();
        sum = done + &sum[at + 1..];
    }
    // "15% of 80".
    sum.replace("% of ", "/100*").replace('%', "/100")
}

/// Two places are enough, and none when it is whole.
fn short(value: f64) -> String {
    let text = match value.abs() < 0.01 && value != 0.0 {
        true => format!("{value:.6}"),
        false => format!("{value:.2}"),
    };
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The figures in a text: "1,240.50" and "7".
fn figures(text: &str) -> Vec<f64> {
    let mut all = Vec::new();
    let mut one = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_digit() || matches!(c, '.' | ',') && !one.is_empty() {
            one.push(c);
        } else if !one.is_empty() {
            let plain = one.trim_end_matches(['.', ',']).replace(',', "");
            all.extend(plain.parse::<f64>());
            one.clear();
        }
    }
    all
}

/// The commands in an answer, and the words around them.
fn commands_and_words(answer: &str) -> (String, String) {
    let (mut commands, mut words) = (String::new(), String::new());
    for (nth, part) in answer.split('`').enumerate() {
        // Three marks in a row leave two empty parts, so it stays in step.
        let one = if nth % 2 == 1 {
            &mut commands
        } else {
            &mut words
        };
        one.push_str(part);
        one.push(' ');
    }
    (commands, words)
}

/// Figures in an answer that nobody worked out or read: those come from the
/// model's own head. Small whole ones count things, and are fine, but not
/// where something was worked out. In a command a size has to be picked, and
/// then it may be said too.
fn made_up(answer: &str, known: &str, worked_out: bool) -> Vec<f64> {
    let (commands, answer) = commands_and_words(answer);
    let known = [figures(known), figures(&commands)].concat();
    // "About 7" is what "7.14" is, and "665.6" is no "672".
    let close = |said: f64, is: f64| {
        let places = [1.0, 10.0, 100.0];
        let as_it_is_said = places.iter().find(|p| (said * **p).fract().abs() < 1e-6);
        (said - is).abs() <= 0.5 / as_it_is_said.unwrap_or(&100.0) + 1e-6
    };
    let mut all = figures(&answer);
    all.retain(|figure| {
        let most = if worked_out { 1.0 } else { 12.0 };
        let counts = figure.fract() == 0.0 && *figure <= most;
        !counts && !known.iter().any(|k| close(*figure, *k))
    });
    all
}

/// "I can't make one", said first: from a small model that is a guess.
fn gives_up(answer: &str) -> bool {
    let low = answer.to_lowercase().replace('\u{2019}', "'");
    let first = low.split_inclusive(['.', '!', '?', '\n']).next();
    let first = first.unwrap_or_default();
    let ways = [
        "can't",
        "cannot",
        "can not",
        "not possible",
        "isn't possible",
        "impossible",
        "not able to",
        "no way to",
        "doesn't have",
        "don't have",
        "doesn't support",
        "don't support",
    ];
    ways.iter().any(|way| first.contains(way))
}

/// The answer without the sentences that have one of these figures in them.
fn without_figures(answer: &str, wrong: &[f64]) -> String {
    without(answer, &|one| {
        figures(one).iter().any(|figure| wrong.contains(figure))
    })
}

/// "Use k3b, it is already here."
fn says_its_here(said: &str) -> bool {
    let low = said.to_lowercase().replace('\u{2019}', "'");
    ["already", "built-in", "you have", "it is here", "it's here"]
        .iter()
        .any(|says| low.contains(says))
}

/// "Let's check your list: calc 0 / 1" is how it asks for a sum, and no words
/// for anybody. Nor is it theirs to go over a sum that was worked out here.
fn shows_a_sum(said: &str) -> bool {
    let low = said.to_lowercase();
    let asks = low.match_indices("calc").any(|(at, asks)| {
        let sum = low[at + asks.len()..].trim_start_matches([':', ' ', '(', '-', '`', '"']);
        sum.starts_with(|c: char| c.is_ascii_digit())
    });
    let homework = ["check", "verify", "confirm"]
        .iter()
        .any(|w| low.contains(w))
        && ["you can", "you could", "you may", "feel free"]
            .iter()
            .any(|w| low.contains(w))
        && low.contains("calculat");
    asks || homework
}

/// The answer without the sentences that are like this.
fn without(answer: &str, wrong: &dyn Fn(&str) -> bool) -> String {
    let mut kept = String::new();
    let mut from = 0;
    let ends: Vec<usize> = answer
        .match_indices(['.', '!', '?', '\n'])
        .map(|(at, end)| at + end.len())
        // "665.60" goes on behind its dot.
        .filter(|at| answer[*at..].chars().next().is_none_or(char::is_whitespace))
        .chain([answer.len()])
        .collect();
    for end in ends {
        let one = &answer[from..end.max(from)];
        if !wrong(one) {
            kept.push_str(one);
        }
        from = end.max(from);
    }
    kept.trim().to_string()
}

/// Packages that nobody starts: parts, sources and manuals.
fn is_a_program(name: &str) -> bool {
    let parts = [
        "lib", "qml", "gir1.2-", "python3-", "golang-", "node-", "ruby-", "r-cran-", "fonts-",
        "php-",
    ];
    let ends = [
        "-dev",
        "-doc",
        "-data",
        "-common",
        "-dbg",
        "-examples",
        "-l10n",
        "-plugins",
    ];
    !parts.iter().any(|p| name.starts_with(p)) && !ends.iter().any(|e| name.ends_with(e))
}

/// What was looked up, and what could be done with it: "open GIMP", "install
/// krita".
#[derive(Default)]
struct Known {
    facts: Vec<String>,
    here: Vec<String>,
    /// Here as well, and with no window to open.
    in_the_terminal: Vec<String>,
    to_be_had: Vec<String>,
}

/// "Photos" and "photo", "scan" and "scanner".
fn akin(one: &str, other: &str) -> bool {
    let (short, long) = match one.len() < other.len() {
        true => (one, other),
        false => (other, one),
    };
    short == long || short.len() > 3 && long.starts_with(short)
}

/// What many programs call themselves, whatever they are for.
const ANY_PROGRAM: &[&str] = &[
    "editor", "viewer", "reader", "player", "manager", "maker", "creator", "recorder", "program",
    "software", "app", "tool", "file", "files",
];

/// "The ebook reader", and not "the window".
pub(super) fn is_a_kind_of_program(wanted: &str) -> bool {
    let low = wanted.to_lowercase();
    let last = low
        .split(|c: char| !c.is_alphanumeric())
        .rfind(|w| !w.is_empty());
    last.is_some_and(|last| ANY_PROGRAM.contains(&last) && !last.starts_with("file"))
}

/// Whether a program says of itself that it is for this.
fn is_for(app: &App, words: &[String]) -> bool {
    let says = [&app.name, &app.generic_name].into_iter();
    let says = says.chain(&app.keywords).chain(&app.categories);
    says.flat_map(|says| says.split(|c: char| !c.is_alphanumeric()))
        .map(str::to_lowercase)
        .any(|says| words.iter().any(|word| akin(word, &says)))
}

/// Whether a text has this name in it, by itself.
fn names(text: &str, name: &str) -> bool {
    let (text, name) = (text.to_lowercase(), name.to_lowercase());
    let part = |c: char| c.is_alphanumeric() || c == '-';
    text.match_indices(&name)
        .any(|(at, _)| !text[..at].ends_with(part) && !text[at + name.len()..].starts_with(part))
}

/// The names in "gimp, KeePassXC and `krita`", as Ubuntu writes them.
fn package_names(line: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in line.split([',', '\n', ';']) {
        let name = name.trim().trim_matches(['`', '*', '.', '"', '-', ' ']);
        let name = name.to_lowercase();
        let may_be = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '.');
        let fits = name.starts_with(|c: char| c.is_ascii_alphanumeric());
        if fits && name.chars().all(may_be) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

impl Assistant {
    /// What people use for this, best first, with what Ubuntu says about each.
    /// The model knows those better than any search by words, and it also
    /// makes some up, so only what Ubuntu really has is left.
    fn well_known_for(&mut self, ask: &str) -> Vec<String> {
        let question = Question {
            task: Task::Chat,
            messages: vec![
                LlmChatMessage::new("system", t!("lookups.well_known")),
                LlmChatMessage::new("user", t!("lookups.well_known_for", text = ask)),
            ],
            max_tokens: Some(60),
            one_line: true,
            ..Question::with(Carries::OnlyTheirWords)
        };
        let Ok(said) = self.brain.ask_once(&question, false, &mut |_| {}) else {
            return Vec::new();
        };
        let names = package_names(&said.text);
        if names.is_empty() {
            return Vec::new();
        }
        let any_of = names.join("|").replace('.', "\\.").replace('+', "\\+");
        let there = self.look_up(&format!("apt-cache search --names-only '^({any_of})$'"));
        let says = |name: &String| {
            let mut lines = there.stdout.lines();
            lines.find(|line| line.split(' ').next() == Some(name))
        };
        names.iter().filter_map(says).map(str::to_string).collect()
    }

    /// Which of these packages are here already.
    fn already_installed(&self, packages: &[String]) -> Vec<String> {
        if packages.is_empty() {
            return Vec::new();
        }
        let out = self.look_up(&format!(
            "dpkg-query -W -f '${{Package}} ${{db:Status-Status}}\\n' {} 2>/dev/null",
            packages.join(" ")
        ));
        let lines = out.stdout.lines();
        lines
            .filter_map(|line| line.strip_suffix(" installed"))
            .map(str::to_string)
            .collect()
    }

    /// Programs for something: those here that are made for it, and what
    /// Ubuntu has.
    fn programs_for(&mut self, words: &str, ask: &str, known: &mut Known) -> String {
        let well_known = self.well_known_for(ask);
        let words: Vec<String> = words
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|word| word.len() > 1 && !is_small(word) && !sense::is_filler(word))
            // "Ebooks" are read by an ebook reader.
            .map(|word| match word.strip_suffix('s') {
                Some(one) if one.len() > 3 && !one.ends_with('s') => one.to_string(),
                _ => word,
            })
            .collect();
        let mut apps = (self.parts.apps)();
        // The others would only be taken for it.
        // "Editor" alone doesn't make it one for photos.
        let telling: Vec<String> = words
            .iter()
            .filter(|word| !ANY_PROGRAM.contains(&word.as_str()))
            .cloned()
            .collect();
        let telling = if telling.is_empty() { &words } else { &telling };
        let is_known = |app: &App| {
            let name = app.name.to_lowercase().replace(' ', "-");
            let place = well_known
                .iter()
                .position(|line| line.split(' ').next() == Some(&name));
            place.unwrap_or(usize::MAX)
        };
        apps.retain(|app| is_for(app, telling) || is_known(app) < usize::MAX);
        apps.sort_by_key(is_known);
        known.here.extend(apps.iter().map(|app| app.name.clone()));
        let mut here: Vec<String> = apps
            .iter()
            .map(
                |app| match app.generic_name.is_empty() || app.generic_name == app.name {
                    true => app.name.clone(),
                    false => format!("{} ({})", app.name, app.generic_name),
                },
            )
            .collect();
        let mut twice = std::collections::HashSet::new();
        here.retain(|name| twice.insert(name.clone()));
        if here.is_empty() {
            here.push(t!("lookups.none_here").to_string());
        }
        let mut found = well_known;
        // All of the words first, and then with one of them left out.
        let mut tries = vec![words.clone()];
        if words.len() > 1 {
            tries.extend((0..words.len()).rev().map(|out| {
                let mut fewer = words.clone();
                fewer.remove(out);
                fewer
            }));
        }
        for words in tries {
            if found.len() >= ENOUGH_KNOWN || words.is_empty() {
                break;
            }
            let out = self.look_up(&format!("apt-cache search {}", words.join(" ")));
            let mut lines: Vec<&str> = out
                .stdout
                .lines()
                .filter(|line| is_a_program(line.split(' ').next().unwrap_or_default()))
                .collect();
            // What has a word in its name is more about it than what only
            // mentions it.
            lines.sort_by_key(|line| {
                let name = line.split(' ').next().unwrap_or_default();
                let named = words.iter().any(|word| name.contains(word.as_str()));
                // "Audio editor" comes before "audio tag editor".
                let as_one = line.to_lowercase().contains(&words.join(" "));
                (!as_one, !named, line.len())
            });
            for line in lines {
                if found.len() < TO_BE_HAD && !found.iter().any(|f| f == line) {
                    found.push(line.to_string());
                }
            }
        }
        let packages = found.iter().filter_map(|line| line.split(' ').next());
        let is_here = |name: &&str| {
            let mut all = known.here.iter();
            all.any(|here| here.to_lowercase().replace(' ', "-") == *name)
        };
        let packages = packages.filter(|name| !is_here(name));
        let mut packages = packages.map(str::to_string).collect::<Vec<_>>();
        // What came with the system, or runs in a terminal, has no window to
        // open and is not to be had again.
        let installed = self.already_installed(&packages);
        packages.retain(|name| !installed.contains(name));
        here.retain(|one| installed.is_empty() || one != t!("lookups.none_here"));
        here.extend(installed.iter().cloned());
        known.in_the_terminal.extend(installed);
        found.retain(|line| {
            packages
                .iter()
                .any(|name| line.split(' ').next() == Some(name))
        });
        known.to_be_had.extend(packages);
        let to_be_had = match found.is_empty() {
            true => t!("lookups.nothing_to_be_had").to_string(),
            false => found.join("\n"),
        };
        t!(
            "lookups.programs",
            here = here.join(", "),
            to_be_had = to_be_had
        )
    }

    fn look_one_up(
        &mut self,
        session: &mut Session,
        lookup: &Lookup,
        ask: &str,
        known: &mut Known,
    ) -> Option<()> {
        let fact = match lookup {
            Lookup::Sum(sum) => {
                let sum = as_an_average(sum, ask).unwrap_or_else(|| sum.clone());
                format!("{sum} = {}", worked_out(&sum)?)
            }
            Lookup::Here(what) => {
                let found = self.known_here(&format!("{what} {ask}"), None);
                let found: Vec<String> = found.into_iter().map(|(_, says)| says).collect();
                (!found.is_empty()).then(|| found.join("\n"))?
            }
            Lookup::Programs(words) if words.is_empty() => self.programs_for(ask, ask, known),
            Lookup::Programs(words) => self.programs_for(words, ask, known),
            Lookup::Worked => {
                let last = self.last_worked.as_ref()?;
                let ways = steps::other_ways(&last.ask, self.counts_like());
                let others = match ways.is_empty() {
                    true => t!("calc.others_agree").to_string(),
                    false => t!("calc.others_differ", ways = ways.join("\n")),
                };
                let (says, short) = (&last.worked.says, &last.worked.short);
                t!(
                    "calc.worked_out",
                    says = says,
                    short = short,
                    others = others
                )
            }
            Lookup::Kept => {
                let place = paths::friendly(&paths::data_dir());
                let kept = stores::list().join("\n");
                t!("lookups.kept", place = place, kept = kept)
            }
            Lookup::Health => {
                self.settled = true;
                let how = self.answer(session, "how is my computer doing", &mut |_| {});
                self.settled = false;
                session.pending = None;
                how.text
            }
        };
        known.facts.push(fact);
        Some(())
    }

    /// What their numbers say, in a sentence of ours. No model writes a figure
    /// here, and how it came about is one press away.
    pub(super) fn worked_out_for(
        &mut self,
        session: &mut Session,
        ask: Result<Ask, Missing>,
    ) -> Reply {
        let ask = match ask {
            Ok(ask) => ask,
            Err(missing) => {
                let _ = session;
                return Reply::say(match missing {
                    Missing::Numbers => t!("calc.missing_numbers"),
                    Missing::Other => t!("calc.missing_other"),
                    Missing::Spread => t!("calc.missing_spread"),
                    Missing::HowMany => t!("calc.missing_how_many"),
                    Missing::Average => t!("calc.missing_average"),
                    Missing::Chance => t!("calc.missing_chance"),
                    Missing::HowFarOff => t!("calc.missing_how_far_off"),
                });
            }
        };
        let like = self.counts_like();
        match steps::work(&ask, like) {
            Ok(worked) => {
                let says = worked.says.clone();
                self.last_worked = Some(LastWorked { ask, worked });
                Reply::say(says).choice(t!("calc.show_how"), SHOW_HOW)
            }
            Err(cant) => Reply::say(match cant {
                Cant::TooFew(needed) => t!("calc.too_few", count = needed),
                Cant::NoSpread => t!("calc.no_spread").to_string(),
                Cant::NotPaired => t!("calc.not_paired").to_string(),
                Cant::OutOfRange => t!("calc.out_of_range").to_string(),
            }),
        }
    }

    fn counts_like(&self) -> Like {
        match self.settings.paco.counts_like_excel {
            true => Like::Excel,
            false => Like::Book,
        }
    }

    /// Whether the talk goes on from numbers that were worked out: "why does
    /// Excel say something else", "is that a lot?"
    pub(super) fn goes_on_from_numbers(&self, text: &str) -> bool {
        let last = self.last_worked.as_ref();
        let before = last
            .map(|_| self.what_came_before(text))
            .unwrap_or_default();
        last.is_some_and(|last| before.contains(&last.worked.says))
    }

    /// Whether this only works out once more what was worked out last, for
    /// someone who asks about that. Two groups may have changed places.
    fn is_the_last_again(&self, ask: &Ask, text: &str) -> bool {
        let last = self.last_worked.as_ref();
        let Some(last) = last.filter(|_| self.goes_on_from_numbers(text)) else {
            return false;
        };
        let theirs = figures(text);
        let in_order = |ask: &Ask| {
            let mut all = ask.rows();
            all.sort_by(f64::total_cmp);
            all
        };
        let (rows, before) = (in_order(ask), in_order(&last.ask));
        let kind = std::mem::discriminant::<Ask>;
        let same = kind(ask) == kind(&last.ask) && rows == before && ask.side() == last.ask.side();
        // They give all the numbers again: then they want it again.
        let again = theirs.len() < 3;
        // "Mine says 0.03" of eggs that weigh 58: nobody claims that weight.
        let far_off = match (ask, before.first(), before.last()) {
            (Ask::Against(_, claimed, _), Some(low), Some(high)) => {
                let wide = high - low;
                theirs.contains(claimed) && (*claimed < low - wide || *claimed > high + wide)
            }
            _ => false,
        };
        again && (same || far_off)
    }

    /// "My spreadsheet gets 2.37": the one other way of counting that comes to
    /// what they name.
    fn counted_as_they_did(&self, text: &str) -> Option<String> {
        let last = self.last_worked.as_ref()?;
        // As many places as they said. A number without any fits by chance.
        let theirs = text.split(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ','));
        let theirs = theirs.filter_map(|one| {
            let one = one.trim_end_matches(['.', ',']);
            let places = one.rsplit_once('.')?.1.len();
            Some((one.replace(',', "").parse::<f64>().ok()?, places))
        });
        let theirs: Vec<(f64, usize)> = theirs.collect();
        let near = |is: f64| {
            let same = |(one, places): &(f64, usize)| {
                (is - one).abs() <= 0.500_001 * 10f64.powi(-(*places as i32))
            };
            theirs.iter().any(same)
        };
        // What came out here is no other way.
        let ours = [last.worked.says.as_str(), "\n", &last.worked.short].concat();
        if figures(&ours).into_iter().any(near) {
            return None;
        }
        let ways = steps::other_ways(&last.ask, self.counts_like());
        let mut fit = ways
            .into_iter()
            .filter(|way| figures(way).into_iter().any(near));
        fit.next().filter(|_| fit.next().is_none())
    }

    /// "Show me how": each step by itself, with room between them.
    pub(super) fn how_it_was_worked_out(&self, text: &str) -> Option<Reply> {
        let last = self.last_worked.as_ref()?;
        let asks = text.trim().trim_end_matches(['?', '.', '!']).to_lowercase();
        let known = [
            SHOW_HOW,
            "show me how",
            "show how",
            "show the steps",
            "show me the steps",
            "show your work",
            "show me your work",
            "how did you work that out",
            "how did you get that",
            "how did you calculate that",
        ];
        if !known.contains(&asks.as_str()) {
            return None;
        }
        Some(Reply::say(last.worked.steps.join("\n\n")))
    }

    /// An answer with what was looked up for it. `None` when nothing came of
    /// that, and the talk goes on without.
    pub(super) fn with_what_was_looked_up(
        &mut self,
        session: &mut Session,
        text: &str,
        lookups: &[Lookup],
        helping: bool,
        progress: OnProgress,
    ) -> Option<Reply> {
        let calls = lookups.iter().map(|lookup| match lookup {
            Lookup::Sum(call) => Some(call),
            _ => None,
        });
        if let Some(calls) = calls.collect::<Option<Vec<_>>>() {
            let theirs = [&self.what_came_before(text), text].join("\n");
            let asks = calls
                .into_iter()
                .filter_map(|c| of_their_numbers(c, &theirs));
            // How sure an average is says the average as well.
            let says_most = |ask: &Result<Ask, Missing>| match ask {
                Ok(Ask::Describe(..)) => 1,
                Ok(_) => 2,
                Err(_) => 0,
            };
            if let Some(ask) = asks.rev().max_by_key(says_most) {
                // "Mine says 0.03, how come" is about the answer before.
                if ask
                    .as_ref()
                    .is_ok_and(|ask| self.is_the_last_again(ask, text))
                {
                    let again = &[Lookup::Worked];
                    return self.with_what_was_looked_up(session, text, again, helping, progress);
                }
                return Some(self.worked_out_for(session, ask));
            }
            if let [Lookup::Sum(sum)] = lookups {
                if is_only_that_sum(text, sum) {
                    // "Whats the average", and only the first half of it is there.
                    let sum = as_an_average(sum, text).unwrap_or_else(|| sum.clone());
                    if let Some(is) = worked_out(&sum).filter(|_| !sum.contains("today")) {
                        let is = self.calculate(&is);
                        let says = [&sum, " = ", &is.text].concat();
                        return Some(Reply { text: says, ..is });
                    }
                }
            }
        }
        progress(Progress::Doing(t!("lookups.looking").into()));
        if let [Lookup::Worked] = lookups {
            if let Some(way) = self.counted_as_they_did(text) {
                return Some(Reply::say(t!("calc.theirs_is_this", way = way)));
            }
        }
        let for_a_program = lookups.iter().any(|l| matches!(l, Lookup::Programs(_)));
        let mut looked_up = Known::default();
        for lookup in lookups {
            self.look_one_up(session, lookup, text, &mut looked_up);
        }
        // They name the program themselves, so it is about how to use it, or
        // which of two. That is a talk, and no search for programs.
        let mut found = looked_up.here.iter().chain(&looked_up.to_be_had);
        if for_a_program && found.any(|name| names(text, name)) {
            return None;
        }
        if looked_up.facts.is_empty() {
            return None;
        }
        // Whoever chose the cloud gets its answer to this as well, with only
        // what was looked up for it.
        let there = self.brain.thinks_there();
        let before = match there {
            true => self.what_came_before_out_there(text),
            false => self.what_came_before(text),
        };
        let now = chrono::Local::now();
        let now = now
            .format(&by_the_clock("%A, %B %-d, %Y, %-I:%M %p"))
            .to_string();
        let mut told_off = false;
        let mut sums = 0;
        loop {
            let known = looked_up.facts.join("\n\n");
            let mut ask = t!(
                "lookups.ask",
                now = now,
                facts = known,
                before = before,
                text = text
            );
            if told_off {
                ask.push_str(t!("lookups.not_from_your_head"));
            }
            let system = match helping {
                true => [t!("lookups.how_to_answer"), t!("lookups.and_help")].concat(),
                false => t!("lookups.how_to_answer").to_string(),
            };
            let question = Question {
                task: Task::Chat,
                messages: vec![
                    LlmChatMessage::new("system", system),
                    LlmChatMessage::new("user", ask),
                ],
                max_tokens: (!there).then_some(200),
                ..Question::with(match there {
                    true => Carries::Theirs(vec![Personal(t!("goes_along.looked_up").into())]),
                    false => Carries::StaysHere("what is on this computer"),
                })
            };
            let answer = match self.brain.ask_once(&question, false, &mut |_| {}) {
                Ok(answer) => answer,
                Err(NoAnswer::NeedsConsent(items)) => {
                    return Some(self.ask_to_send(session, question, items));
                }
                Err(NoAnswer::Unavailable(_)) => return None,
            };
            let said = answer.text.trim();
            // It wants one more number.
            let wants = said
                .lines()
                .next()
                .map(read)
                .and_then(|all| all.into_iter().find(|l| matches!(l, Lookup::Sum(_))));
            if let Some(wants) = wants.filter(|_| sums < MORE_SUMS) {
                sums += 1;
                let sum = self.look_one_up(session, &wants, text, &mut looked_up);
                if sum.is_none() {
                    looked_up.facts.push(t!("lookups.no_sum").to_string());
                }
                continue;
            }
            let mut sums = looked_up.facts.iter().filter(|fact| fact.contains(" = "));
            let sum = sums.next_back().cloned();
            // "8 cups" at eight o'clock is no figure that was looked up.
            let clock = if sum.is_some() { "" } else { &now };
            let known = format!("{clock}\n{known}\n{before}\n{text}");
            let from_its_head = made_up(said, &known, sum.is_some());
            if !from_its_head.is_empty() {
                self.log("WARN", &format!("figures of its own: {from_its_head:?}"));
                if !told_off {
                    told_off = true;
                    continue;
                }
            }
            // A second time, and nobody gets to see them. What the calculator
            // says is what there is then.
            let clean = without_figures(said, &from_its_head);
            let has_it = |sum: &String| {
                let is = figures(sum.rsplit(" = ").next().unwrap_or_default());
                is.iter()
                    .any(|is| made_up(&short(*is), &clean, true).is_empty())
            };
            let clean = match sum {
                Some(sum) if !from_its_head.is_empty() && !has_it(&sum) => sum,
                _ if clean.is_empty() => return None,
                _ => clean,
            };
            let said = clean.as_str();
            // "You already have it", and it isn't here, or nobody found one of
            // that name. The model says the same again when it is told, so what
            // is known here is said in place of that.
            let mut is_here = looked_up.here.iter().chain(&looked_up.in_the_terminal);
            let named = is_here.any(|name| names(said, name));
            let not_here = looked_up.to_be_had.iter().find(|name| names(said, name));
            let not_here = not_here.or(looked_up.to_be_had.first());
            let righted = not_here
                .filter(|_| for_a_program && !named && says_its_here(said))
                .map(|name| {
                    let rest = without(said, &says_its_here);
                    let isnt = t!("lookups.isnt_here", name = name);
                    // First, or it would stand behind "do:" and be no word of his.
                    [&isnt, rest.trim()].join(" ").trim().to_string()
                });
            let said = righted.as_deref().unwrap_or(said);
            // "Yes, you can do that", and not with what: then the one that people
            // know best is named. To ask the model again takes as long as the
            // whole answer did.
            let first = looked_up.here.first().or(looked_up.to_be_had.first());
            let with_it = match first {
                Some(name)
                    if for_a_program
                        && !gives_up(said)
                        && !self.says_with_what(said, &looked_up) =>
                {
                    let at = said.find("do: ").unwrap_or(said.len());
                    let (words, orders) = said.split_at(at);
                    let try_this = t!("lookups.try_this", name = name);
                    [words.trim_end(), " ", &try_this, "\n", orders].concat()
                }
                _ => said.to_string(),
            };
            let mut told =
                self.with_its_buttons(&with_it, &looked_up, answer.source, answer.took_ms);
            // About numbers of theirs: what others come to stands under it, as
            // it was worked out, and there is nothing to open.
            if let ([Lookup::Worked], Some(last)) = (lookups, &self.last_worked) {
                told.choices.clear();
                let ways = steps::other_ways(&last.ask, self.counts_like());
                let names_one = !figures(text).is_empty() && !ways.is_empty();
                told.details = names_one.then(|| ways.join("\n"));
            }
            if for_a_program && told.choices.is_empty() && self.gives_work(text) {
                if gives_up(&told.text) {
                    self.log("WARN", &format!("not sure of it, not said: {}", told.text));
                    return Some(self.offer_to_work_on(session, text, None));
                }
                // It is done with commands, and those I can type.
                return Some(self.offer_to_work_on(session, text, Some(told)));
            }
            return Some(told);
        }
    }

    /// Whether an answer names something to do it with: a program that was
    /// found for it, or a command.
    fn says_with_what(&self, said: &str, looked_up: &Known) -> bool {
        let here = looked_up.here.iter().chain(&looked_up.in_the_terminal);
        let mut found = here.chain(&looked_up.to_be_had);
        said.contains('`') || said.contains(" command ") || found.any(|name| names(said, name))
    }

    /// No program that was found does it, and that is all the model knows. A
    /// command may, and those are tried out and not remembered.
    pub(super) fn offer_to_work_on(
        &mut self,
        session: &mut Session,
        text: &str,
        told: Option<Reply>,
    ) -> Reply {
        session.pending = Some(Pending::Job(Box::new(Job::new(text))));
        let Some(told) = told else {
            return Reply::ask(t!("lookups.may_work_it_out"), "yes");
        };
        let offer = [&told.text, "\n", t!("lookups.shall_i_do_it")].concat();
        let ask = Reply::ask(offer, "yes");
        Reply {
            text: ask.text,
            asks: true,
            choices: ask.choices,
            ..told
        }
    }

    /// "do: install gimp" at the end is a button, when it is something that
    /// can be done here.
    fn with_its_buttons(
        &self,
        said: &str,
        looked_up: &Known,
        source: Source,
        took_ms: u64,
    ) -> Reply {
        // At the end of a line it is a line of its own.
        let said = said.replace(" do: ", "\ndo: ");
        let mut words = Vec::new();
        let mut orders: Vec<String> = Vec::new();
        for line in said.lines() {
            let low = line.trim_start_matches(['-', '*', ' ', '>']);
            match low.strip_prefix("do:").or_else(|| low.strip_prefix("Do:")) {
                Some(order) => {
                    let order = order.replace(['"', '`', '(', ')'], "");
                    let order = order.trim().trim_end_matches('.').to_string();
                    if self.knows(&order) && !orders.contains(&order) && orders.len() < 3 {
                        orders.push(order);
                    }
                }
                None if low.to_lowercase().starts_with(SUM) => {}
                None if shows_a_sum(low) => words.push(without(line, &shows_a_sum)),
                None => words.push(line.to_string()),
            }
        }
        // "Try:", and what stood under it is a button now.
        words.retain(|line| orders.is_empty() || !line.trim_end().ends_with(':'));
        // What is recommended can be done, whether it says so or not.
        let here = looked_up.here.iter().map(|name| ("open", name));
        let had = looked_up.to_be_had.iter().map(|name| ("install", name));
        let said = words.join("\n");
        // A program that the answer says nothing about is no advice, when it
        // talks of another one.
        let mut all = looked_up.here.iter().chain(&looked_up.to_be_had);
        let says_which = all.find(|name| names(&said, name));
        orders.retain(|order| {
            let low = order.to_lowercase();
            let name = ["open ", "install "]
                .iter()
                .find_map(|deed| low.strip_prefix(deed));
            let listed = |name: &str| {
                let mut all = looked_up.here.iter().chain(&looked_up.to_be_had);
                all.any(|own| own.eq_ignore_ascii_case(name))
            };
            let installs = low.starts_with("install ");
            let program = |name: &&str| {
                installs || listed(name) || matches!(self.app_called(name), Found::One(_))
            };
            // "The SQLite browser" is sqlitebrowser.
            let bare = |text: &str| -> String {
                let kept = text.chars().filter(|c| c.is_alphanumeric());
                kept.collect::<String>().to_lowercase()
            };
            let named = |name: &str| names(&said, name) || bare(&said).contains(&bare(name));
            // One that isn't here can't be opened.
            let not_here = low.starts_with("open ")
                && name.is_some_and(|name| looked_up.to_be_had.iter().any(|had| had == name));
            let only_the_button = says_which.is_none() && !gives_up(&said);
            let has_it = installs
                && name.is_some_and(|name| looked_up.in_the_terminal.iter().any(|has| has == name));
            !not_here && !has_it && (only_the_button || name.filter(program).is_none_or(named))
        });
        for (deed, name) in here.chain(had) {
            let order = [deed, name.as_str()].join(" ");
            let there = orders.iter().any(|o| o.eq_ignore_ascii_case(&order));
            if !there && orders.len() < 2 && names(&said, name) && self.knows(&order) {
                orders.push(order);
            }
        }
        let mut reply = Reply {
            source,
            took_ms,
            ..Reply::say(words.join("\n").trim())
        };
        reply.anyones = false;
        for order in orders {
            let mut label = order.clone();
            if let Some(first) = label.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            reply = reply.choice(label, order);
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_here_is_not_said_to_be_here() {
        let said = "To burn a CD, use k3b since it is already here. Put a blank one in first.";
        assert_eq!(without(said, &says_its_here), "Put a blank one in first.");
        let whole = |sum: &str, ask: &str| as_an_average(sum, ask);
        assert_eq!(
            whole("3 + 8 + 22", "my scores were 3 8 and 22, whats the mean").as_deref(),
            Some("(3+8+22)/3")
        );
        assert_eq!(whole("(3 + 8) / 2", "average of 3 and 8"), None);
        assert_eq!(whole("3 + 8", "what is 3 and 8 together"), None);
        assert!(is_only_that_sum(
            "how much is that together: 14.20 8.75 and 31",
            "14.20 + 8.75 + 31"
        ));
        assert!(is_only_that_sum(
            "my rent is 640 and goes up 4 percent, what is it then",
            "640 + 4%"
        ));
        for (text, sum) in [
            ("can i pay 640 and 200 from 900", "900 - 640 - 200"),
            ("i have 900. are 640 and 200 enough", "900 - 640 - 200"),
            ("what is 640 plus the 200", "640 + 200 + 4"),
        ] {
            assert!(!is_only_that_sum(text, sum), "{text}");
        }
        assert!(shows_a_sum("Let's check that: calc 0 / 1"));
        let said = "That's 11 on average. You can check this with calc (3 + 8 + 22) / 3.";
        assert_eq!(without(said, &shows_a_sum), "That's 11 on average.");
        let said = "That's 11. You can verify it with a calculator.";
        assert_eq!(without(said, &shows_a_sum), "That's 11.");
        assert!(!shows_a_sum("You can open the calculator with a click"));
        assert!(!shows_a_sum("Calculate 3 times 4 in your head"));
        assert!(!shows_a_sum("LibreOffice calc is good for that"));
    }

    #[test]
    fn what_to_look_up_is_read_from_a_line() {
        assert_eq!(
            read("programs sqlite viewer; pc disk space"),
            [
                Lookup::Programs("sqlite viewer".into()),
                Lookup::Here("disk space".into())
            ]
        );
        assert_eq!(read("calc 12*3"), [Lookup::Sum("12*3".into())]);
        let two_rows = Lookup::Sum("differ 7 8 | 5 6 more".into());
        assert_eq!(
            read("calc differ 7 8 | 5 6 more; health"),
            [two_rows, Lookup::Health]
        );
        assert_eq!(
            read("photo editor"),
            [Lookup::Programs("photo editor".into())]
        );
        assert!(read("hm").is_empty());
        assert!(read("").is_empty());
    }

    #[test]
    fn package_names_are_read_from_a_line() {
        let line = "gimp, KeePassXC, `krita`, g++, $(rm x), a b.";
        assert_eq!(package_names(line), ["gimp", "keepassxc", "krita", "g++"]);
    }

    #[test]
    fn a_no_that_is_only_a_guess_is_heard() {
        assert!(gives_up("I can\u{2019}t make that. Try ZFS."));
        assert!(gives_up("Ubuntu doesn't have one."));
        assert!(!gives_up("Use GIMP. It can't break your photo."));
    }

    #[test]
    fn sums_are_worked_out_and_so_are_days() {
        for (sum, comes_to) in [
            ("780 * 1.035", "807.3"),
            ("1,200 / 7", "171.43"),
            ("15% of 80", "12"),
            ("640 + 4%", "665.6"),
            ("640 - 4 percent", "614.4"),
            ("187.40 + 10% / 4", "51.54"),
            ("120 - 15% - 5%", "96.9"),
            ("(20 + 30 + 10%) * 2", "110"),
            ("(17.5 + 4) * 3 euros", "64.5"),
            ("$49.99 * 3", "149.97"),
        ] {
            assert_eq!(worked_out(sum).as_deref(), Some(comes_to), "{sum}");
        }
        let there = chrono::Local::now().date_naive() + chrono::Duration::days(14);
        let there = there.format("%A, %B %-d, %Y").to_string();
        assert_eq!(worked_out("today + 2 weeks"), Some(there));
        assert_eq!(worked_out("a lot"), None);
        assert_eq!(worked_out("1 / 0"), None);
    }

    #[test]
    fn a_figure_from_nowhere_is_noticed() {
        let known = "Free: 142 GB\n142 / 20 = 7.1";
        assert!(made_up("In about 7 weeks, with 142 GB free.", known, false).is_empty());
        assert_eq!(made_up("In about 34 weeks.", known, false), [34.0]);
        assert_eq!(
            made_up("That is 672.10.", "640 + 4% = 665.6", true),
            [672.1]
        );
        assert!(made_up("That is 666.", "640 + 4% = 665.6", true).is_empty());
        assert!(made_up("I'd take one of these 3.", known, false).is_empty());
        let command = "```\nsudo mount -t tmpfs -o size=64M tmpfs /mnt\n```\nI took 64 MB.";
        assert_eq!(made_up("You need 8 cups.", "1200 / 125 = 9.6", true), [8.0]);
        let answer = "It is 665.60 a month. That's 8 percent more! Ask them.";
        let left = without_figures(answer, &[8.0]);
        assert_eq!(left, "It is 665.60 a month. Ask them.");
        assert!(made_up(command, known, false).is_empty());
        assert_eq!(
            made_up("Use `df -h`. You have 88 GB.", known, false),
            [88.0]
        );
    }
}
