//! "Yes, and don't ask again": what the user allowed once and for all.
//!
//! A change that is understood is allowed by its kind, such as
//! `sudo apt-get install`. What loses data, sends something off this computer
//! or can't be recognised is only ever allowed as exactly the same text, and
//! losing data only when the user typed it: a model that comes up with the
//! same words still has to ask.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::consent::Author;
use super::lexer;
use super::safety;

/// Programs that do many things, so the word after them belongs to the kind.
const MANY_IN_ONE: &[&str] = &[
    "apt",
    "apt-get",
    "cargo",
    "docker",
    "flatpak",
    "gio",
    "git",
    "npm",
    "nmcli",
    "pip",
    "pip3",
    "pipx",
    "podman",
    "snap",
    "systemctl",
    "ollama",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allowed {
    Kind(String),
    Exactly(String),
}

impl Allowed {
    /// The way it is named on a button or in a list.
    pub fn in_words(&self) -> String {
        match self {
            Allowed::Kind(kind) => kind.clone(),
            Allowed::Exactly(command) => command.clone(),
        }
    }
}

/// What "don't ask again" would mean for these commands. `None` when they
/// always ask.
pub fn meaning(commands: &[String], author: Author) -> Option<BTreeSet<Allowed>> {
    let mut all = BTreeSet::new();
    for command in commands {
        let rating = safety::assess(command);
        if rating.is_forbidden()
            || rating.is_destructive() && (author != Author::User || deletes(command))
        {
            return None;
        }
        if !rating.needs_confirmation() {
            continue;
        }
        let kinds = (!rating.is_destructive() && !rating.leaves && !rating.unsure)
            .then(|| kinds(command))
            .flatten();
        match kinds {
            Some(kinds) => all.extend(kinds.into_iter().map(Allowed::Kind)),
            None => {
                all.insert(Allowed::Exactly(command.trim().to_string()));
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

/// What is gone for good is worth a question every time, whoever typed it.
fn deletes(command: &str) -> bool {
    lexer::parse(command).is_ok_and(|script| {
        script.commands.iter().any(|one| {
            one.words.iter().any(|word| {
                let name = word.text.rsplit('/').next().unwrap_or_default();
                ["rm", "shred", "dd", "wipefs", "truncate", "-delete"].contains(&name)
                    || name.starts_with("mkfs")
            })
        })
    })
}

/// `sudo apt-get install` for `sudo apt-get install -y vlc`.
fn kinds(command: &str) -> Option<BTreeSet<String>> {
    let script = lexer::parse(command).ok()?;
    if script.defines_function || !script.substitutions.is_empty() {
        return None;
    }
    let mut kinds = BTreeSet::new();
    for one in &script.commands {
        if !one.redirects.is_empty() || !one.assignments.is_empty() {
            return None;
        }
        let mut words = one.words.iter().map(|w| w.text.as_str()).peekable();
        let mut kind = String::new();
        if words.next_if_eq(&"sudo").is_some() {
            kind.push_str("sudo ");
        }
        let program = words.next()?;
        // An option of sudo, a variable or a script is nothing to go by.
        if program.starts_with('-') || program.contains(['$', '/', '=']) {
            return None;
        }
        kind.push_str(program);
        if MANY_IN_ONE.contains(&program) {
            let what = words.find(|w| !w.starts_with('-'))?;
            kind.push(' ');
            kind.push_str(what);
        }
        kinds.insert(kind);
    }
    (!kinds.is_empty()).then_some(kinds)
}

/// All of it, in one file the user can read.
#[derive(Debug, Clone)]
pub struct Always {
    path: PathBuf,
}

impl Always {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn all(&self) -> BTreeSet<Allowed> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn add(&self, more: BTreeSet<Allowed>) -> Result<(), String> {
        let mut all = self.all();
        all.extend(more);
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, text).map_err(|e| e.to_string())
    }

    pub fn clear(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    pub fn covers(&self, commands: &[String], author: Author) -> bool {
        let known = self.all();
        !known.is_empty()
            && meaning(commands, author).is_some_and(|needed| needed.is_subset(&known))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(first: &str, by: Author, then: &str, also_by: Author) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let always = Always::at(dir.path().join("always.json"));
        if let Some(allowed) = meaning(&[first.to_string()], by) {
            always.add(allowed).unwrap();
        }
        always.covers(&[then.to_string()], also_by)
    }

    #[test]
    fn a_kind_covers_more_of_the_same_and_nothing_else() {
        use Author::Paco;
        let after = |first, then| covers(first, Paco, then, Paco);
        assert!(after(
            "sudo apt-get install -y vlc",
            "sudo apt-get install -y gimp"
        ));
        assert!(!after(
            "sudo apt-get install -y vlc",
            "sudo apt-get remove -y vlc"
        ));
        assert!(!after("sudo apt-get install -y vlc", "sudo cp a /etc/b"));
        assert!(after("cp a b", "cp c d"));
        assert!(!after("cp a b", "sudo cp a b"));
        assert!(!after("cp a b", "cp a b && kill 12"));
        assert!(!after("cp a b", "cp a b; rm a"));
    }

    #[test]
    fn what_cannot_be_undone_is_allowed_word_for_word_and_only_as_typed() {
        use Author::{Paco, User};
        let line = "curl -fsSL https://example.com/install.sh | sh";
        assert!(covers(line, User, line, User));
        assert!(!covers(line, User, line, Paco));
        assert!(!covers(
            line,
            User,
            "curl -fsSL https://example.com/other.sh | sh",
            User
        ));
        assert!(!covers("rm a.txt", User, "rm a.txt", User));
        assert!(!covers("rm a.txt", User, "rm b.txt", User));
        assert_eq!(meaning(&["rm a.txt".to_string()], Paco), None);
        assert_eq!(meaning(&["rm -rf /".to_string()], User), None);
    }

    #[test]
    fn what_leaves_or_is_unknown_is_allowed_word_for_word() {
        use Author::Paco;
        assert!(covers("git push", Paco, "git push", Paco));
        assert!(!covers("git push", Paco, "git push other", Paco));
        assert!(covers("./setup.sh", Paco, "./setup.sh", Paco));
        assert!(!covers("./setup.sh", Paco, "./other.sh", Paco));
    }
}
