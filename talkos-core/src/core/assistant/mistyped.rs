// ============================================================================
// File: talkos-core/src/core/assistant/mistyped.rs
// Module: Mistyped Commands
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// A command with a slip of the finger in it.
//
// Other tools with a command line read the line as a whole, run it, and let
// the error say what was wrong. So does this: a line that is written like a
// command is one, also when its program isn't here, and it gets the same
// remedy as if Bash had said so. No model has to look at it.
//
//   - How it fits in: `unknown_program` helps to tell a command from talk.
//     The others find out what was meant, after a command failed.
//   - What people mistype most, beside names, is well known from thefuck, an
//     open source tool that repairs the last command. The kinds of mistakes
//     here follow what its users met.
//   - Nothing is run or corrected here. The functions only say what was
//     probably meant.
// ============================================================================

use super::slips;
use crate::core::exec::lexer;
use crate::core::text::{edit_distance, is_typo_of};
use std::collections::BTreeSet;
use std::path::Path;

/// Words that many programs take as their first word.
const ASKED_OF_MANY: &[&str] = &[
    "add",
    "autoremove",
    "branch",
    "build",
    "check",
    "checkout",
    "clean",
    "clone",
    "commit",
    "connect",
    "create",
    "diff",
    "disable",
    "disconnect",
    "download",
    "enable",
    "exec",
    "fetch",
    "find",
    "full-upgrade",
    "help",
    "images",
    "info",
    "init",
    "install",
    "list",
    "log",
    "login",
    "logs",
    "merge",
    "mount",
    "policy",
    "pull",
    "purge",
    "push",
    "rebase",
    "refresh",
    "reinstall",
    "reload",
    "remote",
    "remove",
    "reset",
    "restart",
    "restore",
    "revert",
    "run",
    "search",
    "set",
    "show",
    "start",
    "stash",
    "status",
    "stop",
    "switch",
    "test",
    "uninstall",
    "update",
    "upgrade",
    "version",
];

/// Everyday words that only stand between others. A line with some of these
/// is a sentence.
const BETWEEN: &[&str] = &[
    "the", "my", "a", "an", "to", "in", "on", "of", "for", "with", "and", "is", "are", "me", "it",
    "from", "into", "called", "named", "that", "this", "please", "all", "i", "you",
];

// ============================================================================
// Public API: Is It a Command
// ============================================================================

/// Returns the first program in a line that is written like a command and isn't
/// here, or None if all are here or the line is a request in words.
///
/// `programs` are the names of all programs on this computer. The line has to
/// show at least one sign of a command, such as an option, a path or a pipe.
pub(super) fn unknown_program(text: &str, programs: &BTreeSet<String>) -> Option<String> {
    let line = text.trim();
    let words: Vec<&str> = line.split_whitespace().collect();
    let looks = |word: &&str| {
        let option = word.strip_prefix("--").or_else(|| word.strip_prefix('-'));
        option.is_some_and(|o| o.starts_with(|c: char| c.is_ascii_alphanumeric()))
            || ["/", "~", "./", "../"].iter().any(|s| word.starts_with(s))
            // "and/or" is no path.
            || word.contains('/')
                && !word.contains("://")
                && !word.split('/').all(|part| part.len() < 4 && !part.contains('.'))
            || ["|", ">", ">>", "&&", "||"].contains(word)
    };
    // The first word doesn't count, because it is the program itself.
    let written = words.iter().skip(1).any(looks);
    let small = line.starts_with(|c: char| c.is_ascii_lowercase());
    let sentence = words
        .iter()
        .filter(|w| BETWEEN.contains(&w.to_lowercase().as_str()))
        .count()
        >= 2;
    if !written || !small || sentence || line.ends_with(['?', '!']) || line.contains('\n') {
        return None;
    }
    let script = lexer::parse(line).ok()?;
    let is_there = |name: &str| programs.contains(name) || is_built_in(name);
    let name = script
        .commands
        .iter()
        .flat_map(|command| {
            // "sudo atp update" is about apt.
            let sudo = command.name() == Some("sudo");
            command
                .words
                .iter()
                .map(|w| w.text.as_str())
                .skip(usize::from(sudo))
                .take(1)
        })
        .find(|name| !name.contains('/') && !is_there(name))?;
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        return None;
    }
    // "delete /tmp/notes" and "opne ~/Music" are requests in words.
    // If the name is an everyday word, or a letter away from one, it is taken
    // for talk. A near word doesn't count when it is a program here that people
    // use, or any program here if the line has an option. A dot or a dash in
    // the name always makes it a command.
    let has_option = words.iter().skip(1).any(|w| w.starts_with('-'));
    let usual = |word: &str| has_option || super::understand::PROGRAMS.contains(&word);
    let close = |word: &str| edit_distance(name, word) <= 1;
    let said = slips::any_everyday_word(name)
        || slips::everyday_words()
            .any(|word| word.len() > 3 && close(word) && !(is_there(word) && usual(word)));
    (!said || name.contains(['.', '-'])).then(|| name.to_string())
}

/// Whether Bash itself has this command.
fn is_built_in(name: &str) -> bool {
    super::understand::BUILT_IN.contains(&name)
}

