//! Whether Bash can read a script at all, before any of it runs.
//!
//! Bash itself is asked, with `-n`: it reads and runs nothing. What it says
//! about a mistake is put in plain words, and the smallest repair that it
//! accepts is offered.

use crate::t;
use std::process::{Command, Stdio};

/// A script that Bash can't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub meaning: String,
    /// The script with the one thing put right.
    pub repaired: Option<String>,
}

/// `None` when it reads fine, or when there is no Bash to ask.
pub fn check(script: &str) -> Option<Unreadable> {
    let said = complaint(script)?;
    Some(Unreadable {
        meaning: in_words(&said, script),
        repaired: repairs(script).into_iter().find(|r| reads(r)),
    })
}

fn reads(script: &str) -> bool {
    complaint(script).is_none()
}

fn complaint(script: &str) -> Option<String> {
    let done = Command::new("bash")
        .args(["-n", "-c", script])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    (!done.status.success() && !said.trim().is_empty()).then_some(said)
}

fn in_words(said: &str, script: &str) -> String {
    let first = said.lines().next().unwrap_or_default();
    let quoted = |after: &str| {
        let rest = first.split_once(after)?.1;
        let rest = rest.trim_start_matches(['`', '\'']);
        Some(rest.trim_end_matches('\'').to_string())
    };
    let line = first
        .split("line ")
        .nth(1)
        .and_then(|rest| rest.split(':').next())
        .and_then(|n| n.trim().parse::<usize>().ok());
    let at = line
        .filter(|_| script.lines().count() > 1)
        .map_or(String::new(), |n| format!(" on line {n}"));
    if let Some(sign) = quoted("looking for matching ") {
        let what = match sign.as_str() {
            "\"" | "" => t!("syntax.a_quote"),
            ")" | "}" => t!("syntax.a_bracket"),
            _ => "Something",
        };
        return t!("syntax.is_opened_and_never_closed", what = what, at = at);
    }
    if first.contains("unexpected end of file") {
        return match unfinished(script) {
            Some((start, end)) => t!(
                "syntax.the_isnt_finished_it_needs_a",
                start = start,
                end = end
            ),
            None => t!("syntax.it_stops_before_its_finished").to_string(),
        };
    }
    match quoted("unexpected token ").as_deref() {
        Some("newline") => t!("syntax.something_is_missing_at_the_end", at = at),
        Some(token) => t!("syntax.bash_didnt_expect", token = token, at = at),
        None => t!("syntax.bash_cant_read_that").to_string(),
    }
}

/// What opens and what closes it.
const PAIRS: &[(&str, &str)] = &[
    ("for", "done"),
    ("while", "done"),
    ("until", "done"),
    ("select", "done"),
    ("if", "fi"),
    ("case", "esac"),
    ("{", "}"),
];

/// The last block that was opened and not closed.
fn unfinished(script: &str) -> Option<(&'static str, &'static str)> {
    let mut open = Vec::new();
    let mut starts = true;
    let spaced = script.replace([';', '\n'], " ; ");
    for word in spaced.split_whitespace() {
        if starts || word == "{" {
            if let Some(pair) = PAIRS.iter().find(|(start, _)| *start == word) {
                open.push(*pair);
            } else if open.last().is_some_and(|(_, end)| *end == word) {
                open.pop();
            }
        }
        starts = [";", "do", "then", "else", "|", "&&", "||", "{", "("].contains(&word);
    }
    open.pop()
}

/// The script with one thing added, most likely first.
fn repairs(script: &str) -> Vec<String> {
    let script = script.trim_end();
    let next = match script.contains('\n') {
        true => "\n",
        false => "; ",
    };
    let mut all = Vec::new();
    if let Some((start, end)) = unfinished(script) {
        let body = script.trim_end_matches(';').trim_end();
        all.push(format!("{body}{next}{end}"));
        // "for x in a b; echo $x; done"
        let missing = if start == "if" { "then" } else { "do" };
        for (at, _) in script.match_indices([';', '\n']) {
            all.push(format!(
                "{} {missing} {}",
                &script[..=at],
                script[at + 1..].trim_start()
            ));
        }
    }
    for (at, _) in script.match_indices([';', '\n']).take(3) {
        for missing in ["do", "then"] {
            all.push(format!(
                "{} {missing} {}",
                &script[..=at],
                script[at + 1..].trim_start()
            ));
        }
    }
    all.extend(["\"", "'", ")", "\")"].map(|sign| format!("{script}{sign}")));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_that_reads_is_left_alone() {
        for script in ["ls -la", "for i in 1 2; do echo $i; done", "cat <<E\nhi\nE"] {
            assert_eq!(check(script), None, "{script}");
        }
    }

    #[test]
    fn says_what_is_wrong_and_puts_it_right() {
        for (script, meaning, repaired) in [
            (
                "echo \"hello",
                "A quote is opened and never closed.",
                "echo \"hello\"",
            ),
            (
                "for f in *.txt; do echo $f",
                "The \"for\" isn't finished: it needs a \"done\".",
                "for f in *.txt; do echo $f; done",
            ),
            (
                "if true; then\n  echo yes",
                "The \"if\" isn't finished: it needs a \"fi\".",
                "if true; then\n  echo yes\nfi",
            ),
            (
                "for i in 1 2 3; echo $i; done",
                "Bash didn't expect \"echo\".",
                "for i in 1 2 3; do echo $i; done",
            ),
        ] {
            let found = check(script).unwrap_or_else(|| panic!("{script}"));
            assert_eq!(found.meaning, meaning);
            assert_eq!(found.repaired.as_deref(), Some(repaired));
        }
        assert_eq!(check("ls | | wc").unwrap().repaired, None);
    }
}
