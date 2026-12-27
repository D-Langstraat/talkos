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

use super::brain::{Carries, Question, Source, Task};
use super::engine::{Assistant, OnProgress, Session};
use super::front::is_small;
use super::reply::{Progress, Reply};
use super::said_at::by_the_clock;
use super::sense;
use crate::core::ai_router::LlmChatMessage;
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
}

/// How often it may ask for a sum after it saw what was looked up.
const MORE_SUMS: usize = 2;
/// As many programs that could be had are named.
const TO_BE_HAD: usize = 6;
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
    line.split([';', '|']).filter_map(one).collect()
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

/// Figures in an answer that nobody worked out or read: those come from the
/// model's own head. Small whole ones count things, and are fine.
fn made_up(answer: &str, known: &str) -> Vec<f64> {
    let known = figures(known);
    // "About 7" is what "7.14" is, and "665.6" is no "672".
    let close = |said: f64, is: f64| {
        let places = [1.0, 10.0, 100.0];
        let as_it_is_said = places.iter().find(|p| (said * **p).fract().abs() < 1e-6);
        (said - is).abs() <= 0.5 / as_it_is_said.unwrap_or(&100.0) + 1e-6
    };
    let mut all = figures(answer);
    all.retain(|figure| {
        let counts = figure.fract() == 0.0 && *figure <= 12.0;
        !counts && !known.iter().any(|k| close(*figure, *k))
    });
    all
}

/// Packages that nobody starts: parts, sources and manuals.
fn is_a_program(name: &str) -> bool {
    let parts = [
        "lib", "python3-", "golang-", "node-", "ruby-", "r-cran-", "fonts-", "php-",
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

impl Assistant {
    /// Programs for something: those that are here, and what Ubuntu has.
    fn programs_for(&self, words: &str) -> String {
        let mut here: Vec<String> = (self.parts.apps)()
            .iter()
            .map(
                |app| match app.generic_name.is_empty() || app.generic_name == app.name {
                    true => app.name.clone(),
                    false => format!("{} ({})", app.name, app.generic_name),
                },
            )
            .collect();
        here.sort_unstable();
        here.dedup();
        let words: Vec<String> = words
            .split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|word| word.len() > 1 && !is_small(word) && !sense::is_filler(word))
            .collect();
        let mut found: Vec<String> = Vec::new();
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
            if found.len() >= TO_BE_HAD || words.is_empty() {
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
                (!named, line.len())
            });
            for line in lines {
                if found.len() < TO_BE_HAD && !found.iter().any(|f| f == line) {
                    found.push(line.to_string());
                }
            }
        }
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

    fn look_one_up(&mut self, session: &mut Session, lookup: &Lookup, ask: &str) -> Option<String> {
        Some(match lookup {
            Lookup::Sum(sum) => format!("{sum} = {}", worked_out(sum)?),
            Lookup::Here(what) => {
                let found = self.known_here(&format!("{what} {ask}"), None);
                let found: Vec<String> = found.into_iter().map(|(_, says)| says).collect();
                (!found.is_empty()).then(|| found.join("\n"))?
            }
            Lookup::Programs(words) if words.is_empty() => self.programs_for(ask),
            Lookup::Programs(words) => self.programs_for(words),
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
        })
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
        progress(Progress::Doing(t!("lookups.looking").into()));
        let mut facts: Vec<String> = Vec::new();
        for lookup in lookups {
            facts.extend(self.look_one_up(session, lookup, text));
        }
        if facts.is_empty() {
            return None;
        }
        let before = self.what_came_before(text);
        let now = chrono::Local::now();
        let now = now
            .format(&by_the_clock("%A, %B %-d, %Y, %-I:%M %p"))
            .to_string();
        let mut told_off = false;
        let mut sums = 0;
        loop {
            let known = facts.join("\n\n");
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
                max_tokens: Some(200),
                here: true,
                ..Question::with(Carries::StaysHere("what is on this computer"))
            };
            let answer = self.brain.ask_once(&question, false, &mut |_| {}).ok()?;
            let said = answer.text.trim();
            // It wants one more number.
            let wants = said
                .lines()
                .next()
                .map(read)
                .and_then(|all| all.into_iter().find(|l| matches!(l, Lookup::Sum(_))));
            if let Some(wants) = wants.filter(|_| sums < MORE_SUMS) {
                sums += 1;
                let sum = self.look_one_up(session, &wants, text);
                facts.push(sum.unwrap_or_else(|| t!("lookups.no_sum").to_string()));
                continue;
            }
            let known = format!("{now}\n{known}\n{before}\n{text}");
            let from_its_head = made_up(said, &known);
            if !from_its_head.is_empty() && !told_off {
                self.log("WARN", &format!("figures of its own: {from_its_head:?}"));
                told_off = true;
                continue;
            }
            return Some(self.with_its_buttons(said, answer.source, answer.took_ms));
        }
    }

    /// "do: install gimp" at the end is a button, when it is something that
    /// can be done here.
    fn with_its_buttons(&self, said: &str, source: Source, took_ms: u64) -> Reply {
        let mut words = Vec::new();
        let mut orders: Vec<String> = Vec::new();
        for line in said.lines() {
            let low = line.trim_start_matches(['-', '*', ' ', '>']);
            match low.strip_prefix("do:").or_else(|| low.strip_prefix("Do:")) {
                Some(order) => {
                    let order = order.trim().trim_matches(['"', '`', '.']).to_string();
                    if self.knows(&order) && !orders.contains(&order) && orders.len() < 3 {
                        orders.push(order);
                    }
                }
                None if low.to_lowercase().starts_with(SUM) => {}
                None => words.push(line),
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
    fn what_to_look_up_is_read_from_a_line() {
        assert_eq!(
            read("programs sqlite viewer; pc disk space"),
            [
                Lookup::Programs("sqlite viewer".into()),
                Lookup::Here("disk space".into())
            ]
        );
        assert_eq!(read("calc 12*3"), [Lookup::Sum("12*3".into())]);
        assert_eq!(
            read("photo editor"),
            [Lookup::Programs("photo editor".into())]
        );
        assert!(read("hm").is_empty());
        assert!(read("").is_empty());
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
        assert!(made_up("In about 7 weeks, with 142 GB free.", known).is_empty());
        assert_eq!(made_up("In about 34 weeks.", known), [34.0]);
        assert_eq!(made_up("That is 672.10.", "640 + 4% = 665.6"), [672.1]);
        assert!(made_up("That is 666.", "640 + 4% = 665.6").is_empty());
        assert!(made_up("I'd take one of these 3.", known).is_empty());
    }
}
