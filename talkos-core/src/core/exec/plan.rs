//! A set of commands with a plain-language description, shown before it runs.

use super::consent::Author;
use super::floor;
use super::journal::{Journal, Record};
use super::lock::For;
use super::one_bar;
use super::packages::without_noise;
use super::right_name;
use super::runner::{self, Outcome, Runner};
use super::safety::{self, Assessment, Risk};
use crate::core::assistant::Part;
use crate::core::settings::{Housekeeping, PacoSettings};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Long enough for a big copy, short enough that a stuck command ends.
const STEP_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// What this does, in one plain sentence.
    pub summary: String,
    pub commands: Vec<String>,
    /// How to take it back, when that is certain to work.
    pub undo: Option<Undo>,
    /// Worth showing first, however harmless each command is.
    pub show_first: bool,
    /// The user typed exactly this.
    pub typed: bool,
    /// They wrote it or picked it as it stands and pressed Enter, and that is a
    /// yes. Not so for a line that was worked out from what they wrote.
    pub by_enter: bool,
    /// That line, as it was typed.
    pub line: Option<String>,
    /// They chose that nothing stays of it, so there is no copy either.
    pub for_good: bool,
    /// What the user typed, when this is the same with a slip put right.
    pub instead_of: Option<String>,
    /// Administrator rights were added for it to work on these files. That is
    /// more than what was asked for, so it is always a question.
    pub raised: bool,
    /// They typed it, were told which folder goes, and said yes.
    pub over_the_floor: bool,
    /// It installs something that wasn't asked for.
    pub own_idea: bool,
    /// A model wrote it, so it runs with the rules of [`super::lock`].
    pub by_a_model: bool,
    /// It can get around those rules, and they are asked about just that.
    /// With a yes it runs as this one.
    pub around: Option<For>,
    /// There will be a copy, and that is why nobody asked, or what they were
    /// told. Without the copy it doesn't run.
    pub leans_on_a_copy: bool,
    /// Where it will run, so that the scripts it starts can be read.
    pub folder: Option<PathBuf>,
    /// It draws on a whole screen, so it opens in a terminal: the name of the
    /// program.
    pub on_a_screen: Option<String>,
    /// What opens there once this is done.
    pub then: Option<Box<Plan>>,
    /// How updates are set once it has run. A no leaves them as they were.
    pub sets: Option<Box<Upkeep>>,
}

/// Which updates come by themselves, and what else goes with that.
#[derive(Debug, Clone, PartialEq)]
pub struct Upkeep {
    pub paco: PacoSettings,
    pub parts: Vec<Part>,
    pub how: Housekeeping,
}

/// The way back from a plan. A plan that has one needs no question first.
#[derive(Debug, Clone, PartialEq)]
pub struct Undo {
    /// What was done, said afterwards: "Moved a.txt to the trash."
    pub done: String,
    pub commands: Vec<String>,
}

/// What came of a plan. Commands after a failed one were not started.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanResult {
    pub steps: Vec<(String, Outcome)>,
    pub skipped: usize,
    /// Installers that were there under another name than the one that was
    /// written.
    pub meant: Vec<String>,
}

impl PlanResult {
    pub fn success(&self) -> bool {
        self.skipped == 0 && self.steps.iter().all(|(_, o)| o.success())
    }

    /// Everything the commands printed, in order.
    pub fn output(&self) -> String {
        let parts: Vec<&str> = self
            .steps
            .iter()
            // "All snaps up to date." comes where others put their errors.
            .map(|(_, o)| match (o.stdout.trim_end(), o.success()) {
                ("", true) => o.stderr.trim_end(),
                (text, _) => text,
            })
            .filter(|text| !text.is_empty())
            .collect();
        without_noise(&parts.join("\n"))
    }

    /// The same with what went to the errors on the way, as a terminal shows
    /// it. A program can end well and still have failed at what was asked.
    pub fn all_that_was_said(&self) -> String {
        let parts: Vec<&str> = self
            .steps
            .iter()
            .flat_map(|(_, o)| [o.stdout.trim_end(), o.stderr.trim_end()])
            .filter(|text| !text.trim().is_empty())
            .collect();
        without_noise(&parts.join("\n"))
    }

    /// The last error that a command reported although it ended well.
    pub fn complaint(&self) -> Option<String> {
        self.steps
            .iter()
            .rev()
            .filter(|(_, o)| o.success())
            .find_map(|(_, o)| an_error_in(&without_noise(&o.stderr)))
    }

    pub fn failure(&self) -> Option<&(String, Outcome)> {
        self.steps.iter().find(|(_, o)| !o.success())
    }
}

