//! Reads common errors without a model.
//!
//! Most failures at a command line are one of a few dozen, and their messages
//! are precise. Recognising them is instant, works offline and is never made
//! up, so it comes before any model. Where the remedy is clear, the diagnosis
//! carries a plan the user can approve on the spot.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::core::exec::journal::Record;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::Runner;
use crate::core::text::{edit_distance, is_typo_of, shorten};

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnosis {
    /// What went wrong, in plain words.
    pub meaning: String,
    pub fix: Option<Plan>,
}

impl Diagnosis {
    fn new(meaning: impl Into<String>) -> Self {
        Self {
            meaning: meaning.into(),
            fix: None,
        }
    }

    fn with_fix(mut self, summary: &str, commands: Vec<String>) -> Self {
        self.fix = Some(Plan::new(summary, commands));
        self
    }
}

/// Every program that can be started by name.
pub fn programs() -> BTreeSet<String> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Recognise what went wrong. `None` when the error is not a known one.
pub fn diagnose(
    record: &Record,
    programs: &BTreeSet<String>,
    runner: &dyn Runner,
) -> Option<Diagnosis> {
    let output = format!("{}\n{}", record.stdout_tail, record.stderr_tail);
    let lower = output.to_lowercase();
    let command = record.command.as_str();
    let has = |text: &str| lower.contains(text);

    if record.timed_out {
        return Some(Diagnosis::new(
            "It was still going after 15 minutes, so I stopped it.",
        ));
    }
    if record.exit_code == Some(127) || has("command not found") {
        return Some(missing_program(record, &output, programs, runner));
    }
    if has("could not get lock") || has("unable to acquire the dpkg") {
        return Some(Diagnosis::new(
            "Another install or update is running, and only one can at a time. \
             Give it a minute and try again.",
        ));
    }
    if let Some(package) = after(&output, "Unable to locate package ") {
        return Some(
            Diagnosis::new(format!(
                "Ubuntu's package list on this computer doesn't have {package}. \
                 The list may be old, or the name may be different."
            ))
            .with_fix(
                "Refresh the package list and try again",
                vec!["sudo apt-get update".into(), command.into()],
            ),
        );
    }
    if has("are you root") || has("must be run as root") || has("superuser privileges") {
        return Some(needs_admin(command));
    }
    if has("permission denied") || has("operation not permitted") {
        return Some(permission(record));
    }
    if has("no space left on device") {
        return Some(Diagnosis::new(
            "The disk is full. Ask me \"what's taking up space\" and we'll find something to clear.",
        ));
    }
    if has("address already in use") {
        return Some(Diagnosis::new(
            "Another program is already using that network port. \
             Either stop that program or pick another port.",
        ));
    }
    if has("could not resolve host")
        || has("temporary failure in name resolution")
        || has("network is unreachable")
        || has("name or service not known")
    {
        return Some(Diagnosis::new(
            "It couldn't reach the internet. Check the connection, or the web address for a typo.",
        ));
    }
    if has("connection refused") {
        return Some(Diagnosis::new(
            "Nothing is listening at that address. The service it needs probably isn't running.",
        ));
    }
    if has("has no upstream branch") {
        let branch = after(&output, "git push --set-upstream origin ");
        let diagnosis = Diagnosis::new(
            "This branch isn't on the server yet, so git doesn't know where to push it.",
        );
        return Some(match branch.filter(|b| plain_name(b)) {
            Some(branch) => diagnosis.with_fix(
                "Push the branch and remember where it goes",
                vec![format!("git push --set-upstream origin {branch}")],
            ),
            None => diagnosis,
        });
    }
    if has("not a git repository") {
        return Some(Diagnosis::new(format!(
            "{} isn't a git project. Go to the project's folder first.",
            record.cwd
        )));
    }
    if has("could not find `cargo.toml`") {
        return Some(Diagnosis::new(format!(
            "There's no Rust project in {}. Go to the folder that has Cargo.toml first.",
            record.cwd
        )));
    }
    if let Some(module) = between(&output, "No module named '", "'") {
        return Some(Diagnosis::new(format!(
            "Python can't find a library called {module}. It has to be installed, \
             ideally in a virtual environment for this project."
        )));
    }
    if has("externally-managed-environment") {
        return Some(
            Diagnosis::new(
                "Ubuntu protects its own Python, so pip has to install into a virtual environment.",
            )
            .with_fix(
                "Create a virtual environment in this folder",
                vec!["python3 -m venv .venv".into()],
            ),
        );
    }
    if has("no such file or directory") || has("cannot find the file") {
        return Some(missing_file(record, &output));
    }
    if has("is a directory") {
        return Some(Diagnosis::new(
            "That name is a folder, and this command wants a file.",
        ));
    }
    if has("directory not empty") {
        return Some(Diagnosis::new(
            "The folder still has things in it, so it wasn't removed.",
        ));
    }
    if has("file exists") {
        return Some(Diagnosis::new("Something with that name is already there."));
    }
    match record.exit_code {
        Some(137) => Some(Diagnosis::new(
            "It was killed from outside. Running out of memory is the usual reason.",
        )),
        Some(139) => Some(Diagnosis::new(
            "The program crashed because of a bug of its own, not something you typed.",
        )),
        Some(130) => Some(Diagnosis::new("It was interrupted, usually with Ctrl+C.")),
        _ => None,
    }
}

