// ============================================================================
// File: talkos-core/src/core/exec/how_far.rs
// Module: How Far It Got
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Works out how far a command line got before it failed or was stopped.
//
//   - Why: "Nothing has changed" is only true when nothing ran.
//   - How: Bash writes down each command as it starts it (the trace), and
//     this compares that with what was asked for.
//   - Limit: only a plain list of commands can be told apart. For loops,
//     conditions and functions the answer is empty.
// ============================================================================

use super::lexer;
use super::safety::{self, Risk};
use crate::core::text::shorten;
use crate::t;

/// The parts of a command line, by when they came.
#[derive(Debug, Default, PartialEq)]
pub struct HowFar {
    /// Ran before the one it ended at, and may have changed something.
    pub before: Vec<String>,
    /// Where it ended.
    pub at: Option<String>,
    /// Never started.
    pub after: Vec<String>,
}

/// Compares a command line with its trace and returns which parts ran and which
/// didn't.
///
/// `trace` has one line for each command that Bash started, in order. The
/// answer is empty if the line can't be taken apart, or if nothing in it is
/// known.
pub fn how_far(command: &str, trace: &[String]) -> HowFar {
    let Some(parts) = parts(command) else {
        return HowFar::default();
    };
    let mut started = vec![false; parts.len()];
    let mut last = None;
    // Only the names are compared. In the trace the variables and stars are
    // filled in already, so the rest of the words can differ.
    for line in trace {
        let name = name_in(line);
        // Each part is taken once, the first one that is left. So the second
        // "cp" of a line finds the second part.
        let found = (0..parts.len()).find(|&i| !started[i] && parts[i].name == name);
        if let Some(i) = found {
            started[i] = true;
            last = last.max(Some(i));
        }
    }
    let Some(last) = last else {
        return HowFar::default();
    };
    let shown = |i: &usize| shorten(&parts[*i].text, 70);
    // What only looks changed nothing, so it isn't worth telling.
    let changes = |i: &usize| safety::assess(&parts[*i].text).risk > Risk::ReadOnly;
    HowFar {
        before: (0..last)
            .filter(|&i| started[i])
            .filter(changes)
            .map(|i| shown(&i))
            .collect(),
        at: Some(shown(&last)),
        after: (last + 1..parts.len()).map(|i| shown(&i)).collect(),
    }
}

impl HowFar {
    /// Returns what went through and what never began, to be said after what went
    /// wrong. Empty when there is nothing to tell.
    pub fn around(&self) -> String {
        let mut says = String::new();
        if !self.before.is_empty() {
            says.push_str(&t!(
                "how_far.before_that_went_through",
                before = list(&self.before)
            ));
        }
        if !self.after.is_empty() {
            says.push_str(&t!("how_far.didnt_run", after = list(&self.after)));
        }
        says
    }

    /// Returns what to say when it was stopped while `sudo` still asked for the
    /// password. `command` is named when it isn't known where it was.
    pub fn when_never_begun(&self, command: &str) -> String {
        let at = self.at.clone().unwrap_or_else(|| shorten(command, 70));
        t!(
            "how_far.stopped_was_still_waiting_for_your",
            at = at,
            around = self.around()
        )
    }

    /// Returns what to say when the user stopped it. `command` is named when it
    /// isn't known where it was.
    pub fn when_stopped(&self, command: &str) -> String {
        let at = self.at.clone().unwrap_or_else(|| shorten(command, 70));
        t!(
            "how_far.stopped_was_cut_off_so_it",
            at = at,
            around = self.around()
        )
    }
}

/// Returns the commands as a list for a sentence, each in quotes and with "and"
/// before the last.
fn list(all: &[String]) -> String {
    let quoted: Vec<String> = all.iter().map(|one| format!("\"{one}\"")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => t!("how_far.and", first = first.join(", "), last = last),
    }
}

/// One command of the line.
struct Part {
    /// The program, and for sudo the program after it.
    name: String,
    text: String,
}

/// Takes a command line apart, or returns None if that can't be done.
///
/// Only a plain list can be told apart. In a loop the same command runs many
/// times, and of an "if" one half never does.
fn parts(command: &str) -> Option<Vec<Part>> {
    let script = lexer::parse(command).ok()?;
    let branches = ["if", "for", "while", "until", "select", "function"];
    if script.defines_function || command.split_whitespace().any(|w| branches.contains(&w)) {
        return None;
    }
    let parts = script.commands.iter().map(|one| {
        let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
        let text = words.join(" ");
        Part {
            name: name_in(&text),
            text,
        }
    });
    Some(parts.filter(|part| !part.name.is_empty()).collect())
}

/// Returns the program that a line starts. For sudo it is "sudo" and the
/// program after its options.
fn name_in(line: &str) -> String {
    let mut words = line.split_whitespace();
    let first = words.next().unwrap_or_default();
    if first != "sudo" {
        return first.to_string();
    }
    let next = words.find(|w| !w.starts_with('-')).unwrap_or_default();
    format!("sudo {next}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPDATE: &str = "mountpoint -q /mnt/x || { sudo mkdir -p /mnt/x && sudo mount /mnt/x; }; \
                          cp -v /mnt/x/a.* /tmp/a.deb && sudo apt install /tmp/a.deb && pkill thing";

    /// Makes a trace from lines of text.
    fn trace(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    /// Checks a long line that was stopped in the middle, and the words for it.
    #[test]
    fn says_what_ran_and_what_never_did() {
        let far = how_far(
            UPDATE,
            &trace(&[
                "mountpoint -q /mnt/x",
                "cp -v /mnt/x/a.bin /tmp/a.deb",
                "sudo apt install /tmp/a.deb",
            ]),
        );
        assert_eq!(far.before, ["cp -v /mnt/x/a.* /tmp/a.deb"]);
        assert_eq!(far.at.as_deref(), Some("sudo apt install /tmp/a.deb"));
        assert_eq!(far.after, ["pkill thing"]);
        let says = far.when_stopped(UPDATE);
        assert_eq!(
            says,
            "Stopped. \"sudo apt install /tmp/a.deb\" was cut off, so it may be half done. \
             Before that, \"cp -v /mnt/x/a.* /tmp/a.deb\" went through. \"pkill thing\" didn't run."
        );
    }

    /// Checks that a single command is told without anything before or after
    /// it.
    #[test]
    fn one_command_has_nothing_around_it() {
        let far = how_far("sleep 100", &trace(&["sleep 100"]));
        assert_eq!(far.around(), "");
        assert!(far
            .when_stopped("sleep 100")
            .contains("\"sleep 100\" was cut off"));
    }

    /// Checks that a loop gives no answer, and that the whole command is named
    /// then.
    #[test]
    fn a_loop_is_not_taken_apart() {
        let command = "for f in *; do mv \"$f\" x; done";
        assert_eq!(how_far(command, &trace(&["mv a x"])), HowFar::default());
        assert!(how_far(command, &[])
            .when_stopped(command)
            .contains("for f in"));
    }
}

// END OF FILE
