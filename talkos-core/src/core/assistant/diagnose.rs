//! Reads common errors without a model.
//!
//! Most failures at a command line are one of a few dozen, and their messages
//! are precise. Recognising them is instant, works offline and is never made
//! up, so it comes before any model. Where the remedy is clear, the diagnosis
//! carries a plan the user can approve on the spot.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::bash_or_talk;
use super::mistyped;
use crate::core::exec::journal::{Record, NO_PASSWORD};
use crate::core::exec::mistakes::known_mistake;
use crate::core::exec::packages::without_noise;

use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::Runner;
use crate::core::exec::situation::{Admin, Place, Situation};
use crate::core::paths;
use crate::core::text::{edit_distance, is_typo_of, shorten};

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnosis {
    /// What went wrong, in plain words.
    pub meaning: String,
    pub fix: Option<Plan>,
    /// The fix is what was typed, with a slip of the finger put right.
    pub is_a_slip: bool,
}

impl Diagnosis {
    fn a_slip(self) -> Self {
        Self {
            is_a_slip: true,
            ..self
        }
    }

    pub(super) fn unfixed(meaning: String) -> Self {
        Self::new(meaning)
    }

    fn new(meaning: impl Into<String>) -> Self {
        Self {
            meaning: meaning.into(),
            fix: None,
            is_a_slip: false,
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

/// Where the program with this name is.
pub fn program_file(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
}

/// Recognise what went wrong. `None` when the error is not a known one.
pub fn diagnose(
    record: &Record,
    programs: &BTreeSet<String>,
    situation: &Situation,
    runner: &dyn Runner,
) -> Option<Diagnosis> {
    let output = format!("{}\n{}", record.stdout_tail, record.stderr_tail);
    let lower = output.to_lowercase();
    let command = record.command.as_str();
    let has = |text: &str| lower.contains(text);

    // sudo waits five minutes and then gives up, or somebody stopped it there.
    let unanswered = [
        NO_PASSWORD,
        "timed out reading password",
        "a password is required",
        "no password was provided",
        "conversation failed",
        "could not identify password",
        "sudo: timed out",
    ];
    if command.contains("sudo") && unanswered.iter().any(|says| has(says)) {
        return Some(
            Diagnosis::new(
                "It was still waiting for your password, so it gave up. Nothing changed.",
            )
            .with_fix("Run it again", vec![command.to_string()]),
        );
    }
    if record.timed_out {
        return Some(Diagnosis::new(
            "It was still going after an hour, so I stopped it.",
        ));
    }
    if let Some(found) = wrong_shell(record, &output, &lower) {
        return Some(found);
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
                "The list of programs on this computer doesn't have {package}. \
                 The list may be old, or the name may be different."
            ))
            .with_fix(
                "Refresh the package list and try again",
                vec!["sudo apt-get update".into(), command.into()],
            ),
        );
    }
    if let Some(there) = command
        .strip_prefix("test ! -e ")
        .filter(|_| output.trim().is_empty())
    {
        let there = there.split(" && ").next().unwrap_or(there);
        return Some(Diagnosis::new(format!(
            "There's already a {there}, and I don't write over things."
        )));
    }
    if has("are you root") || has("must be run as root") || has("superuser privileges") {
        return Some(needs_admin(command, situation));
    }
    if has("is not in the sudoers file") || has("may not run sudo") {
        return Some(Diagnosis::new(
            "This account isn't allowed to act as administrator. Someone with an \
             administrator account on this computer has to do it, or give this one the right.",
        ));
    }
    if has("incorrect password attempt") || has("incorrect authentication attempt") {
        return Some(Diagnosis::new(
            "That password wasn't right, so it didn't run. It's the one you log in with.",
        ));
    }
    if has("authentication required but not attempted") || has("no password was provided") {
        return Some(Diagnosis::new(
            "It needed your password and didn't get it, so it didn't run.",
        ));
    }
    if has("a terminal is required to") {
        return Some(Diagnosis::new(
            "It needs your password and had no way to ask for it. \
             Run it in a terminal, where you can type it.",
        ));
    }
    if has("not been booted with systemd") || has("failed to connect to bus") {
        return Some(Diagnosis::new(match situation.place {
            Place::Container(_) => {
                "This is a container, and containers don't run systemd, so there are no \
                 services to control."
            }
            _ => {
                "The service manager can't be reached from here. That happens in a shell \
                 that isn't a full login, such as one opened with su."
            }
        }));
    }
    if let Some(unit) =
        after(&output, "Unit ").filter(|_| has("could not be found") || has("not found"))
    {
        return Some(Diagnosis::new(format!(
            "There's no service called {} on this computer.",
            unit.trim_end_matches(".service")
        )));
    }
    if has("cannot open display")
        || has("could not connect to display")
        || has("no protocol specified")
    {
        return Some(Diagnosis::new(
            if situation.remote || situation.desktop.is_empty() {
                "That program opens a window, and there's no desktop on this connection to open it on."
            } else {
                "That program opens a window, but this account isn't the one using the desktop."
            },
        ));
    }
    if has("exec format error") {
        return Some(Diagnosis::new(format!(
            "That program was built for another kind of processor or system. This is {} on {}.",
            situation.system, situation.processor
        )));
    }
    if has("read-only file system") {
        return Some(Diagnosis::new(
            "That place can only be read, not changed, even by the administrator. \
             It's usually a disc image, a snap, or a drive with errors.",
        ));
    }
    if let Some((wrong, right)) = mistyped::wrong_word(command, &output) {
        return Some(
            Diagnosis::new(format!(
                "It doesn't know {wrong}. I think you meant {right}."
            ))
            .with_fix(
                "Run it with that word corrected",
                vec![replace_word(command, &wrong, &right)],
            )
            .a_slip(),
        );
    }
    if let Some(found) = unknown_option(record, &output, runner) {
        return Some(found);
    }
    if has("omitting directory") && has("cp:") {
        return Some(
            Diagnosis::new("That's a folder, and cp only takes files unless you add -r.").with_fix(
                "Copy the whole folder",
                vec![replace_word(&record.command, "cp", "cp -r")],
            ),
        );
    }
    if has("is a directory") && has("rm: cannot remove") {
        return Some(Diagnosis::new(
            "That's a folder, and rm only removes files. Ask me to delete the folder and it goes \
             to the trash, where you can get it back.",
        ));
    }
    if has("no such file or directory") && has("mkdir:") {
        return Some(
            Diagnosis::new("The folder it should go in isn't there yet.").with_fix(
                "Make the folders above it too",
                vec![replace_word(&record.command, "mkdir", "mkdir -p")],
            ),
        );
    }
    if has("permission denied") || has("operation not permitted") {
        return Some(permission(record, situation));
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
        let diagnosis = Diagnosis::new(format!(
            "Python can't find a library called {module}. It has to be installed, \
             ideally in a virtual environment for this project."
        ));
        // Ubuntu has the common ones as packages, which also keeps them up to date.
        let package = format!(
            "python3-{}",
            module.split('.').next().unwrap_or(&module).to_lowercase()
        );
        let known = plain_name(&package)
            && runner
                .run(
                    &format!("apt-cache show {package}"),
                    Path::new("/"),
                    Duration::from_secs(3),
                )
                .success();
        return Some(if known {
            diagnosis.with_fix(
                &format!("Install it as {package}"),
                vec![format!("sudo apt-get install -y {package}"), command.into()],
            )
        } else {
            diagnosis
        });
    }
    if has("externally-managed-environment") {
        return Some(
            Diagnosis::new(
                "The system protects its own Python, so pip has to install into a virtual environment.",
            )
            .with_fix(
                "Create a virtual environment in this folder",
                vec!["python3 -m venv .venv".into()],
            ),
        );
    }
    if let Some(mistake) = known_mistake(command) {
        return Some(Diagnosis::new(mistake));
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
    plain_facts_of(record, &record.command)
}

/// The same for the part of a longer command that it ended at.
pub fn plain_facts_of(record: &Record, part: &str) -> String {
    let said = [&record.stderr_tail, &record.stdout_tail]
        .iter()
        .find_map(|text| {
            let text = without_noise(text);
            let line = text.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
            Some(shorten(line, 200))
        });
    let ended = match record.exit_code {
        Some(code) => format!("`{part}` stopped with exit code {code}."),
        None => format!("`{part}` was cut short."),
    };
    match said {
        Some(line) => format!(
            "{ended} The last thing it said was \"{}\".",
            line.trim_end_matches('.')
        ),
        None => format!("{ended} It didn't say why."),
    }
}

/// "pkill firefox" ends with 1 when there was nothing to stop, which is what
/// was wanted.
pub fn nothing_to_stop(part: &str, exit_code: Option<i32>) -> Option<String> {
    let words: Vec<&str> = part
        .split_whitespace()
        .skip_while(|w| *w == "sudo")
        .collect();
    if !matches!(words.first(), Some(&"pkill" | &"killall")) || exit_code != Some(1) {
        return None;
    }
    let name = words[1..].last().filter(|w| !w.starts_with('-'))?;
    Some(format!(
        "{name} wasn't running, so there was nothing to stop."
    ))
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

    if let Some(meant) = mistyped::meant(&name, programs) {
        return Diagnosis::new(format!(
            "There's no program called {name}. I think you meant {meant}."
        ))
        .with_fix(
            "Run it with the name corrected",
            vec![replace_word(&record.command, &name, &meant)],
        )
        .a_slip();
    }
    if plain_name(&name) {
        // Ubuntu's own index of which package holds which program.
        let package = bash_or_talk::package_for(&name).or_else(|| {
            let lookup = format!("/usr/lib/command-not-found --no-failure-msg -- {name} 2>&1");
            let answer = runner.run(&lookup, Path::new("/"), Duration::from_secs(5));
            let text = format!("{}{}", answer.stdout, answer.stderr);
            after(&text, "apt install ")
        });
        if let Some(package) = package.filter(|p| plain_name(p)) {
            return Diagnosis::new(format!(
                "{name} isn't installed yet. It comes with {package}."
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

fn permission(record: &Record, situation: &Situation) -> Diagnosis {
    let first = record.command.split_whitespace().next().unwrap_or_default();
    let script = Path::new(&record.cwd).join(first);
    if first.contains('/') && script.is_file() && !is_executable(&script) {
        return Diagnosis::new(format!("{first} isn't marked as a program yet.")).with_fix(
            "Mark it as a program and run it",
            vec![format!("chmod +x {}", quote(first)), record.command.clone()],
        );
    }
    needs_admin(&record.command, situation)
}

fn needs_admin(command: &str, situation: &Situation) -> Diagnosis {
    if command.trim_start().starts_with("sudo ") {
        return Diagnosis::new(if command.contains('>') {
            "sudo covers the program but not the > part, which your own account still does."
        } else {
            "It was refused even with administrator rights, so something protects that file."
        });
    }
    match situation.admin {
        Admin::Root => Diagnosis::new(
            "It was refused even though you're the administrator, so something protects that file.",
        ),
        Admin::No | Admin::NoSudo => {
            Diagnosis::new("That needs administrator rights, and this account doesn't have them.")
        }
        Admin::CanAsk => {
            let diagnosis = Diagnosis::new(
                "That needs administrator rights. You have them, but this command didn't use them.",
            );
            // `sudo a | b` would only raise the first part, so offer it for
            // simple commands and leave the rest to the user.
            if command.contains(['|', '&', ';', '>', '<', '`', '$', '\n']) {
                diagnosis
            } else {
                diagnosis.with_fix(
                    "Run it again as administrator",
                    vec![format!("sudo {}", command.trim())],
                )
            }
        }
    }
}

/// Right command, wrong shell: Windows habits, Windows files, or Bash code
/// run by something that isn't Bash.
fn wrong_shell(record: &Record, output: &str, lower: &str) -> Option<Diagnosis> {
    let mut words = record.command.split_whitespace();
    let first = words.next()?;
    if output.contains("\\r': command not found")
        || lower.contains("^m: bad interpreter")
        || (lower.contains("bad interpreter") && output.contains('\r'))
    {
        let diagnosis = Diagnosis::new(
            "That script was saved on Windows, and the invisible line endings it adds confuse Bash.",
        );
        let script = if ["bash", "sh", "."].contains(&first) {
            words.next()?
        } else {
            first
        };
        return Some(if Path::new(&record.cwd).join(script).is_file() {
            let name = quote(script);
            diagnosis.with_fix(
                "Take the Windows line endings out and run it again",
                vec![format!("sed -i 's/\\r$//' {name}"), record.command.clone()],
            )
        } else {
            diagnosis
        });
    }
    let missing = record.exit_code == Some(127) || lower.contains("command not found");
    if missing {
        if let Some(here) = from_windows(first) {
            let diagnosis = Diagnosis::new(format!(
                "{first} is a Windows command, and this is Bash on Linux. Here it's {here}."
            ));
            // Paths and options differ too, so only a bare command carries over.
            let rest: Vec<&str> = words.collect();
            let same_shape = rest.iter().all(|w| {
                !w.starts_with(['/', '-']) && !w.contains(['\\', '%', '$', '|', ';', '&'])
            });
            return Some(
                if same_shape && !["del", "erase", "Remove-Item"].contains(&first) {
                    let command = std::iter::once(here)
                        .chain(rest)
                        .collect::<Vec<_>>()
                        .join(" ");
                    diagnosis.with_fix("Run the Linux version", vec![command])
                } else {
                    diagnosis
                },
            );
        }
    }
    let by_sh = lower.contains("[[: not found")
        || lower.contains("source: not found")
        || (lower.contains("syntax error")
            && lower.contains("unexpected")
            && !lower.contains("bash:")
            && first == "sh");
    if by_sh {
        let diagnosis = Diagnosis::new(
            "That script is written for Bash, but it was run with sh, which knows less.",
        );
        return Some(match record.command.strip_prefix("sh ") {
            Some(rest) => diagnosis.with_fix("Run it with Bash", vec![format!("bash {rest}")]),
            None => diagnosis,
        });
    }
    None
}

/// What a Windows or PowerShell command is called here.
pub fn from_windows(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "get-childitem" | "gci" => "ls",
        "get-content" | "gc" | "type" => "cat",
        "set-location" | "chdir" => "cd",
        "get-location" => "pwd",
        "copy-item" | "copy" | "xcopy" | "robocopy" => "cp",
        "move-item" | "move" | "ren" | "rename" => "mv",
        "remove-item" | "del" | "erase" => "rm",
        "cls" | "clear-host" => "clear",
        "ipconfig" => "ip address",
        "tasklist" | "get-process" => "ps aux",
        "taskkill" | "stop-process" => "kill",
        "findstr" | "select-string" => "grep",
        "tracert" => "tracepath",
        "systeminfo" => "hostnamectl",
        "write-host" | "write-output" => "echo",
        "get-help" => "man",
        "where" | "get-command" => "which",
        "notepad" => "nano",
        "winget" | "choco" => "apt",
        "get-service" => "systemctl list-units --type=service",
        _ => return None,
    })
}

/// "unrecognized option '--colour'": name it, and find the one that was meant.
fn unknown_option(record: &Record, output: &str, runner: &dyn Runner) -> Option<Diagnosis> {
    let quoted = |marker: &str| {
        let rest = &output[output.find(marker)? + marker.len()..];
        between(rest, "'", "'").or_else(|| after(rest, " "))
    };
    let option = quoted("unrecognized option")
        // Ubuntu's own ls, cp and the rest since 26.04.
        .or_else(|| quoted("unexpected argument").filter(|o| o.starts_with('-')))
        .or_else(|| quoted("unknown option"))
        .or_else(|| {
            quoted("invalid option --").map(|o| format!("-{}", o.trim_start_matches('-')))
        })?;
    let program = output
        .split(':')
        .next()?
        .trim()
        .rsplit('/')
        .next()?
        .to_string();
    let program = if plain_name(&program) && program != "error" {
        program
    } else {
        record.command.split_whitespace().next()?.to_string()
    };
    let corrected = |meant: &str| {
        Diagnosis::new(format!(
            "{program} has no option {option}. I think you meant {meant}."
        ))
        .with_fix(
            "Run it with the option corrected",
            vec![record.command.replacen(&option, meant, 1)],
        )
    };
    if let Some(tip) = quoted("a similar argument exists:") {
        if tip.starts_with("--") && is_typo_of(&option, &tip) {
            return Some(corrected(&tip));
        }
    }
    let diagnosis = Diagnosis::new(format!("{program} has no option {option}."));
    if !option.starts_with("--") || !HAS_HELP.contains(&program.as_str()) {
        return Some(diagnosis);
    }
    let help = runner
        .run(
            &format!("{program} --help"),
            Path::new("/"),
            Duration::from_secs(2),
        )
        .stdout;
    let meant = help
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|w| w.starts_with("--") && is_typo_of(&option, w))
        .min_by_key(|w| edit_distance(&option, w));
    Some(match meant {
        Some(meant) => corrected(meant),
        None => diagnosis,
    })
}

/// Programs that only print when asked for --help.
pub(super) const HAS_HELP: &[&str] = &[
    "ls", "cp", "mv", "rm", "mkdir", "grep", "sort", "du", "df", "tar", "sed", "head", "tail",
    "wc", "touch", "chmod", "chown", "ln", "cat", "diff", "uniq", "free", "lsblk", "stat",
];

/// The file or folder that a command didn't find, as it was typed.
pub(super) fn missing_name(record: &Record) -> Option<String> {
    let output = format!("{}\n{}", record.stdout_tail, record.stderr_tail);
    let named = output
        .to_lowercase()
        .contains("no such file or directory")
        .then(|| missing_in(&output))??;
    // "cd" says the whole place, and not what was typed.
    let named = Path::new(&named)
        .strip_prefix(&record.cwd)
        .map_or(named.clone(), |rest| rest.to_string_lossy().into_owned());
    record.command.contains(named.as_str()).then_some(named)
}

fn missing_in(output: &str) -> Option<String> {
    let line = output
        .lines()
        .find(|l| l.to_lowercase().contains("no such file"))
        .unwrap_or_default();
    between(line, "'", "'")
        .or_else(|| between(line, "‘", "’"))
        .or_else(|| {
            let before = line.split(": No such file").next()?;
            before.rsplit(": ").next().map(str::to_string)
        })
        .map(|name| name.trim().trim_matches('"').to_string())
        .filter(|name| !name.is_empty())
}

fn missing_file(record: &Record, output: &str) -> Diagnosis {
    let named = missing_in(output);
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
    // Not in this folder, but in their own.
    let home = paths::home_dir();
    let at_home = home.join(&name);
    let is_elsewhere = Path::new(&record.cwd) != home && !Path::new(&name).is_absolute();
    if nearby.is_none() && is_elsewhere && at_home.exists() && record.command.contains(&name) {
        return Diagnosis::new(format!(
            "There's no {name} in {}, but there is one in your home folder.",
            paths::friendly(Path::new(&record.cwd))
        ))
        .with_fix(
            "Run it with the one in your home folder",
            vec![replace_word(
                &record.command,
                &name,
                &format!("~/{}", quote(&name)),
            )],
        );
    }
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
            // Letters in the wrong order are a slip. Another number may well be
            // another file.
            let numbers = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
            let same = numbers(&other) == numbers(&wanted);
            if record.command.contains(&name) {
                let diagnosis = diagnosis.with_fix(
                    "Run it with the name corrected",
                    vec![replace_word(&record.command, &name, &quote(&meant))],
                );
                match same {
                    true => diagnosis.a_slip(),
                    false => diagnosis,
                }
            } else {
                diagnosis
            }
        }
        // A slip further up in the path.
        None if mistyped::path_as_it_is(&name, Path::new(&record.cwd), &paths::home_dir())
            .is_some() =>
        {
            let home = paths::home_dir();
            let there =
                mistyped::path_as_it_is(&name, Path::new(&record.cwd), &home).unwrap_or_default();
            Diagnosis::new(format!("There's no {name}, but there is {there}."))
                .with_fix(
                    "Run it with the name corrected",
                    vec![replace_word(&record.command, &name, &quote(&there))],
                )
                .a_slip()
        }
        // A whole path says itself where it would be.
        None if Path::new(&name).is_absolute() => {
            Diagnosis::new(format!("There's no {name} on this computer."))
        }
        None => Diagnosis::new(format!("{name} doesn't exist in {}.", record.cwd)),
    }
}

/// Replace a whole word once, leaving longer words that contain it alone.
pub(super) fn replace_word(command: &str, word: &str, with: &str) -> String {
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

    #[test]
    fn stopping_what_isnt_there_is_no_failure() {
        assert_eq!(
            nothing_to_stop("sudo pkill -f talkos-overlay", Some(1)).as_deref(),
            Some("talkos-overlay wasn't running, so there was nothing to stop.")
        );
        assert_eq!(nothing_to_stop("pkill x", Some(2)), None);
        assert_eq!(nothing_to_stop("pkill", Some(1)), None);
        assert_eq!(nothing_to_stop("grep x y", Some(1)), None);
    }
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
        diagnose(&record, &programs, &Situation::default(), &BashRunner)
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
        let found = diagnose(&record, &BTreeSet::new(), &Situation::default(), &runner).unwrap();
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
            diagnose(
                &record,
                &BTreeSet::new(),
                &Situation::default(),
                &DryRunner::default(),
            )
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
        let found = diagnose(
            &record,
            &BTreeSet::new(),
            &Situation::default(),
            &DryRunner::default(),
        )
        .unwrap();
        assert!(found.fix.is_none());
    }

