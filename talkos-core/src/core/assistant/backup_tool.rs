// ============================================================================
// File: talkos-core/src/core/assistant/backup_tool.rs
// Module: Backups (the folder for copies of files and the system)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Back up my files", "when was the last one?": the AI says what to do and
// whether it is about files, the system or one file by its name.
//
//   - Two kinds of copies: backup.rs keeps the files on another drive, and
//     snapshots.rs keeps the whole system as it was. This file only picks one.
//   - The question, the password and the looking afterwards are theirs, as
//     before. Going back to an older system always asks first.
//   - To show changes nothing, so a question gets it at once.
// ============================================================================

use super::backup;
use super::blanks::{self, needed, one_of, text, Did, Takes, BACKUPS};
use super::engine::{Assistant, Session};
use super::snapshots::{self, Which};
use super::with_tools::{Found, Ran};
use crate::t;
use serde_json::Value;

// ============================================================================
// Constants
// ============================================================================

const DO: &[&str] = &["back up", "show", "bring back", "before every update"];

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let what = Takes::Words(|| t!("folders.backups_what"));
    blanks::inputs(&[("do", Takes::OneOf(DO)), ("what", what)], &["do"])
}

/// Whether this means the system as a whole.
fn is_the_system(what: &str) -> bool {
    let low = what.to_lowercase();
    [
        "system",
        "the system",
        "whole system",
        "the whole system",
        "ubuntu",
    ]
    .contains(&low.as_str())
}

/// Whether this means all of their files and not one by its name.
fn is_all_files(what: &str) -> bool {
    let low = what.to_lowercase();
    [
        "files",
        "my files",
        "all files",
        "their files",
        "everything",
        "all",
    ]
    .contains(&low.as_str())
}

/// Whether an order in words is one of the things of this folder. A backup that
/// runs by itself, and to forget a copy, have no blank here.
pub(super) fn is_its(order: &str) -> bool {
    let of_files = matches!(
        backup::understand(order),
        Some(
            backup::Wish::Now(None)
                | backup::Wish::Unclear
                | backup::Wish::Status
                | backup::Wish::Get(_)
                | backup::Wish::AllBack
        )
    );
    let of_the_system = matches!(
        snapshots::understand(order),
        Some(
            snapshots::Wish::Make
                | snapshots::Wish::BeforeUpdates(true)
                | snapshots::Wish::Back(Which::BeforeTheUpdate | Which::Last)
                | snapshots::Wish::List
        )
    );
    of_files || of_the_system
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "backups".
    pub(super) fn in_backups(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.backups_by_blanks(session, input))
    }

    fn backups_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(BACKUPS, input, "do", DO)?, "do")?;
        let what = text(input, "what").unwrap_or_default();
        if to_do == "show" {
            return Ok(Found::facts(self.all_copies(session, &what)));
        }
        let order = match (to_do, what.is_empty()) {
            ("before every update", _) => "back up the system before every update".to_string(),
            (_, true) => to_do.to_string(),
            _ => [to_do, " ", &what].concat(),
        };
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        let quietly = &mut |_| {};
        let of_files = |wish| (Some(wish), None);
        let of_the_system = |wish| (None, Some(wish));
        let (files, system) = match to_do {
            "before every update" => of_the_system(snapshots::Wish::BeforeUpdates(true)),
            "back up" if what.is_empty() => of_files(backup::Wish::Unclear),
            "back up" if is_the_system(&what) => of_the_system(snapshots::Wish::Make),
            "back up" if is_all_files(&what) => of_files(backup::Wish::Now(None)),
            // One file alone goes along with all the others.
            "back up" => return Err(blanks::only_can("back up", &["files", "system"])),
            _ if is_the_system(&what) => {
                of_the_system(snapshots::Wish::Back(Which::BeforeTheUpdate))
            }
            _ if is_all_files(&what) => of_files(backup::Wish::AllBack),
            _ => {
                let name = needed(text(input, "what"), "what")?;
                of_files(backup::Wish::Get(name))
            }
        };
        let goes_back = matches!(&system, Some(snapshots::Wish::Back(_)));
        let mut reply = match (files, system) {
            (Some(wish), _) => self.backup(session, wish, quietly),
            (_, Some(wish)) => self.snapshots(session, wish, quietly),
            _ => return Err(blanks::missing("what")),
        };
        // Without an update in between, the last copy is the one they mean.
        if goes_back && !reply.ok && !reply.asks {
            reply = self.snapshots(session, snapshots::Wish::Back(Which::Last), quietly);
        }
        self.hands_on(session, reply)
    }

    /// What there is of copies, and from when.
    fn all_copies(&mut self, session: &mut Session, what: &str) -> String {
        let quietly = &mut |_| {};
        let mut says: Vec<String> = Vec::new();
        if !is_the_system(what) {
            let files = self.backup(session, backup::Wish::Status, quietly);
            says.push(files.text);
            says.extend(files.details);
        }
        if !is_all_files(what) {
            let system = self.snapshots(session, snapshots::Wish::List, quietly);
            says.push(system.text);
            says.extend(system.details);
        }
        says.join("\n")
    }
}

// END OF FILE
