// ============================================================================
// File: talkos-core/src/core/exec/syntax.rs
// Module: Bash Syntax Check
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds out whether Bash can read a script at all, before any of it runs.
//
//   - How: Bash itself is asked, with `-n`. With that option it reads the
//     script and runs nothing.
//   - What for: the assistant uses it for lines that people type or paste.
//     What Bash says about a mistake is put in plain words, and the smallest
//     repair that Bash accepts is offered.
//   - Limit: a repair is a guess. It only has to be readable for Bash, so
//     the user is always shown it and asked first.
// ============================================================================

use crate::t;
use std::process::{Command, Stdio};

/// A script that Bash can't read.
///
/// `meaning` says what is wrong, in plain words for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub meaning: String,
    /// The script with the one thing put right.
    pub repaired: Option<String>,
}

/// Checks a script and says what is wrong with it.
///
/// Returns `None` when Bash can read it, or when there is no Bash to ask.
pub fn check(script: &str) -> Option<Unreadable> {
    let said = complaint(script)?;
    Some(Unreadable {
        meaning: in_words(&said, script),
        repaired: repairs(script).into_iter().find(|r| reads(r)),
    })
}

/// Whether the end of it is likely missing: half of something that was copied
/// is easily pasted, and half of a script may do harm. The last line comes
/// back, to see where it stops.
///
/// Returns `None` when nothing looks cut off. The script may still have another
/// mistake: that is what `check` is for.
pub fn stops_early(script: &str) -> Option<String> {
    let script = script.trim_end();
    let last = script.lines().last()?.trim();
    let hangs = ["\\", "=", " --", "|", "&&", "||", ",", "("]
        .iter()
        .any(|end| last.ends_with(end));
    // "Done" with one line that was typed: the smallest repair helps more.
    let several = script.lines().count() > 1;
    let said = asked(script).map(|(said, _)| said).unwrap_or_default();
    let at_the_end = [
        "unexpected end of file",
        "looking for matching",
        "end-of-file",
    ]
    .iter()
    .any(|says| said.contains(says));
    (hangs || several && at_the_end).then(|| last.to_string())
}

/// Returns true if Bash has no complaint about `script`. Used to try out a
/// repair.
fn reads(script: &str) -> bool {
    complaint(script).is_none()
}

/// Returns the complaint of Bash about `script`, or `None` if it can read it.
fn complaint(script: &str) -> Option<String> {
    let (said, fine) = asked(script)?;
    (!fine && !said.trim().is_empty()).then_some(said)
}

/// Asks Bash to read `script` without running it.
///
/// Returns what it wrote to its error output, and whether it accepts the
/// script. Both matter: Bash can accept a script and still warn about it, for
/// example when a here-document has no end. `None` means there is no Bash.
fn asked(script: &str) -> Option<(String, bool)> {
    let done = Command::new("bash")
        .args(["-n", "-c", script])
        // The answer is searched for English words below, so it has to be
        // English, whatever language the user has set.
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&done.stderr).into_owned();
    Some((said, done.status.success()))
}

/// Turns the complaint of Bash into one sentence for the user. `said` is the
/// text from Bash, and `script` is needed to name the line and the open block.
fn in_words(said: &str, script: &str) -> String {
    let first = said.lines().next().unwrap_or_default();
    // Returns what stands behind `after` in the first line, without the quote
    // marks that Bash puts around it. A quoted `'` loses all its marks and
    // becomes "", which is why "" counts as a quote sign further down.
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
///
/// Returns the word that opened it and the word that would close it, like
/// ("for", "done"). It only looks at words, so an "if" inside a quoted text can
/// fool it. That is harmless, because Bash checks every repair.
fn unfinished(script: &str) -> Option<(&'static str, &'static str)> {
    let mut open = Vec::new();
    let mut starts = true;
    let spaced = script.replace([';', '\n'], " ; ");
    for word in spaced.split_whitespace() {
        // A word like "for" only opens a block where a command can start. In
        // `echo for` it is plain text.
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
///
/// None of them is checked here. The caller takes the first one that Bash can
/// read, so the order decides what is offered.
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
        // Here the closing word was not the only thing missing: try "do" or
        // "then" behind each separator.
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

    /// A script that was cut off is noticed, and a whole one is not.
    #[test]
    fn half_of_a_paste_is_noticed() {
        for script in [
            "cd /tmp\nif [ -d old ]; then\n  rm -r old",
            "mkdir -p a\ncat > a/b.conf <<END\nname = x",
            "sudo apt install -y \\\n  curl \\",
            "echo one\necho \"two",
            "rsync -a one/ two/ &&",
            "tar --exclude=",
        ] {
            assert!(stops_early(script).is_some(), "{script}");
        }
        for script in [
            "ls -la",
            "cd /tmp\nls",
            "for i in 1 2; do\n  echo $i\ndone",
            "cat <<E\nhi\nE",
            "echo \"hello",
            "cat a | sort -",
        ] {
            assert_eq!(stops_early(script), None, "{script}");
        }
    }

    /// Scripts that Bash can read give no complaint.
    #[test]
    fn a_script_that_reads_is_left_alone() {
        for script in ["ls -la", "for i in 1 2; do echo $i; done", "cat <<E\nhi\nE"] {
            assert_eq!(check(script), None, "{script}");
        }
    }

    /// Each mistake gets its sentence and its repair, and one that has no
    /// simple repair gets none.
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

// END OF FILE
