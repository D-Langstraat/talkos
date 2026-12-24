//! A way back from every job, also when it goes wrong.
//!
//! Before a command changes, moves or deletes files, there is a copy of them
//! (see `exec::copies`). Afterwards, what really happened is written down as
//! one change, so "undo that" takes the whole job back.

use std::path::Path;

use super::engine::{Assistant, Session};
use crate::core::exec::copies::{self, Targets, Without};
use crate::core::exec::plan::Plan;
use crate::core::exec::safety::{Assessment, Risk};
use crate::core::exec::witness::{Traces, Witness};
use crate::core::undo::COPY;

pub(super) const NOT_THE_COPIES: &str =
    "That would reach the copies I keep to put your files back. I never touch those.";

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
            Cover::Copy => " I'll keep a copy first, so it can come back.",
            Cover::None(Without::TooBig) => {
                " It's too much to keep a copy of first, so I can't undo this one."
            }
            Cover::NothingToLose => "",
            Cover::None(Without::Unnamed) => {
                " I can't tell which files it changes, so there's no copy first and I can't undo \
                 this one."
            }
            _ => " I can't undo this one.",
        }
    }
}

/// What was seen before a command ran.
pub(super) struct Before {
    witness: Option<Witness>,
    copy: Option<String>,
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
    fn targets(&self, commands: &[String], cwd: &Path) -> Targets {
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

    /// Paco never touches the copies, whatever a model comes up with.
    pub(super) fn reaches_the_copies(&self, session: &Session, plan: &Plan) -> bool {
        !plan.typed
            && plan.assess().risk > Risk::ReadOnly
            && self
                .parts
                .copies
                .are_touched_by(&self.targets(&plan.commands, &self.cwd(session)))
    }

    pub(super) fn look_first(
        &self,
        commands: &[String],
        cwd: &Path,
        rating: &Assessment,
    ) -> Before {
        if rating.risk <= Risk::Build || rating.sudo {
            return Before {
                witness: None,
                copy: None,
            };
        }
        let witness = Witness::before(&commands.join(" && "), cwd, &self.parts.home);
        let targets = self.targets(commands, cwd);
        let copy = match self.parts.copies.keep(&targets, self.is_private()) {
            Ok(copy) => copy,
            Err(why) => {
                self.log("INFO", &format!("no copy first: {why:?}"));
                None
            }
        };
        Before { witness, copy }
    }

    pub(super) fn look_after(&self, before: Before) -> After {
        let traces = before.witness.and_then(|w| w.after());
        let mut back = traces.as_ref().map_or_else(Vec::new, Traces::moves_back);
        let moved = traces.as_ref().map_or(&[][..], |t| t.moved.as_slice());
        let copied = before
            .copy
            .filter(|name| self.parts.copies.settle(name, moved));
        let lost = traces.as_ref().is_some_and(|t| !t.lost.is_empty()) && copied.is_none();
        if let Some(name) = copied {
            back.push(format!("{COPY}{name}"));
        }
        After { traces, back, lost }
    }
}
