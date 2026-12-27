//! Running commands on the user's behalf.
//!
//! Every command goes through the same four steps, whoever wrote it:
//!
//! 1. [`plan::Plan`] holds the commands and says in plain words what they do.
//! 2. [`safety`] rates the exact text. The rating never depends on what a
//!    language model claims about its own commands.
//! 3. [`consent`] decides whether to ask first. Whatever could lose data or
//!    leave this computer always waits for a yes.
//! 4. [`runner`] runs the commands in order and stops at the first failure, and
//!    [`journal`] records what happened, so "why did that fail?" has a real
//!    answer. When a command asks something, [`answers`] brings the question
//!    to the user and the answer back.

pub mod always;
pub mod answers;
pub mod consent;
pub mod copies;
pub mod door;
pub mod fetching;
pub mod floor;
pub mod harmless;
pub mod how_far;
pub mod journal;
#[cfg(unix)]
pub mod keeper;
pub mod lexer;
pub mod mistakes;
pub mod one_bar;
#[cfg(unix)]
pub mod one_job;
/// Where nothing asks for a password at a terminal.
#[cfg(not(unix))]
pub mod one_job {
    pub fn as_one_job<T>(work: impl FnOnce() -> T) -> T {
        work()
    }

    pub fn what_for<T>(_: &str, work: impl FnOnce() -> T) -> T {
        work()
    }
}
pub mod package_work;
pub mod packages;
pub mod plan;
pub mod preflight;
pub mod right_name;
pub mod runner;
pub mod safety;
pub mod situation;
pub mod syntax;
pub mod unwrap;
pub mod whole_screen;
pub mod witness;
mod written;
