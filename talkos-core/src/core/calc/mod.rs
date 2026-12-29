//! The calculator behind what he says about numbers. A sum goes through
//! `meval` as before. Here is what takes more than one: averages, how sure
//! somebody can be, whether two things differ or go together, and chances.
//!
//! `asked` reads what is wanted, `stats` works it out on `curves`, and `steps`
//! says it with every step on the way. `typed` is the same calculator for a
//! model that calls it as a tool.

pub mod asked;
pub mod called;
pub mod columns;
pub mod curves;
pub mod explained;
pub mod fraction;
pub mod stats;
pub mod steps;
pub mod typed;
