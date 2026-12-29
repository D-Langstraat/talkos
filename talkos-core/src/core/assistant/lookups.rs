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

use super::brain::{Carries, Question, Task};
use super::engine::Assistant;
use super::front::is_small;
use super::reply::Reply;

use crate::core::ai_router::LlmChatMessage;
use crate::core::calc::steps::Worked;
use crate::core::desktop::apps::App;
use crate::t;

/// What was asked, and what came out.
pub(super) struct LastWorked {
    worked: Worked,
}

/// As many programs that could be had are named.
const TO_BE_HAD: usize = 6;
/// With so many that people know, there is no search by words as well.
const ENOUGH_KNOWN: usize = 2;
/// What the button under such an answer says.
pub(super) const SHOW_HOW: &str = "show me how you worked that out";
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

/// What a sum comes to, with every digit that counts. A model writes it, so it
/// may have a root or a logarithm in it, and a day some weeks from now.
pub(super) fn comes_to(sum: &str) -> Option<String> {
    if sum.trim().to_lowercase().starts_with("today") {
        return worked_out(sum);
    }
    let signs = [
        ("\u{d7}", "*"),
        ("\u{b7}", "*"),
        ("\u{f7}", "/"),
        ("\u{2212}", "-"),
        ("\u{221a}", "sqrt"),
        ("**", "^"),
        ("$", ""),
        ("log10(", "lg("),
        ("log(", "lg("),
    ];
    let mut plain = sum.trim().to_lowercase();
    for (sign, usual) in signs {
        plain = plain.replace(sign, usual);
    }
    // "1,200" is one number, and "max(1, 200)" has two.
    if !plain.contains("max") && !plain.contains("min") && !plain.contains(", ") {
        plain = plain.replace(',', "");
    }
    let plain = with_percents(&plain.replace("percent", "%").replace(" %", "%"));
    let mut knows = meval::Context::new();
    knows.func("lg", f64::log10).func("log2", f64::log2);
    knows.func("fact", |n| {
        let whole = (0.0..=170.0).contains(&n) && n.fract() == 0.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let upto = if whole { n as u64 } else { return f64::NAN };
        #[allow(clippy::cast_precision_loss)]
        (1..=upto).map(|k| k as f64).product()
    });
    let value = meval::eval_str_with_context(&plain, &knows).ok()?;
    value
        .is_finite()
        .then(|| crate::core::calc::typed::precise(value))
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

/// Whether a program says of itself that it is for this.
fn is_for(app: &App, words: &[String]) -> bool {
    let says = [&app.name, &app.generic_name].into_iter();
    let says = says.chain(&app.keywords).chain(&app.categories);
    says.flat_map(|says| says.split(|c: char| !c.is_alphanumeric()))
        .map(str::to_lowercase)
        .any(|says| words.iter().any(|word| akin(word, &says)))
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
            .filter(|word| word.len() > 1 && !is_small(word))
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

    /// The same for whoever can call it: what is here, and what could be had.
    pub(super) fn programs_in_words(&mut self, job: &str) -> String {
        self.programs_for(job, job, &mut Known::default())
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_read_from_a_line() {
        let line = "gimp, KeePassXC, `krita`, g++, $(rm x), a b.";
        assert_eq!(package_names(line), ["gimp", "keepassxc", "krita", "g++"]);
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
}