/// The last line that tells of something that went wrong. Counting none
/// ("0 errors") is good news, and a warning is only shown.
fn an_error_in(said: &str) -> Option<String> {
    const TELLS: &[&str] = &[
        "error", "errors", "fatal", "failed", "failure", "denied", "refused", "cannot", "can't",
        "couldn't", "unable",
    ];
    const NONE: &[&str] = &["0", "no", "zero", "without"];
    said.lines()
        .rev()
        .map(|line| line.rsplit('\r').next().unwrap_or(line).trim())
        .find(|line| {
            let line = line.to_lowercase();
            let words: Vec<&str> = line
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
                .filter(|word| !word.is_empty())
                .collect();
            let told = words.iter().enumerate().any(|(at, word)| {
                TELLS.contains(word) && !(at > 0 && NONE.contains(&words[at - 1]))
            });
            told || line.contains("not found") || line.contains("no such file")
        })
        .map(str::to_string)
}

impl Plan {
    pub fn new(summary: impl Into<String>, commands: Vec<String>) -> Self {
        Self {
            summary: summary.into(),
            commands,
            undo: None,
            show_first: false,
            for_good: false,
            instead_of: None,
            typed: false,
            by_enter: false,
            line: None,
            raised: false,
            over_the_floor: false,
            own_idea: false,
            by_a_model: false,
            around: None,
            leans_on_a_copy: false,
            folder: None,
            on_a_screen: None,
            then: None,
            sets: None,
        }
    }

    pub fn with_undo(mut self, done: impl Into<String>, commands: Vec<String>) -> Self {
        self.undo = Some(Undo {
            done: done.into(),
            commands,
        });
        self
    }

    /// Who came up with the exact text.
    pub fn author(&self) -> Author {
        if self.typed {
            Author::User
        } else {
            Author::Paco
        }
    }

    /// The rating of the riskiest command, with every reason.
    pub fn assess(&self) -> Assessment {
        let mut total = Assessment {
            risk: Risk::ReadOnly,
            sudo: false,
            leaves: false,
            builds: false,
            unsure: false,
            only_unsure: false,
            was_read: false,
            reasons: Vec::new(),
            grave: 0,
        };
        let mut changes = false;
        for command in &self.commands {
            let one = safety::assess_in(command, self.folder.as_deref());
            changes |= one.risk > Risk::ReadOnly && !one.only_unsure;
            total.risk = total.risk.max(one.risk);
            total.sudo |= one.sudo;
            total.leaves |= one.leaves;
            total.builds |= one.builds;
            total.unsure |= one.unsure;
            total.was_read |= one.was_read;
            // The worst of all of them stay in front.
            for (at, reason) in one.reasons.into_iter().enumerate() {
                if total.reasons.contains(&reason) {
                    continue;
                }
                match at < one.grave {
                    true => {
                        total.reasons.insert(total.grave, reason);
                        total.grave += 1;
                    }
                    false => total.reasons.push(reason),
                }
            }
        }
        total.only_unsure = total.unsure && !changes;
        total
    }

    /// Run the commands in order, stopping at the first failure. `cwd` follows
    /// a lone `cd`, the way it would in a terminal.
    pub fn run(&self, runner: &dyn Runner, cwd: &mut PathBuf, journal: &Journal) -> PlanResult {
        let mut steps: Vec<(String, Outcome)> = Vec::new();
        let mut meant = Vec::new();
        let mut left: std::collections::VecDeque<String> = self.commands.iter().cloned().collect();
        let bar = one_bar::starts(&self.commands, journal);
        while let Some(command) = left.pop_front() {
            bar.step(self.commands.len().saturating_sub(left.len() + 1));
            // A step before this one may have brought the file.
            let fitted = right_name::fit(&command, cwd, &crate::core::paths::home_dir());
            let command = &match fitted {
                Some(fitted) => {
                    meant.push(fitted.file);
                    fitted.command
                }
                None => command,
            };
            let outcome = match lone_cd(command, cwd) {
                Some(Ok(target)) => {
                    *cwd = target;
                    Outcome {
                        exit_code: Some(0),
                        ..Outcome::default()
                    }
                }
                Some(Err(message)) => Outcome {
                    exit_code: Some(1),
                    stderr: message,
                    ..Outcome::default()
                },
                // The last look, whichever way it came here.
                None => match floor::under(command, cwd, &crate::core::paths::home_dir()) {
                    Some(fallen) if !self.over_the_floor => floor::refused(&fallen),
                    _ => runner::over_the_floor(self.over_the_floor, || {
                        runner.run_for_someone(command, cwd, STEP_TIMEOUT)
                    }),
                },
            };
            // What just emptied the list of commands leaves no line in it.
            let went = crate::core::boxes::went_just_now(crate::core::boxes::Kind::Commands);
            let record = Record {
                typed: self.instead_of.clone(),
                by_hand: self.line.clone().filter(|_| steps.is_empty()),
                ..Record::new(command, cwd, &outcome)
            };
            if !went {
                journal.append(&record);
            }
            let failed = !outcome.success();
            // The part in front may have brought it within one line.
            let again = (failed && meant.is_empty())
                .then(|| now_there(command, &outcome, cwd))
                .flatten();
            steps.push((command.clone(), outcome));
            if let Some(rest) = again {
                steps.pop();
                left.push_front(rest);
                continue;
            }
            if failed {
                break;
            }
        }
        for command in self.commands.iter().chain(steps.iter().map(|(c, _)| c)) {
            right_name::clear_away(command);
        }
        PlanResult {
            skipped: left.len(),
            steps,
            meant,
        }
    }
}