/// When nothing is recognised and there is no model: the facts as they are.
pub fn plain_facts(record: &Record) -> String {
    let said = [&record.stderr_tail, &record.stdout_tail]
        .iter()
        .flat_map(|text| text.lines().rev())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| shorten(line, 200));
    let ended = match record.exit_code {
        Some(code) => format!("`{}` stopped with exit code {code}.", record.command),
        None => format!("`{}` was cut short.", record.command),
    };
    match said {
        Some(line) => format!("{ended} The last thing it said was: {line}"),
        None => format!("{ended} It didn't say why."),
    }
}

/// Places in source code that an error message points at.
pub fn code_places(record: &Record) -> Vec<(PathBuf, usize)> {
    let output = format!("{}\n{}", record.stderr_tail, record.stdout_tail);
    let mut places = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        // rustc: "--> src/main.rs:3:5", Python: File "x.py", line 3
        let place = if let Some(rest) = line.strip_prefix("--> ") {
            let mut parts = rest.rsplitn(3, ':');
            let (_column, row, file) = (parts.next(), parts.next(), parts.next());
            file.zip(row).map(|(f, r)| (f.to_string(), r.to_string()))
        } else if let Some(file) = between(line, "File \"", "\"") {
            after(line, "\", line ").map(|row| (file, row))
        } else {
            // gcc, shellcheck and most others: "file.c:12:3: error"
            let mut parts = line.splitn(3, ':');
            let (file, row, rest) = (parts.next(), parts.next(), parts.next());
            file.zip(row)
                .filter(|(f, _)| rest.is_some() && f.contains('.') && !f.contains(' '))
                .map(|(f, r)| (f.to_string(), r.to_string()))
        };
        if let Some((file, row)) = place {
            if let Ok(row) = row.trim_end_matches(',').parse() {
                let place = (Path::new(&record.cwd).join(file), row);
                if !places.contains(&place) {
                    places.push(place);
                }
            }
        }
    }
    places
}

fn missing_program(
    record: &Record,
    output: &str,
    programs: &BTreeSet<String>,
    runner: &dyn Runner,
) -> Diagnosis {
    // "bash: line 1: gti: command not found"
    let named = output
        .lines()
        .find(|l| l.contains("command not found"))
        .and_then(|l| l.split(": command not found").next())
        .and_then(|l| l.rsplit(": ").next())
        .map(str::trim);
    let first = record.command.split_whitespace().next().unwrap_or_default();
    let name = named.filter(|n| !n.is_empty()).unwrap_or(first).to_string();

    let mut close: Vec<&String> = programs
        .iter()
        .filter(|p| is_typo_of(&name, p) || is_swap(&name, p))
        .collect();
    close.sort_by_key(|p| (edit_distance(&name, p), p.len().abs_diff(name.len()), *p));
    if let Some(meant) = close.first() {
        return Diagnosis::new(format!(
            "There's no program called {name}. I think you meant {meant}."
        ))
        .with_fix(
            "Run it with the name corrected",
            vec![replace_word(&record.command, &name, meant)],
        );
    }
    if plain_name(&name) {
        // Ubuntu's own index of which package holds which program.
        let lookup = format!("/usr/lib/command-not-found --no-failure-msg -- {name} 2>&1");
        let answer = runner.run(&lookup, Path::new("/"), Duration::from_secs(5));
        let text = format!("{}{}", answer.stdout, answer.stderr);
        if let Some(package) = after(&text, "apt install ").filter(|p| plain_name(p)) {
            return Diagnosis::new(format!(
                "{name} isn't installed on this computer. Ubuntu has it in the package {package}."
            ))
            .with_fix(
                &format!("Install {package}, then try again"),
                vec![
                    format!("sudo apt-get install -y {package}"),
                    record.command.clone(),
                ],
            );
        }
    }
    Diagnosis::new(format!(
        "There's no program called {name} on this computer. Check the spelling, or it needs installing."
    ))
}

