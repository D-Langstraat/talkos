//! How far a command line got before it failed or was stopped.
//!
//! "Nothing has changed" is only true when nothing ran. Bash writes down each
//! command as it starts it, and this compares that with what was asked for.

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

pub fn how_far(command: &str, trace: &[String]) -> HowFar {
    let Some(parts) = parts(command) else {
        return HowFar::default();
    };
    let mut started = vec![false; parts.len()];
    let mut last = None;
    for line in trace {
        let name = name_in(line);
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
    /// What went through and what never began, after saying what went wrong.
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

    /// For something that was stopped while `sudo` still asked.
    pub fn when_never_begun(&self, command: &str) -> String {
        let at = self.at.clone().unwrap_or_else(|| shorten(command, 70));
        t!(
            "how_far.stopped_was_still_waiting_for_your",
            at = at,
            around = self.around()
        )
    }

    /// For something that the user stopped.
    pub fn when_stopped(&self, command: &str) -> String {
        let at = self.at.clone().unwrap_or_else(|| shorten(command, 70));
        t!(
            "how_far.stopped_was_cut_off_so_it",
            at = at,
            around = self.around()
        )
    }
}

fn list(all: &[String]) -> String {
    let quoted: Vec<String> = all.iter().map(|one| format!("\"{one}\"")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => t!("how_far.and", first = first.join(", "), last = last),
    }
}

struct Part {
    /// The program, and for sudo the program after it.
    name: String,
    text: String,
}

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

    fn trace(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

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

    #[test]
    fn one_command_has_nothing_around_it() {
        let far = how_far("sleep 100", &trace(&["sleep 100"]));
        assert_eq!(far.around(), "");
        assert!(far
            .when_stopped("sleep 100")
            .contains("\"sleep 100\" was cut off"));
    }

    #[test]
    fn a_loop_is_not_taken_apart() {
        let command = "for f in *; do mv \"$f\" x; done";
        assert_eq!(how_far(command, &trace(&["mv a x"])), HowFar::default());
        assert!(how_far(command, &[])
            .when_stopped(command)
            .contains("for f in"));
    }
}