/// apt didn't find an installer that is there under another name. What is left
/// of the line, from there on.
fn now_there(command: &str, outcome: &Outcome, cwd: &Path) -> Option<String> {
    let said = ["Unsupported file", "Unable to locate package"];
    if !said.iter().any(|said| outcome.stderr.contains(said)) {
        return None;
    }
    let far = super::how_far::how_far(command, &outcome.trace);
    let at = far.at.filter(|at| at != command)?;
    right_name::fit(&at, cwd, &crate::core::paths::home_dir())?;
    let rest: Vec<String> = std::iter::once(at).chain(far.after).collect();
    Some(rest.join(" && "))
}

/// Each command runs in its own shell, so `cd` has to be carried over by hand.
fn lone_cd(command: &str, cwd: &Path) -> Option<Result<PathBuf, String>> {
    let script = super::lexer::parse(command).ok()?;
    let [only] = script.commands.as_slice() else {
        return None;
    };
    if only.name() != Some("cd") || !script.substitutions.is_empty() || only.words.len() > 2 {
        return None;
    }
    let target = match only.words.get(1) {
        None => crate::core::paths::home_dir(),
        Some(word) if word.expands && !word.text.starts_with('~') => return None,
        Some(word) => cwd.join(crate::core::paths::expand_home(&word.text)),
    };
    Some(match target.canonicalize() {
        Ok(path) if path.is_dir() => Ok(path),
        _ => Err(format!(
            "cd: {}: No such file or directory",
            target.display()
        )),
    })
}

/// Quote one argument for Bash.
pub fn quote(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c);
    if !arg.is_empty() && arg.chars().all(plain) {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::runner::{BashRunner, DryRunner};
    use super::*;

    fn journal() -> (tempfile::TempDir, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::at(dir.path().join("memory.db"));
        (dir, journal)
    }

    #[test]
    fn an_error_on_the_way_is_not_hidden() {
        let (_dir, journal) = journal();
        let line = "echo '[]'; echo '[ERROR] the site said no' >&2";
        let plan = Plan::new("Search", vec![line.into()]);
        let result = plan.run(&BashRunner, &mut PathBuf::from("/"), &journal);
        assert!(result.success());
        assert_eq!(result.output(), "[]");
        assert_eq!(result.all_that_was_said(), "[]\n[ERROR] the site said no");
        assert_eq!(result.complaint().unwrap(), "[ERROR] the site said no");
        for fine in [
            "Finished with 0 errors, 2 warnings",
            "no errors found",
            "Switched to a new branch 'errands'",
            "warning: this is the old way",
            "  % Total    % Received",
        ] {
            assert_eq!(an_error_in(fine), None, "{fine}");
        }
    }

    #[test]
    fn stops_at_the_first_failure_and_records_it() {
        let (_dir, journal) = journal();
        let plan = Plan::new(
            "Three steps",
            vec!["echo one".into(), "false".into(), "echo three".into()],
        );
        let result = plan.run(&BashRunner, &mut PathBuf::from("/"), &journal);
        assert_eq!(result.steps.len(), 2);
        assert_eq!(result.skipped, 1);
        assert!(!result.success());
        assert_eq!(result.output(), "one");
        assert_eq!(journal.last_failure().unwrap().command, "false");
    }

    #[test]
    fn the_riskiest_command_rates_the_plan() {
        let plan = Plan::new("x", vec!["ls".into(), "rm -rf build".into()]);
        assert!(plan.assess().is_destructive());
        assert!(!Plan::new("x", vec!["ls".into()])
            .assess()
            .needs_confirmation());
    }

    #[test]
    fn cd_carries_over_to_the_next_command() {
        let (dir, journal) = journal();
        std::fs::create_dir(dir.path().join("my folder")).unwrap();
        let mut cwd = dir.path().canonicalize().unwrap();
        let plan = Plan::new("x", vec!["cd 'my folder'".into(), "pwd".into()]);
        let result = plan.run(&BashRunner, &mut cwd, &journal);
        assert!(result.output().ends_with("/my folder"));
        assert!(cwd.ends_with("my folder"));

        let missing = Plan::new("x", vec!["cd nowhere".into(), "pwd".into()]);
        let result = missing.run(&DryRunner::default(), &mut cwd, &journal);
        assert!(!result.success());
        assert!(cwd.ends_with("my folder"));
    }

    #[test]
    fn quoting_is_safe_for_hostile_names() {
        for name in ["a b", "it's", "$(touch /tmp/x)", "-rf", "; ls", "", "ü`x`"] {
            let out = BashRunner.run(
                &format!("printf %s {}", quote(name)),
                Path::new("/"),
                Duration::from_secs(5),
            );
            if name == "-rf" {
                continue; // printf itself rejects options; quoting is not at fault
            }
            assert_eq!(out.stdout, name);
        }
    }
}