fn permission(record: &Record) -> Diagnosis {
    let first = record.command.split_whitespace().next().unwrap_or_default();
    let script = Path::new(&record.cwd).join(first);
    if first.contains('/') && script.is_file() && !is_executable(&script) {
        return Diagnosis::new(format!("{first} isn't marked as a program yet.")).with_fix(
            "Mark it as a program and run it",
            vec![format!("chmod +x {}", quote(first)), record.command.clone()],
        );
    }
    needs_admin(&record.command)
}

fn needs_admin(command: &str) -> Diagnosis {
    let diagnosis = Diagnosis::new("That needs administrator rights.");
    // `sudo a | b` would only raise the first part, so offer it for simple
    // commands and leave the rest to the user.
    let simple = !command.contains(['|', '&', ';', '>', '<', '`', '$', '\n']);
    if simple && !command.trim_start().starts_with("sudo ") {
        diagnosis.with_fix(
            "Run it again as administrator",
            vec![format!("sudo {}", command.trim())],
        )
    } else {
        diagnosis
    }
}

fn missing_file(record: &Record, output: &str) -> Diagnosis {
    let line = output
        .lines()
        .find(|l| l.to_lowercase().contains("no such file"))
        .unwrap_or_default();
    let named = between(line, "'", "'")
        .or_else(|| between(line, "‘", "’"))
        .or_else(|| {
            let before = line.split(": No such file").next()?;
            before.rsplit(": ").next().map(str::to_string)
        })
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty());
    let Some(name) = named else {
        return Diagnosis::new("A file or folder it needs isn't there.");
    };
    let path = Path::new(&record.cwd).join(&name);
    let wanted = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let nearby = path
        .parent()
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|other| {
            let other = other.to_lowercase();
            other == wanted || is_typo_of(&wanted, &other)
        })
        .min_by_key(|other| (edit_distance(&wanted, &other.to_lowercase()), other.clone()));
    match nearby {
        Some(other) => {
            let meant = match Path::new(&name).parent() {
                Some(folder) if !folder.as_os_str().is_empty() => {
                    folder.join(&other).to_string_lossy().into_owned()
                }
                _ => other.clone(),
            };
            let diagnosis = Diagnosis::new(format!(
                "There's no {name}, but there is a {other} right there."
            ));
            if record.command.contains(&name) {
                diagnosis.with_fix(
                    "Run it with the name corrected",
                    vec![replace_word(&record.command, &name, &quote(&meant))],
                )
            } else {
                diagnosis
            }
        }
        None => Diagnosis::new(format!("{name} doesn't exist in {}.", record.cwd)),
    }
}

fn is_swap(a: &str, b: &str) -> bool {
    let sorted = |text: &str| {
        let mut letters: Vec<char> = text.chars().collect();
        letters.sort_unstable();
        letters
    };
    a.len() >= 2 && a.len() == b.len() && edit_distance(a, b) == 1 && sorted(a) == sorted(b)
}

/// Replace a whole word once, leaving longer words that contain it alone.
fn replace_word(command: &str, word: &str, with: &str) -> String {
    let edge = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || "'\"|&;()/".contains(c));
    for (at, _) in command.match_indices(word) {
        let before = command[..at].chars().next_back();
        let after = command[at + word.len()..].chars().next();
        if edge(before) && edge(after) {
            return format!("{}{with}{}", &command[..at], &command[at + word.len()..]);
        }
    }
    command.to_string()
}

/// Letters, digits and a few signs: safe to put in a command as it is.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.+/".contains(c))
}

/// The word that follows `marker`.
fn after(text: &str, marker: &str) -> Option<String> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let word: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    (!word.is_empty()).then_some(word)
}

