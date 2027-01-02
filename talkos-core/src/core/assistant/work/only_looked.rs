//! What nobody here knows is tried as a look first, see
//! [`crate::core::exec::only_looking`]. When that is all it was, its answer is
//! there already and nobody has to be asked.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::engine::{around, looks_secret, Assistant, Session};
use super::super::folder_levels::for_the_lock;
use super::Job;
use crate::core::exec::journal::Journal;
use crate::core::exec::lock;
use crate::core::exec::plan::{Plan, PlanResult};
use crate::core::exec::runner::{Looked, Outcome, Reads, Runner};
use crate::core::exec::safety::{Assessment, Risk};
use crate::core::paths;

/// A command that has run already.
struct Ran(Outcome);

impl Runner for Ran {
    fn run(&self, _: &str, _: &Path, _: Duration) -> Outcome {
        self.0.clone()
    }
}

/// The same record as of any other command, without running it again.
pub(super) fn said_already(
    plan: &Plan,
    outcome: Outcome,
    cwd: &mut PathBuf,
    journal: &Journal,
) -> PlanResult {
    plan.run(&Ran(outcome), cwd, journal)
}

impl Assistant {
    /// For a command that nobody knows, or that only looks as far as could be
    /// read in it. Whatever is known to change something isn't tried.
    pub(super) fn tried_as_a_look(
        &self,
        session: &Session,
        job: &Job,
        plan: &Plan,
        rating: &Assessment,
    ) -> Looked {
        let [command] = plan.commands.as_slice() else {
            return Looked::Untried;
        };
        let reads = rating.risk == Risk::ReadOnly && rating.was_read;
        let is_open = (rating.only_unsure || reads) && !rating.sudo && !rating.leaves;
        // They have seen this one and said yes, so it runs for good.
        let is_agreed = job.allowed.covers(command) || plan.raised;
        if !is_open || rating.is_destructive() || is_agreed || self.wont_go(session, plan, rating) {
            return Looked::Untried;
        }
        let closed = for_the_lock(&self.settings, &self.parts.home).closed;
        let may = |file: &Path| self.may_be_read(file, &closed);
        let runner = self.parts.runner.as_ref();
        lock::as_one_of(lock::For::AModel, || {
            runner.look(command, &self.cwd(session), &may)
        })
    }

    /// Whether it is turned down for where it reaches, look or not.
    fn wont_go(&self, session: &Session, plan: &Plan, rating: &Assessment) -> bool {
        around(plan, rating.risk).is_some()
            || self.reaches_his_rules(session, plan)
            || self.reaches_the_copies(session, plan)
            || self.under_the_floor(session, plan).is_some()
            || self.kept_out(session, plan).is_some()
    }

    /// Folders only show the names in them. What a secret file says stays
    /// with them, and his own things and closed folders are nobody's to read.
    fn may_be_read(&self, file: &Path, closed: &[PathBuf]) -> Reads {
        let own = [paths::data_dir(), self.parts.home.join(lock::PRIVATE)];
        if own
            .iter()
            .chain(closed)
            .any(|folder| file.starts_with(folder))
        {
            return Reads::No;
        }
        match looks_secret(file) && !file.is_dir() {
            true => Reads::NoSecrets,
            false => Reads::Yes,
        }
    }
}
