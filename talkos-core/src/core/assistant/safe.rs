//! A way back from every job, also when it goes wrong.
//!
//! Before a command changes, moves or deletes files, there is a copy of them
//! (see `exec::copies`). Afterwards, what really happened is written down as
//! one change, so "undo that" takes the whole job back.

use crate::t;
use std::path::Path;

use super::engine::{Assistant, Session};
use crate::core::exec::copies::{self, Targets, Without};
use crate::core::exec::floor::Reach;
use crate::core::exec::plan::Plan;
use crate::core::exec::safety::{Assessment, Risk};
use crate::core::exec::unwrap;
use crate::core::exec::witness::{Traces, Witness};
use crate::core::paths;
use crate::core::undo::COPY;

/// How well a command is covered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Cover {
    /// It loses nothing that is there now.
    NothingToLose,
    /// A copy will be kept, and it can come back.
    Copy,
    /// There can't be a copy.
    None(Without),
    /// Not about files, or about the system's own.
    NotTheirs,
}

impl Cover {
    /// Nothing can be lost here.
    pub fn is_safe(&self) -> bool {
        matches!(self, Cover::NothingToLose | Cover::Copy)
    }

    /// Said before it is done.
    pub fn in_words(&self) -> &'static str {
        match self {
            Cover::Copy => t!("safe.ill_keep_a_copy_first_so"),
            Cover::None(Without::TooBig) => {
                t!("safe.its_too_much_to_keep_a")
            }
            Cover::NothingToLose => "",
            Cover::None(Without::Unnamed) => {
                t!("safe.i_cant_tell_which_files_it")
            }
            _ => t!("safe.i_cant_undo_this_one"),
        }
    }
}

/// What was seen before a command ran.
pub(super) struct Before {
    witness: Option<Witness>,
    copy: Option<String>,
}

impl Before {
    /// Something was noted or kept to take it back with.
    pub(super) fn comes_back(&self) -> bool {
        self.witness.is_some() || self.copy.is_some()
    }
}

/// What happened, and the commands that take it back, first one first.
#[derive(Debug, Default)]
pub(super) struct After {
    pub traces: Option<Traces>,
    pub back: Vec<String>,
    /// Something was lost, and there is no copy of it.
    pub lost: bool,
}

impl Assistant {
    pub(super) fn targets(&self, commands: &[String], cwd: &Path) -> Targets {
        copies::targets(commands, cwd, &self.parts.home)
    }

    pub(super) fn cover(&self, session: &Session, plan: &Plan, rating: &Assessment) -> Cover {
        if rating.risk <= Risk::Build || rating.sudo {
            return Cover::NotTheirs;
        }
        let targets = self.targets(&plan.commands, &self.cwd(session));
        match self.parts.copies.would_keep(&targets) {
            Ok(true) => Cover::Copy,
            Ok(false) if targets.sure && !targets.files => Cover::NotTheirs,
            Ok(false) => Cover::NothingToLose,
            Err(without) => Cover::None(without),
        }
    }

    /// `python3 tidy.py`: he reads what is in it, as he does with a script for
    /// Bash, and says so when it deletes whole folders.
    pub(super) fn a_program_that_takes_folders(
        &self,
        session: &Session,
        plan: &Plan,
    ) -> Option<String> {
        const MOST: u64 = 256 * 1024;
        let cwd = self.cwd(session);
        let programs = plan.commands.iter().filter_map(|line| {
            let script = crate::core::exec::lexer::parse(line).ok()?;
            Some(script.commands.into_iter().map(|one| one.words))
        });
        programs.flatten().find_map(|mut words| {
            while let Some(off) = unwrap::off(&words) {
                match off.inside {
                    unwrap::Inside::Words(inner) => words = inner,
                    unwrap::Inside::Text(_) => return None,
                }
            }
            let file = unwrap::code_file(&words)?;
            let path = cwd.join(paths::expand_home(&file.text));
            let about = std::fs::metadata(&path).ok()?;
            if !about.is_file() || about.len() > MOST {
                return None;
            }
            let text = std::fs::read_to_string(&path).ok()?;
            unwrap::takes_folders_away(&text).then(|| file.text.clone())
        })
    }

    /// Paco never touches the copies, whatever a model comes up with.
    pub(super) fn reaches_the_copies(&self, session: &Session, plan: &Plan) -> bool {
        if plan.typed || plan.assess().risk <= Risk::ReadOnly {
            return false;
        }
        // Taking a snapshot is his own part of it, in words of his own.
        let own = |command: &&String| super::snapshots::is_own(command);
        let commands: Vec<String> = plan.commands.iter().filter(|c| !own(c)).cloned().collect();
        let reach = Reach::of(&commands, &self.cwd(session), &self.parts.home);
        super::snapshots::are_touched_by(&commands, &reach)
            || super::backup::is_touched_by(&reach)
            || self.parts.copies.are_touched_by(&reach)
    }

    pub(super) fn look_first(
        &self,
        commands: &[String],
        cwd: &Path,
        rating: &Assessment,
    ) -> Result<Before, Box<(Without, Before)>> {
        if rating.risk <= Risk::Build || rating.sudo {
            return Ok(Before {
                witness: None,
                copy: None,
            });
        }
        let targets = self.targets(commands, cwd);
        let files = targets.all();
        let witness = Witness::of(&commands.join(" && "), cwd, &self.parts.home, &files);
        match self.parts.copies.keep(&targets, self.is_private()) {
            Ok(copy) => Ok(Before { witness, copy }),
            // Whoever relied on it has to hear about that before it runs.
            Err(why) => {
                self.log("INFO", &format!("no copy first: {why:?}"));
                let copy = None;
                Err(Box::new((why, Before { witness, copy })))
            }
        }
    }

    pub(super) fn look_after(&self, before: Before) -> After {
        let traces = before.witness.and_then(|w| w.after());
        let mut back = traces.as_ref().map_or_else(Vec::new, Traces::moves_back);
        let moved = traces.as_ref().map_or(&[][..], |t| t.moved.as_slice());
        let copied = before
            .copy
            .filter(|name| self.parts.copies.settle(name, moved));
        // Each one that is gone or changed has to be in the copy.
        let lost = traces.as_ref().is_some_and(|t| {
            let files: Vec<_> = t.lost.clone();
            !files.is_empty()
                && !copied
                    .as_ref()
                    .is_some_and(|name| self.parts.copies.hold(name, &files))
        });
        if let Some(name) = copied {
            back.push(format!("{COPY}{name}"));
        }
        After { traces, back, lost }
    }
}