fn between(text: &str, open: &str, close: &str) -> Option<String> {
    let rest = &text[text.find(open)? + open.len()..];
    Some(rest[..rest.find(close)?].to_string())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::runner::{BashRunner, DryRunner, Outcome};

    /// Run something real and diagnose the real error.
    fn real(command: &str, cwd: &Path) -> Diagnosis {
        let outcome = BashRunner.run(command, cwd, Duration::from_secs(10));
        assert!(!outcome.success(), "{command} should fail");
        let programs = ["git", "grep", "python3", "cat", "ls"]
            .iter()
            .map(|p| p.to_string())
            .collect();
        let record = Record::new(command, cwd, &outcome);
        diagnose(&record, &programs, &DryRunner::default())
            .unwrap_or_else(|| panic!("not recognised: {record:?}"))
    }

    fn fix(diagnosis: &Diagnosis) -> Vec<String> {
        diagnosis.fix.clone().expect("a fix").commands
    }

    #[test]
    fn a_mistyped_program_is_corrected() {
        let found = real("gti status", Path::new("/"));
        assert!(found.meaning.contains("you meant git"));
        assert_eq!(fix(&found), ["git status"]);
        let found = real("true | gerp x", Path::new("/"));
        assert_eq!(fix(&found), ["true | grep x"]);
    }

    #[test]
    fn a_missing_program_is_offered_from_ubuntu() {
        let runner = DryRunner::default().reply(
            "command-not-found",
            Outcome {
                exit_code: Some(127),
                stdout: "Command 'cowsay' not found, but can be installed with:\nsudo apt install cowsay\n".into(),
                ..Outcome::default()
            },
        );
        let outcome = BashRunner.run("cowsayx hi", Path::new("/"), Duration::from_secs(5));
        let record = Record::new("cowsayx hi", Path::new("/"), &outcome);
        let found = diagnose(&record, &BTreeSet::new(), &runner).unwrap();
        assert_eq!(
            fix(&found),
            ["sudo apt-get install -y cowsay", "cowsayx hi"]
        );
    }

    #[test]
    fn a_mistyped_file_is_found_next_door() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("report final.txt"), "x").unwrap();
        std::fs::write(dir.path().join("budget.csv"), "x").unwrap();
        let found = real("cat bugdet.csv", dir.path());
        assert_eq!(fix(&found), ["cat budget.csv"]);
        let found = real("cat nothing-like-it.txt", dir.path());
        assert!(found.fix.is_none());
        assert!(found.meaning.contains("doesn't exist"));
    }

    #[test]
    fn a_script_without_its_mark_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("run.sh"), "#!/bin/sh\necho ok\n").unwrap();
        let found = real("./run.sh", dir.path());
        assert_eq!(fix(&found), ["chmod +x ./run.sh", "./run.sh"]);
    }

    #[test]
    fn known_messages_are_recognised() {
        let say = |text: &str| {
            let record = Record::new(
                "some command",
                Path::new("/work"),
                &Outcome {
                    exit_code: Some(1),
                    stderr: text.into(),
                    ..Outcome::default()
                },
            );
            diagnose(&record, &BTreeSet::new(), &DryRunner::default())
        };
        for text in [
            "E: Could not get lock /var/lib/dpkg/lock-frontend",
            "E: Unable to locate package foo",
            "write error: No space left on device",
            "bind: Address already in use",
            "curl: (6) Could not resolve host: exmaple.com",
            "connect: Connection refused",
            "fatal: not a git repository (or any of the parent directories): .git",
            "ModuleNotFoundError: No module named 'requests'",
            "error: externally-managed-environment",
        ] {
            assert!(say(text).is_some(), "{text}");
        }
        assert_eq!(say("something nobody has seen"), None);
        let push = "fatal: The current branch x has no upstream branch.\n    git push --set-upstream origin x\n";
        assert_eq!(
            fix(&say(push).unwrap()),
            ["git push --set-upstream origin x"]
        );
    }

    #[test]
    fn text_in_an_error_never_becomes_a_command() {
        let record = Record::new(
            "git push",
            Path::new("/work"),
            &Outcome {
                exit_code: Some(1),
                stderr: "has no upstream branch\ngit push --set-upstream origin $(reboot)\n".into(),
                ..Outcome::default()
            },
        );
        let found = diagnose(&record, &BTreeSet::new(), &DryRunner::default()).unwrap();
        assert!(found.fix.is_none());
    }

    #[test]
    fn administrator_rights_are_offered_only_for_simple_commands() {
        assert_eq!(
            fix(&needs_admin("apt install vlc")),
            ["sudo apt install vlc"]
        );
        assert!(needs_admin("echo x | tee /etc/hosts").fix.is_none());
        assert!(needs_admin("sudo ls").fix.is_none());
    }

    #[test]
    fn finds_the_code_an_error_points_at() {
        let record = Record::new(
            "make",
            Path::new("/work"),
            &Outcome {
                exit_code: Some(1),
                stderr: "error[E0425]: cannot find value\n  --> src/main.rs:3:5\n\
                         main.c:12:3: error: expected ';'\n  File \"/x/app.py\", line 7, in f\n"
                    .into(),
                ..Outcome::default()
            },
        );
        assert_eq!(
            code_places(&record),
            [
                (PathBuf::from("/work/src/main.rs"), 3),
                (PathBuf::from("/work/main.c"), 12),
                (PathBuf::from("/x/app.py"), 7),
            ]
        );
    }
}
