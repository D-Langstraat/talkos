// ============================================================================
// File: talkos-core/src/core/calc/mod.rs
// Module: Calculator
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The calculator behind what Paco says about numbers. A plain sum goes through
// the `meval` crate and not through here. Here is what takes more than one step:
// averages, how sure somebody can be, whether two things differ or go together,
// and chances.
//
//   - typed.rs     - what a model calls as a tool, and every exact figure
//   - asked.rs     - the same request, read from a line of plain words
//   - stats.rs     - works it out
//   - curves.rs    - the curves that stats.rs rests on
//   - steps.rs     - says the result with every step on the way
//   - fraction.rs  - a sum of fractions as an exact fraction
//   - explained.rs - what the words of statistics mean
//   - called.rs    - what the person calls their two groups
//   - columns.rs   - the numbers in a saved table
// ============================================================================

pub mod asked;
pub mod called;
pub mod columns;
pub mod curves;
pub mod explained;
pub mod fraction;
pub mod stats;
pub mod steps;
pub mod typed;

// END OF FILE