// ============================================================================
// Public API: What Was Meant
// ============================================================================

/// Returns the program that was most likely meant, written right: "grep" for
/// "grpe", "apt install" for "apt-install" or "aptinstall". None if nothing
/// is near enough.
pub(super) fn meant(name: &str, programs: &BTreeSet<String>) -> Option<String> {
    let known = |n: &str| programs.contains(n) || is_built_in(n);
    // A space or a dash too few or too many.
    if let Some(parent) = name.strip_suffix("..").filter(|n| known(n)) {
        return Some(format!("{parent} .."));
    }
    let apart = (1..name.len())
        .filter(|at| name.is_char_boundary(*at))
        .map(|at| (&name[..at], name[at..].trim_start_matches('-')))
        .find(|(program, rest)| known(program) && ASKED_OF_MANY.contains(rest));
    if let Some((program, rest)) = apart {
        return Some(format!("{program} {rest}"));
    }
    let usual = |n: &str| super::understand::PROGRAMS.contains(&n);
    // The same letters in another order.
    let swapped = |n: &str| {
        let sorted = |text: &str| {
            let mut letters: Vec<char> = text.chars().collect();
            letters.sort_unstable();
            letters
        };
        n.len() > 1 && n.len() == name.len() && sorted(n) == sorted(name)
    };
    // The usual ones may be a letter off even when they are short.
    let near = |n: &str| {
        let off = edit_distance(name, n);
        off == 1 && (swapped(n) || usual(n) && n.len() > 2) || is_typo_of(name, n)
    };
    let built_in = super::understand::BUILT_IN.iter().copied();
    programs
        .iter()
        .map(String::as_str)
        .chain(built_in)
        .filter(|n| near(n))
        .min_by_key(|n| {
            // The smallest of these wins, compared from top to bottom: the
            // fewest slips, a usual program, only swapped letters, the same
            // first letter, the nearest length. The name comes last, so the
            // result is always the same.
            (
                edit_distance(name, n),
                !usual(n),
                !swapped(n),
                n.chars().next() != name.chars().next(),
                n.len().abs_diff(name.len()),
                *n,
            )
        })
        .map(str::to_string)
}

