// ============================================================================
// File: talkos-core/src/core/assistant/diagnose.rs
// Module: Diagnose (reading errors)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads common errors without a model.
//
//   - Why: most failures at a command line are one of a few dozen, and their
//     messages are precise. Recognising them is instant, works offline and
//     is never made up, so it comes before any model.
//   - Fixes: where the remedy is clear, the diagnosis carries a plan the
//     user can approve on the spot.
//   - Safe: text from an error message can come from anywhere. A word of it
//     goes into a command only after a check or in quotes.
//   - How it fits in: the assistant calls `diagnose` with the record of a
//     command that failed. `None` means that something else has to explain
//     it, or that `plain_facts` says what there is.
//   - Limits: it reads the English messages of programs.
// ============================================================================

use super::bash_or_talk;
use super::mistyped;
use crate::core::exec::journal::{Record, NO_PASSWORD};
use crate::core::exec::mistakes::known_mistake;
use crate::core::exec::packages::without_noise;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::runner::Runner;
use crate::core::exec::situation::{Admin, Place, Situation};
use crate::core::exec::their_shell::{self, Theirs};
use crate::core::paths;
use crate::core::text::{edit_distance, is_typo_of, shorten};
use crate::t;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ============================================================================
// Public API: Diagnosis
// ============================================================================

/// What went wrong with a command, and what may put it right.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagnosis {
    /// What went wrong, in plain words.
    pub meaning: String,
    pub fix: Option<Plan>,
    /// The fix is what was typed, with a slip of the finger put right.
    pub is_a_slip: bool,
}

impl Diagnosis {
    /// Returns the same diagnosis, marked as a slip of the finger.
    fn a_slip(self) -> Self {
        Self {
            is_a_slip: true,
            ..self
        }
    }

    /// Returns a diagnosis with an explanation and no fix, for other files of
    /// the assistant.
    pub(super) fn unfixed(meaning: String) -> Self {
        Self::new(meaning)
    }

    /// Returns a diagnosis that only has an explanation.
    fn new(meaning: impl Into<String>) -> Self {
        Self {
            meaning: meaning.into(),
            fix: None,
            is_a_slip: false,
        }
    }

    /// Adds a plan that puts it right. `summary` says what the plan does, and
    /// `commands` run one after the other.
    fn with_fix(mut self, summary: &str, commands: Vec<String>) -> Self {
        self.fix = Some(Plan::new(summary, commands));
        self
    }
}

/// The folders with programs, and when something last came or went there.
type Places = Vec<(PathBuf, Option<std::time::SystemTime>)>;

/// What was found in those folders, the user's own short names, and all names
/// together.
type All = (Places, Arc<Theirs>, Arc<BTreeSet<String>>);

// ============================================================================
// Public API: Known Programs
// ============================================================================

/// Returns the name of every program that can be started by name.
///
/// One sentence asks for them many times, so the folders are only read again
/// when something in them changed. An Arc is a shared pointer, so callers get
/// the same list without a copy of it.
pub fn programs() -> Arc<BTreeSet<String>> {
    static LAST: Mutex<Option<All>> = Mutex::new(None);
    let theirs = their_shell::theirs();
    let path = their_shell::path();
    let places: Places = std::env::split_paths(&path)
        .map(|folder| {
            let changed = folder.metadata().and_then(|m| m.modified()).ok();
            (folder, changed)
        })
        .collect();
    // If another thread failed while it held the lock, the list is used all the
    // same. At worst it is read again.
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let same = |(before, names, _): &&All| *before == places && Arc::ptr_eq(names, &theirs);
    if let Some((_, _, all)) = last.as_ref().filter(same) {
        return all.clone();
    }
    let entries = places
        .iter()
        .filter_map(|(folder, _)| std::fs::read_dir(folder).ok());
    let names = entries.flatten().flatten().map(|entry| entry.file_name());
    let short = theirs.short_names().into_iter().map(str::to_string);
    let all = names.map(|name| name.to_string_lossy().into_owned());
    let all = all.chain(short);
    let all: Arc<BTreeSet<String>> = Arc::new(all.collect());
    *last = Some((places, theirs, all.clone()));
    all
}