    #[test]
    fn administrator_rights_are_explained_by_who_is_asking() {
        let as_a = |admin| Situation {
            admin,
            ..Situation::default()
        };
        let ask = |command: &str, admin| needs_admin(command, &as_a(admin));
        let normal = ask("apt install vlc", Admin::CanAsk);
        assert!(normal.meaning.contains("didn't use them"));
        assert_eq!(fix(&normal), ["sudo apt install vlc"]);
        assert!(ask("echo x | tee /etc/hosts", Admin::CanAsk).fix.is_none());
        assert!(ask("sudo echo x > /etc/hosts", Admin::CanAsk)
            .meaning
            .contains("not the > part"));
        let guest = ask("apt install vlc", Admin::No);
        assert!(guest.fix.is_none() && guest.meaning.contains("doesn't have them"));
        assert!(ask("rm /x", Admin::Root).fix.is_none());
    }

    #[test]
    fn windows_habits_are_understood() {
        let found = real("ipconfig", Path::new("/"));
        assert!(found.meaning.contains("Windows command"));
        assert_eq!(fix(&found), ["ip address"]);
        let found = real("Get-ChildItem -Recurse", Path::new("/"));
        assert!(found.meaning.contains("Here it's ls"));
        assert!(found.fix.is_none());
        assert!(real("del notes.txt", Path::new("/")).fix.is_none());
    }