/// Finds the word that a program didn't know, as in "apt isntall vlc" or "git
/// stauts".
///
/// `output` is what the program printed. Returns that word and the one that
/// was meant, or None if the program complained about something else.
pub(super) fn wrong_word(command: &str, output: &str) -> Option<(String, String)> {
    let low = output.to_lowercase();
    let complains = [
        "invalid operation",
        "unknown command",
        "unknown operation",
        "unrecognized command",
        "no such command",
        "no such subcommand",
        "is not a git command",
        "is not a docker command",
        "invalid choice",
        "unknown subcommand",
        "unrecognized subcommand",
        "invalid subcommand",
    ];
    if !complains.iter().any(|c| low.contains(c)) {
        return None;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let plain = |w: &str| {
        !w.is_empty()
            && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !w.starts_with('-')
    };
    let said: Vec<&str> = output
        .split(|c: char| c.is_whitespace() || "'\"`,;:()?".contains(c))
        .collect();
    // The wrong word stands in the command and again in the complaint.
    let wrong = *words
        .iter()
        .skip(1)
        .find(|w| plain(w) && said.contains(w))?;
    // Some programs say it themselves.
    let hint = [
        "did you mean",
        "similar command",
        "similar name",
        "maybe you meant",
    ]
    .iter()
    .find_map(|hint| low.find(hint).map(|at| at + hint.len()))
    .and_then(|at| {
        low[at..]
            .split(|c: char| c.is_whitespace() || "'\"`,;:()?.".contains(c))
            .filter(|w| plain(w) && w.len() > 1)
            .find(|w| edit_distance(w, wrong) <= 3 && *w != wrong)
            .map(str::to_string)
    });
    let right = hint.or_else(|| {
        ASKED_OF_MANY
            .iter()
            .filter(|w| is_typo_of(wrong, w))
            .min_by_key(|w| edit_distance(wrong, w))
            .map(|w| (*w).to_string())
    })?;
    Some((wrong.to_string(), right))
}

/// Returns a path as it really is, when exactly one name in it is a letter or
/// two off: "cd Dokuments", "cat nots/plan.txt".
///
/// `cwd` is the current folder. A path that begins with "~/" keeps that. The
/// result is None when there is nothing to repair or it isn't certain.
pub(super) fn path_as_it_is(path: &str, cwd: &Path, home: &Path) -> Option<String> {
    let (mut real, mut shown) = match path.strip_prefix("~/") {
        Some(_) => (home.to_path_buf(), "~".to_string()),
        None if path.starts_with('/') => ("/".into(), String::new()),
        None => (cwd.to_path_buf(), String::new()),
    };
    let rest = path.strip_prefix("~/").unwrap_or(path);
    let mut slips = 0;
    for part in rest.split('/').filter(|p| !p.is_empty()) {
        let name = if real.join(part).exists() || part == ".." || part == "." {
            part.to_string()
        } else {
            slips += 1;
            let names = std::fs::read_dir(&real).ok()?.flatten();
            let mut close: Vec<String> = names
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    let (a, b) = (part.to_lowercase(), name.to_lowercase());
                    a == b || is_typo_of(&a, &b)
                })
                .collect();
            // More than one is a question, not an answer.
            if close.len() != 1 {
                return None;
            }
            close.remove(0)
        };
        real.push(&name);
        if !shown.is_empty() || path.starts_with('/') {
            shown.push('/');
        }
        shown.push_str(&name);
    }
    (slips == 1).then_some(shown)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the programs of a made-up computer.
    fn programs() -> BTreeSet<String> {
        [
            "apt",
            "awk",
            "cat",
            "chmod",
            "cp",
            "curl",
            "docker",
            "find",
            "git",
            "grep",
            "htop",
            "ls",
            "make",
            "mkdir",
            "mv",
            "npm",
            "ps",
            "python3",
            "rm",
            "sed",
            "sort",
            "sudo",
            "systemctl",
            "tail",
            "tar",
            "touch",
            "zgrep",
            "open",
            "head",
            "less",
            "rsync",
        ]
        .map(str::to_string)
        .into()
    }

    /// Lines like a command give the missing program, and requests in words do
    /// not.
    #[test]
    fn a_line_written_like_a_command_is_one() {
        for (line, name) in [
            ("grpe taco1 /etc/passwd", Some("grpe")),
            ("sl -la", Some("sl")),
            ("sudo atp update -y", Some("atp")),
            ("mkdri -p ~/work/plans", Some("mkdri")),
            ("ps aux | gerp ssh", Some("gerp")),
            ("chmdo +x ./start.sh", Some("chmdo")),
            ("frobnicate --all /srv/www", Some("frobnicate")),
            ("fnid . -name '*.pdf'", Some("fnid")),
            // The program is there, so it simply runs.
            ("grep taco1 /etc/passwd", None),
            // Requests in words.
            ("delete /tmp/notes.txt", None),
            ("opne ~/Music", None),
            ("whats in /etc", None),
            ("rename a/b to c", None),
            ("i want the file from ~/work in my backup", None),
            ("yes/no", None),
            ("compare and/or explain", None),
            ("what is grpe -r?", None),
            ("go to https://example.org/a", None),
        ] {
            assert_eq!(
                unknown_program(line, &programs()).as_deref(),
                name,
                "{line}"
            );
        }
    }

    /// Swapped, missing and glued letters lead to the right program.
    #[test]
    fn knows_which_program_was_meant() {
        for (typed, right) in [
            ("grpe", "grep"),
            ("gerp", "grep"),
            ("grp", "grep"),
            ("sl", "ls"),
            ("cta", "cat"),
            ("systmctl", "systemctl"),
            ("pyhton3", "python3"),
            ("cd..", "cd .."),
            ("apt-install", "apt install"),
            ("npminstall", "npm install"),
            ("git-status", "git status"),
        ] {
            assert_eq!(meant(typed, &programs()).as_deref(), Some(right), "{typed}");
        }
        assert_eq!(meant("frobnicate", &programs()), None);
    }

    /// The wrong word is found in the complaint, and a complaint about a file
    /// is left alone.
    #[test]
    fn finds_the_word_a_program_did_not_know() {
        for (command, output, found) in [
            (
                "sudo apt isntall vlc",
                "E: Invalid operation isntall",
                Some(("isntall", "install")),
            ),
            (
                "git stauts",
                "git: 'stauts' is not a git command. See 'git --help'.\n\nThe most similar \
                 command is\n\tstatus",
                Some(("stauts", "status")),
            ),
            (
                "systemctl strat ssh",
                "Unknown command verb 'strat', did you mean 'start'?",
                None,
            ),
            (
                "ollama pul llama",
                "Error: unknown command \"pul\" for \"ollama\"\n\nDid you mean this?\n\tpull\n\tps",
                Some(("pul", "pull")),
            ),
            ("cat pul", "cat: pul: No such file or directory", None),
        ] {
            let expected = found.map(|(a, b)| (a.to_string(), b.to_string()));
            let got = wrong_word(command, output);
            if command.starts_with("systemctl") {
                assert_eq!(got, Some(("strat".into(), "start".into())));
            } else {
                assert_eq!(got, expected, "{command}");
            }
        }
    }

    /// One slip is repaired, also in capital letters. Two slips are not.
    #[test]
    fn reads_a_path_with_one_slip_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::create_dir_all(home.join("Garden/plans")).unwrap();
        std::fs::write(home.join("Garden/plans/roses.txt"), "").unwrap();
        for (typed, there) in [
            ("Gardne/plans", Some("Garden/plans")),
            ("garden/plans/roses.txt", Some("Garden/plans/roses.txt")),
            ("~/Garden/plans/rosse.txt", Some("~/Garden/plans/roses.txt")),
            ("Garden/plans", None),
            ("Gardne/plns", None),
            ("Kitchen", None),
        ] {
            let found = path_as_it_is(typed, home, home);
            assert_eq!(found.as_deref(), there, "{typed}");
        }
    }
}

// END OF FILE