/// Returns where the program with this name is, or None. The first folder that
/// has it wins, as in Bash.
pub fn program_file(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&their_shell::path())
        .map(|folder| folder.join(name))
        .find(|file| file.is_file())
}

// ============================================================================
// Public API: What Went Wrong
// ============================================================================

/// Recognises what went wrong. None when the error is not a known one.
///
/// `record` is the command that failed with what it printed, `programs` are the
/// names of all programs here, `situation` says who and where the user is, and
/// `runner` can look something up.
///
/// The checks stand in a fixed order: precise messages before general ones,
/// because many errors also contain words like "no such file".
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
            Diagnosis::new(t!("diagnose.it_was_still_waiting_for_your"))
                .with_fix(t!("diagnose.run_it_again"), vec![command.to_string()]),
        );
    }
    if record.timed_out {
        return Some(Diagnosis::new(t!("diagnose.it_was_still_going_after_an")));
    }
    if let Some(found) = wrong_shell(record, &output, &lower) {
        return Some(found);
    }
    if record.exit_code == Some(127) || has("command not found") {
        return Some(missing_program(record, &output, programs, runner));
    }
    if has("could not get lock") || has("unable to acquire the dpkg") {
        return Some(Diagnosis::new(t!(
            "diagnose.another_install_or_update_is_running"
        )));
    }
    if let Some(package) = after(&output, "Unable to locate package ") {
        return Some(
            Diagnosis::new(t!(
                "diagnose.the_list_of_programs_on_this",
                package = package
            ))
            .with_fix(
                t!("diagnose.refresh_the_package_list_and_try"),
                vec!["sudo apt-get update".into(), command.into()],
            ),
        );
    }
    if let Some(there) = command
        .strip_prefix("test ! -e ")
        .filter(|_| output.trim().is_empty())
    {
        let there = there.split(" && ").next().unwrap_or(there);
        return Some(Diagnosis::new(t!(
            "diagnose.theres_already_a_and_i_dont",
            there = there
        )));
    }
    if has("are you root") || has("must be run as root") || has("superuser privileges") {
        return Some(needs_admin(command, situation));
    }
    if has("is not in the sudoers file") || has("may not run sudo") {
        return Some(Diagnosis::new(t!(
            "diagnose.this_account_isnt_allowed_to_act"
        )));
    }
    if has("incorrect password attempt") || has("incorrect authentication attempt") {
        return Some(Diagnosis::new(t!(
            "diagnose.that_password_wasnt_right_so_it"
        )));
    }
    if has("authentication required but not attempted") || has("no password was provided") {
        return Some(Diagnosis::new(t!(
            "diagnose.it_needed_your_password_and_didnt"
        )));
    }
    if has("a terminal is required to") {
        return Some(Diagnosis::new(t!(
            "diagnose.it_needs_your_password_and_had"
        )));
    }
    if has("not been booted with systemd") || has("failed to connect to bus") {
        return Some(Diagnosis::new(match situation.place {
            Place::Container(_) => {
                t!("diagnose.this_is_a_container_and_containers")
            }
            _ => {
                t!("diagnose.the_service_manager_cant_be_reached")
            }
        }));
    }
    if let Some(unit) =
        after(&output, "Unit ").filter(|_| has("could not be found") || has("not found"))
    {
        return Some(Diagnosis::new(t!(
            "diagnose.theres_no_service_called_on_this",
            trim_end_matches = unit.trim_end_matches(".service")
        )));
    }
    if has("cannot open display")
        || has("could not connect to display")
        || has("no protocol specified")
    {
        return Some(Diagnosis::new(
            if situation.remote || situation.desktop.is_empty() {
                t!("diagnose.that_program_opens_a_window_and")
            } else {
                t!("diagnose.that_program_opens_a_window_but")
            },
        ));
    }
    if has("exec format error") {
        return Some(Diagnosis::new(t!(
            "diagnose.that_program_was_built_for_another",
            system = situation.system,
            processor = situation.processor
        )));
    }
    if has("read-only file system") {
        let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        return Some(Diagnosis::new(why_only_read(&output, &mounts)));
    }
    if let Some((wrong, right)) = mistyped::wrong_word(command, &output) {
        return Some(
            Diagnosis::new(t!(
                "diagnose.it_doesnt_know_i_think_you",
                wrong = wrong,
                right = right
            ))
            .with_fix(
                t!("diagnose.run_it_with_that_word_corrected"),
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
            Diagnosis::new(t!("diagnose.thats_a_folder_and_cp_only")).with_fix(
                t!("diagnose.copy_the_whole_folder"),
                vec![replace_word(&record.command, "cp", "cp -r")],
            ),
        );
    }
    if has("is a directory") && has("rm: cannot remove") {
        return Some(Diagnosis::new(t!("diagnose.thats_a_folder_and_rm_only")));
    }
    if has("no such file or directory") && has("mkdir:") {
        return Some(
            Diagnosis::new(t!("diagnose.the_folder_it_should_go_in")).with_fix(
                t!("diagnose.make_the_folders_above_it_too"),
                vec![replace_word(&record.command, "mkdir", "mkdir -p")],
            ),
        );
    }
    if has("permission denied") || has("operation not permitted") {
        return Some(permission(record, situation));
    }
    if has("no space left on device") {
        return Some(Diagnosis::new(t!("diagnose.the_disk_is_full_ask_me")));
    }
    if has("address already in use") {
        return Some(Diagnosis::new(t!(
            "diagnose.another_program_is_already_using_that"
        )));
    }
    if has("could not resolve host")
        || has("temporary failure in name resolution")
        || has("network is unreachable")
        || has("name or service not known")
    {
        return Some(Diagnosis::new(t!(
            "diagnose.it_couldnt_reach_the_internet_check"
        )));
    }
    if has("connection refused") {
        return Some(Diagnosis::new(t!(
            "diagnose.nothing_is_listening_at_that_address"
        )));
    }
    if has("has no upstream branch") {
        let branch = after(&output, "git push --set-upstream origin ");
        let diagnosis = Diagnosis::new(t!("diagnose.this_branch_isnt_on_the_server"));
        return Some(match branch.filter(|b| plain_name(b)) {
            Some(branch) => diagnosis.with_fix(
                t!("diagnose.push_the_branch_and_remember_where"),
                vec![format!("git push --set-upstream origin {branch}")],
            ),
            None => diagnosis,
        });
    }
    if has("not a git repository") {
        return Some(Diagnosis::new(t!(
            "diagnose.isnt_a_git_project_go_to",
            cwd = record.cwd
        )));
    }
    if has("could not find `cargo.toml`") {
        return Some(Diagnosis::new(t!(
            "diagnose.theres_no_rust_project_in_go",
            cwd = record.cwd
        )));
    }
    if let Some(module) = between(&output, t!("diagnose.no_module_named"), "'") {
        let diagnosis = Diagnosis::new(t!(
            "diagnose.python_cant_find_a_library_called",
            module = module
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
                &t!("diagnose.install_it_as", package = package),
                vec![format!("sudo apt-get install -y {package}"), command.into()],
            )
        } else {
            diagnosis
        });
    }
    if has("externally-managed-environment") {
        return Some(
            Diagnosis::new(t!("diagnose.the_system_protects_its_own_python")).with_fix(
                t!("diagnose.create_a_virtual_environment_in_this"),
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
        return Some(Diagnosis::new(t!("diagnose.that_name_is_a_folder_and")));
    }
    if has("directory not empty") {
        return Some(Diagnosis::new(t!(
            "diagnose.the_folder_still_has_things_in"
        )));
    }
    if has("file exists") {
        return Some(Diagnosis::new(t!(
            "diagnose.something_with_that_name_is_already"
        )));
    }
    match record.exit_code {
        Some(137) => Some(Diagnosis::new(t!(
            "diagnose.it_was_killed_from_outside_running"
        ))),
        Some(139) => Some(Diagnosis::new(t!(
            "diagnose.the_program_crashed_because_of_a"
        ))),
        Some(130) => Some(Diagnosis::new(t!(
            "diagnose.it_was_interrupted_usually_with_ctrl"
        ))),
        _ => super::what_file_it_is::why_not(record).map(Diagnosis::new),
    }
}

/// Returns the facts as they are: how the command ended and the last thing it
/// said. For when nothing is recognised and there is no model.
pub fn plain_facts(record: &Record) -> String {
    plain_facts_of(record, &record.command)
}

/// The same for `part`, the part of a longer command that it ended at.
pub fn plain_facts_of(record: &Record, part: &str) -> String {
    let said = [&record.stderr_tail, &record.stdout_tail]
        .iter()
        .find_map(|text| {
            let text = without_noise(text);
            let line = text.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
            Some(shorten(line, 200))
        });
    let ended = match record.exit_code {
        Some(code) => t!("diagnose.stopped_with_exit_code", part = part, code = code),
        None => t!("diagnose.was_cut_short", part = part),
    };
    match said {
        Some(line) => t!(
            "diagnose.the_last_thing_it_said_was",
            ended = ended,
            trim_end_matches = line.trim_end_matches('.')
        ),
        None => t!("diagnose.it_didnt_say_why", ended = ended),
    }
}

/// Returns what to say when there was nothing to stop, or None if that is not
/// the case. "pkill firefox" ends with 1 then, which is what was wanted.
pub fn nothing_to_stop(part: &str, exit_code: Option<i32>) -> Option<String> {
    let words: Vec<&str> = part
        .split_whitespace()
        .skip_while(|w| *w == "sudo")
        .collect();
    if !matches!(words.first(), Some(&"pkill" | &"killall")) || exit_code != Some(1) {
        return None;
    }
    let name = words[1..].last().filter(|w| !w.starts_with('-'))?;
    Some(t!(
        "diagnose.wasnt_running_so_there_was_nothing",
        name = name
    ))
}

/// Returns what the exit code of `part` means when it is an answer, or None.
///
/// Some programs answer with their exit code: grep ends with 1 when nothing
/// matched, diff when two files differ. That is what was asked, no failure.
/// Real trouble has another code or prints a complaint, and stays a failure.
pub fn an_answer(part: &str, exit_code: Option<i32>, stderr: &str) -> Option<&'static str> {
    // The last of a pipe decides.
    let part = part.rsplit(" | ").next().unwrap_or(part);
    let words: Vec<&str> = part
        .split_whitespace()
        .skip_while(|w| *w == "sudo" || w.contains('=') && !w.starts_with('-'))
        .collect();
    let program = words.first()?.rsplit('/').next()?;
    let has = |word: &str| words[1..].contains(&word);
    let code = exit_code?;
    if (program, code) == ("crontab", 1) && has("-l") && stderr.contains("no crontab for") {
        return Some(t!("diagnose.no_plans_in_crontab"));
    }
    // Anything it complains about is more than an answer.
    if !stderr.trim().is_empty() {
        return None;
    }
    Some(match (program, code) {
        ("grep" | "egrep" | "fgrep" | "zgrep" | "rg", 1) => t!("diagnose.nothing_matches"),
        ("git", 1) if has("grep") => t!("diagnose.nothing_matches"),
        ("diff" | "cmp" | "colordiff", 1) => t!("diagnose.they_differ"),
        ("git", 1) if has("diff") => t!("diagnose.they_differ"),
        ("pgrep" | "pidof", 1) => t!("diagnose.nothing_like_that_runs"),
        ("fuser" | "lsof", 1) => t!("diagnose.nothing_uses_that"),
        ("which", 1) => t!("diagnose.no_such_program_here"),
        ("command" | "type", 1) if has("-v") || has("-p") => t!("diagnose.no_such_program_here"),
        ("apt" | "dpkg" | "dpkg-query", 1) if has("list") || has("-l") => {
            t!("diagnose.nothing_matches")
        }
        ("systemctl", 3) if has("is-active") || has("status") => t!("diagnose.it_isnt_running"),
        ("systemctl", 1) if has("is-enabled") => t!("diagnose.it_doesnt_start_by_itself"),
        _ => return None,
    })
}