    #[test]
    fn scripts_for_another_shell_or_system() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("windows.sh", "echo hi\r\nls\r\nfrobnicate\r\n");
        let found = real("bash windows.sh", dir.path());
        assert!(found.meaning.contains("saved on Windows"), "{found:?}");
        assert_eq!(
            fix(&found),
            ["sed -i 's/\\r$//' windows.sh", "bash windows.sh"]
        );
        write("modern.sh", "if [[ a == b ]]; then echo; fi\nfalse\n");
        let found = real("sh modern.sh", dir.path());
        assert_eq!(fix(&found), ["bash modern.sh"]);
        write("other", "\x7fELF\x02\x01\x01garbage");
        let found = real("chmod +x other && ./other", dir.path());
        assert!(
            found.meaning.contains("another kind of processor"),
            "{found:?}"
        );
    }

    #[test]
    fn a_mistyped_option_is_corrected() {
        let found = real("ls --recurisve", Path::new("/etc/apt"));
        assert_eq!(fix(&found), ["ls --recursive"]);
        assert!(real("ls --frobnicate", Path::new("/"))
            .meaning
            .contains("no option --frobnicate"));
    }

    #[test]
    fn reads_the_errors_of_both_ubuntus() {
        // The first of each pair is 24.04, the second 26.04.
        let told = |command: &str, error: &str| {
            let outcome = Outcome {
                exit_code: Some(1),
                stderr: error.into(),
                ..Outcome::default()
            };
            let record = Record::new(command, Path::new("/tmp"), &outcome);
            diagnose(
                &record,
                &Default::default(),
                &Situation::default(),
                &BashRunner,
            )
            .expect(error)
        };
        for error in [
            "sort: unrecognized option '--revrse'\nTry 'sort --help' for more information.",
            "error: unexpected argument '--revrse' found\n\ntip: a similar argument exists: \
             '--reverse'\n\nUsage: sort [OPTION]... [FILE]...",
        ] {
            assert_eq!(fix(&told("sort --revrse a", error)), ["sort --reverse a"]);
        }
        for error in [
            "cp: -r not specified; omitting directory '/etc'",
            "cp: omitting directory '/etc'",
        ] {
            assert_eq!(fix(&told("cp /etc x", error)), ["cp -r /etc x"]);
        }
        for error in [
            "mkdir: cannot create directory '/x/y': No such file or directory",
            "mkdir: No such file or directory",
        ] {
            assert_eq!(fix(&told("mkdir /x/y", error)), ["mkdir -p /x/y"]);
        }
        assert!(told("rm a", "rm: cannot remove 'a': Is a directory")
            .fix
            .is_none());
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