/// Returns the places in source code that an error message points at, as the
/// file and the line, each one once.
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
        } else if let Some(file) = between(line, t!("diagnose.file"), "\"") {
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

// ============================================================================
// Internal Helpers: One Kind of Error Each
// ============================================================================

/// Explains that a program isn't there. The fix is the name that was meant, or
/// to install the package that has it.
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
        return Diagnosis::new(t!(
            "diagnose.theres_no_program_called_i_think",
            name = name,
            meant = meant
        ))
        .with_fix(
            t!("diagnose.run_it_with_the_name_corrected"),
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
            return Diagnosis::new(t!(
                "diagnose.isnt_installed_yet_it_comes_with",
                name = name,
                package = package
            ))
            .with_fix(
                &t!("diagnose.install_then_try_again", package = package),
                vec![
                    format!("sudo apt-get install -y {package}"),
                    record.command.clone(),
                ],
            );
        }
    }
    Diagnosis::new(t!("diagnose.theres_no_program_called_on_this", name = name))
}

/// Explains that something wasn't allowed. A script that isn't marked as a
/// program gets that mark, and all else needs administrator rights.
fn permission(record: &Record, situation: &Situation) -> Diagnosis {
    let first = record.command.split_whitespace().next().unwrap_or_default();
    let script = Path::new(&record.cwd).join(first);
    if first.contains('/') && script.is_file() && !is_executable(&script) {
        return Diagnosis::new(t!("diagnose.isnt_marked_as_a_program_yet", first = first))
            .with_fix(
                t!("diagnose.mark_it_as_a_program_and"),
                vec![format!("chmod +x {}", quote(first)), record.command.clone()],
            );
    }
    needs_admin(&record.command, situation)
}

/// Explains that a command needs administrator rights. What it says and whether
/// it offers sudo depends on the rights that the user has.
fn needs_admin(command: &str, situation: &Situation) -> Diagnosis {
    if command.trim_start().starts_with("sudo ") {
        return Diagnosis::new(if command.contains('>') {
            t!("diagnose.sudo_covers_the_program_but_not")
        } else {
            t!("diagnose.it_was_refused_even_with_administrator")
        });
    }
    match situation.admin {
        Admin::Root => Diagnosis::new(t!("diagnose.it_was_refused_even_though_youre")),
        Admin::No | Admin::NoSudo => {
            Diagnosis::new(t!("diagnose.that_needs_administrator_rights_and_this"))
        }
        Admin::CanAsk => {
            let diagnosis = Diagnosis::new(t!("diagnose.that_needs_administrator_rights_you_have"));
            // `sudo a | b` would only raise the first part, so offer it for
            // simple commands and leave the rest to the user.
            if command.contains(['|', '&', ';', '>', '<', '`', '$', '\n']) {
                diagnosis
            } else {
                diagnosis.with_fix(
                    t!("diagnose.run_it_again_as_administrator"),
                    vec![format!("sudo {}", command.trim())],
                )
            }
        }
    }
}

/// Recognises the right command in the wrong shell: Windows habits, Windows
/// files, or Bash code run by something that isn't Bash. None if it's neither.
/// `lower` is `output` in small letters.
fn wrong_shell(record: &Record, output: &str, lower: &str) -> Option<Diagnosis> {
    let mut words = record.command.split_whitespace();
    let first = words.next()?;
    if output.contains("\\r': command not found")
        || lower.contains("^m: bad interpreter")
        || (lower.contains("bad interpreter") && output.contains('\r'))
    {
        let diagnosis = Diagnosis::new(t!("diagnose.that_script_was_saved_on_windows"));
        let script = if ["bash", "sh", "."].contains(&first) {
            words.next()?
        } else {
            first
        };
        return Some(if Path::new(&record.cwd).join(script).is_file() {
            let name = quote(script);
            diagnosis.with_fix(
                t!("diagnose.take_the_windows_line_endings_out"),
                vec![format!("sed -i 's/\\r$//' {name}"), record.command.clone()],
            )
        } else {
            diagnosis
        });
    }
    let missing = record.exit_code == Some(127) || lower.contains("command not found");
    if missing {
        if let Some(here) = from_windows(first) {
            let diagnosis = Diagnosis::new(t!(
                "diagnose.is_a_windows_command_and_this",
                first = first,
                here = here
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
                    diagnosis.with_fix(t!("diagnose.run_the_linux_version"), vec![command])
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
        let diagnosis = Diagnosis::new(t!("diagnose.that_script_is_written_for_bash"));
        return Some(match record.command.strip_prefix("sh ") {
            Some(rest) => diagnosis.with_fix(
                t!("diagnose.run_it_with_bash"),
                vec![format!("bash {rest}")],
            ),
            None => diagnosis,
        });
    }
    None
}

/// Returns what a Windows or PowerShell command is called here, or None if
/// `name` is no such command.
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

/// Explains that a program doesn't know an option, as in "unrecognized option
/// '--colour'", and finds the one that was meant. None for any other error.
///
/// The one that was meant comes from the message itself or from the program's
/// own help. Only programs in HAS_HELP are started for that.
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
        Diagnosis::new(t!(
            "diagnose.has_no_option_i_think_you",
            program = program,
            option = option,
            meant = meant
        ))
        .with_fix(
            t!("diagnose.run_it_with_the_option_corrected"),
            vec![record.command.replacen(&option, meant, 1)],
        )
    };
    if let Some(tip) = quoted("a similar argument exists:") {
        if tip.starts_with("--") && is_typo_of(&option, &tip) {
            return Some(corrected(&tip));
        }
    }
    let diagnosis = Diagnosis::new(t!(
        "diagnose.has_no_option",
        program = program,
        option = option
    ));
    if !option.starts_with("--") || !HAS_HELP.contains(&program.as_str()) {
        return Some(diagnosis);
    }
    let help = runner
        .run(
            &t!("diagnose.help", program = program),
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

/// Returns the file or folder that a command didn't find, as it was typed. None
/// if that wasn't the trouble, or if the command doesn't have that name in it.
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

/// Returns the name in the first line about a file that isn't there, in any of
/// the usual quotes or without them.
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

/// Explains that a file isn't there, and looks for the one that was meant: in
/// the same folder, in the home folder, and further up in the path.
fn missing_file(record: &Record, output: &str) -> Diagnosis {
    let named = missing_in(output);
    let Some(name) = named else {
        return Diagnosis::new(t!("diagnose.a_file_or_folder_it_needs"));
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
        return Diagnosis::new(t!(
            "diagnose.theres_no_in_but_there_is",
            name = name,
            cwd = paths::friendly(Path::new(&record.cwd))
        ))
        .with_fix(
            t!("diagnose.run_it_with_the_one_in"),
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
            let diagnosis = Diagnosis::new(t!(
                "diagnose.theres_no_but_there_is_a",
                name = name,
                other = other
            ));
            // Letters in the wrong order are a slip. Another number may well be
            // another file.
            let numbers = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
            let same = numbers(&other) == numbers(&wanted);
            if record.command.contains(&name) {
                let diagnosis = diagnosis.with_fix(
                    t!("diagnose.run_it_with_the_name_corrected"),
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
            Diagnosis::new(t!(
                "diagnose.theres_no_but_there_is",
                name = name,
                there = there
            ))
            .with_fix(
                t!("diagnose.run_it_with_the_name_corrected"),
                vec![replace_word(&record.command, &name, &quote(&there))],
            )
            .a_slip()
        }
        // The drive or the shared folder that it is on isn't there.
        None if not_connected(Path::new(&name)).is_some() => {
            let place = not_connected(Path::new(&name)).unwrap_or_default();
            Diagnosis::new(t!(
                "diagnose.isnt_connected",
                place = paths::friendly(&place),
                name = path.file_name().unwrap_or_default().to_string_lossy()
            ))
        }
        // A whole path says itself where it would be.
        None if Path::new(&name).is_absolute() => {
            Diagnosis::new(t!("diagnose.theres_no_on_this_computer", name = name))
        }
        None => Diagnosis::new(t!(
            "diagnose.doesnt_exist_in",
            name = name,
            cwd = record.cwd
        )),
    }
}

/// Returns the place where a drive or a shared folder should hang above `path`,
/// if nothing hangs there now. None for any other path.
fn not_connected(path: &Path) -> Option<PathBuf> {
    // How many parts of the path lead to the place, with the first "/" as one.
    let depth = [
        ("/run/media", 5),
        ("/media", 4),
        ("/mnt/hgfs", 4),
        ("/mnt", 3),
    ];
    let (_, depth) = depth.iter().find(|(top, _)| path.starts_with(top))?;
    let mut parts = path.components();
    let place: PathBuf = parts.by_ref().take(*depth).collect();
    // Only a place above the file says something about it.
    let above = place != path && parts.next().is_some();
    let empty = || std::fs::read_dir(&place).is_ok_and(|mut all| all.next().is_none());
    (above && (!place.exists() || empty())).then_some(place)
}

/// Returns `command` with the first whole `word` replaced by `with`. Longer
/// words that contain it are left alone.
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

// ============================================================================
// Internal Helpers: Small Tools
// ============================================================================

/// Returns whether `name` has only letters, digits and a few signs, and doesn't
/// begin like an option. Then it's safe to put in a command as it is.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.+/".contains(c))
}

/// Returns the word that follows `marker` in `text`, or None.
fn after(text: &str, marker: &str) -> Option<String> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let word: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    (!word.is_empty()).then_some(word)
}

/// Returns the text between the first `open` and the next `close`, or None.
fn between(text: &str, open: &str, close: &str) -> Option<String> {
    let rest = &text[text.find(open)? + open.len()..];
    Some(rest[..rest.find(close)?].to_string())
}

/// Returns whether the file at `path` is marked as a program for anyone.
#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

/// Other systems have no such mark, so here every file counts as a program.
#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    true
}

/// Explains why a place can't be changed: what is mounted there, and what that
/// is. `output` is the error with the path in it, and `mounts` the text of
/// /proc/mounts.
fn why_only_read(output: &str, mounts: &str) -> String {
    let path = output
        .split(['\'', '"', '\u{2018}', '\u{2019}', ' ', ':'])
        .find(|part| part.starts_with('/'));
    let mount = path.and_then(|path| {
        mounts
            .lines()
            .filter_map(|line| {
                let mut parts = line.split(' ');
                let (drive, place) = (parts.next()?, parts.next()?);
                let (kind, with) = (parts.next()?, parts.next()?);
                let only_read = with.split(',').any(|w| w == "ro");
                let inside = std::path::Path::new(path).starts_with(place);
                inside.then_some((place, drive, kind, only_read))
            })
            // A path can lie inside of several places, and the longest is the
            // nearest.
            .max_by_key(|(place, ..)| place.len())
    });
    match mount {
        Some((place, _, "iso9660" | "udf", _)) => {
            t!("diagnose.that_place_is_a_disc", place = place)
        }
        Some((place, _, "squashfs" | "erofs", _)) => {
            t!("diagnose.that_place_is_a_package", place = place)
        }
        Some((place, drive, _, true)) => {
            t!(
                "diagnose.that_drive_is_read_only",
                place = place,
                drive = drive
            )
        }
        _ => t!("diagnose.that_place_can_only_be_read").to_string(),
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A path on a drive that isn't there gives the place of the drive.
    #[test]
    fn a_drive_that_isnt_there_is_the_cause() {
        for (path, place) in [
            ("/mnt/hgfs/nowhere/setup.deb", Some("/mnt/hgfs/nowhere")),
            ("/media/sam/Nowhere/a/b.txt", Some("/media/sam/Nowhere")),
            ("/run/media/sam/Nowhere/b", Some("/run/media/sam/Nowhere")),
            ("/mnt/nowhere", None),
            ("/home/sam/notes.txt", None),
        ] {
            let found = not_connected(Path::new(path));
            assert_eq!(found.as_deref(), place.map(Path::new), "{path}");
        }
    }

    /// Stopping a program that doesn't run is no failure, and other errors stay
    /// one.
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

    /// An exit code that is only an answer is no failure, and one for real
    /// trouble is.
    #[test]
    fn an_answer_in_an_exit_code_is_no_failure() {
        for (part, code) in [
            ("grep -r owl notes", 1),
            ("ls | grep -c owl", 1),
            ("LC_ALL=C sudo grep owl /etc/hosts", 1),
            ("diff a.txt b.txt", 1),
            ("/usr/bin/cmp a b", 1),
            ("pgrep krita", 1),
            ("which krita", 1),
            ("command -v krita", 1),
            ("systemctl is-active cups", 3),
            ("systemctl status cups", 3),
            ("systemctl is-enabled cups", 1),
        ] {
            assert!(an_answer(part, Some(code), "").is_some(), "{part}");
        }
        let none = "no crontab for sam\n";
        assert!(an_answer("crontab -l", Some(1), none).is_some());
        for (part, code, said) in [
            (
                "grep -r owl notes",
                2,
                "grep: notes: No such file or directory",
            ),
            ("grep owl | wc -l", 1, ""),
            (
                "diff a.txt b.txt",
                2,
                "diff: b.txt: No such file or directory",
            ),
            (
                "systemctl status owl",
                4,
                "Unit owl.service could not be found.",
            ),
            ("systemctl start cups", 1, "Job failed."),
            ("crontab -l", 1, "you are not allowed to use this program"),
            ("crontab plan", 1, "no crontab for sam"),
            ("make", 1, ""),
        ] {
            assert_eq!(an_answer(part, Some(code), said), None, "{part}");
        }
    }
    use crate::core::exec::runner::{BashRunner, DryRunner, Outcome};

    /// Runs something real and returns the diagnosis of the real error.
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

    /// Returns the commands of the fix. The test fails if there is none.
    fn fix(diagnosis: &Diagnosis) -> Vec<String> {
        diagnosis.fix.clone().expect("a fix").commands
    }

    /// A slip in the name of a program is corrected, also in the middle of a
    /// pipe.
    #[test]
    fn a_mistyped_program_is_corrected() {
        let found = real("gti status", Path::new("/"));
        assert!(found.meaning.contains("you meant git"));
        assert_eq!(fix(&found), ["git status"]);
        let found = real("true | gerp x", Path::new("/"));
        assert_eq!(fix(&found), ["true | grep x"]);
    }

    /// A program that isn't there is offered with the package that Ubuntu's
    /// index names.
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

    /// A slip in the name of a file is corrected from what is in the folder.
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

    /// A script that isn't marked as a program gets the mark and runs again.
    #[test]
    fn a_script_without_its_mark_gets_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("run.sh"), "#!/bin/sh\necho ok\n").unwrap();
        let found = real("./run.sh", dir.path());
        assert_eq!(fix(&found), ["chmod +x ./run.sh", "./run.sh"]);
    }

    /// Common error messages are recognised, and unknown ones are not.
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

    /// A command hidden in an error message never gets into a fix.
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

    /// The explanation and the offer of sudo fit the rights that the user has.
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

    /// Windows commands are explained, and only harmless ones without options
    /// are translated.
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

    /// Scripts from Windows, for Bash and for another processor are told apart.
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

    /// A slip in an option is corrected, and an unknown one is named.
    #[test]
    fn a_mistyped_option_is_corrected() {
        let found = real("ls --recurisve", Path::new("/etc/apt"));
        assert_eq!(fix(&found), ["ls --recursive"]);
        assert!(real("ls --frobnicate", Path::new("/"))
            .meaning
            .contains("no option --frobnicate"));
    }

    /// The messages of Ubuntu 24.04 and 26.04 give the same fix.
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

    /// The file and the line are found in the errors of Rust, gcc and Python.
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

    /// The reason why a place can only be read is found in the list of mounts.
    #[test]
    fn a_place_that_only_reads_is_looked_up() {
        let mounts = "/dev/sda2 / ext4 rw,relatime 0 0\n\
            /dev/loop3 /snap/core/1 squashfs ro,nodev 0 0\n\
            /dev/sr0 /media/disc iso9660 ro 0 0\n\
            /dev/sdb1 /mnt/old ext4 ro,relatime 0 0\n";
        for (place, says) in [
            ("/snap/core/1/x", "package"),
            ("/media/disc/x", "disc"),
            ("/mnt/old/x", "/dev/sdb1"),
            ("/etc/x", "can only be read right now"),
        ] {
            let output = format!("touch: cannot touch '{place}': read-only file system");
            let why = why_only_read(&output, mounts);
            assert!(why.contains(says), "{place}: {why}");
        }
    }
}

// END OF FILE
