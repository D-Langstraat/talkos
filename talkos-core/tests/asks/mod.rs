// ============================================================================
// File: talkos-core/tests/asks/mod.rs
// Module: Asks (tests)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What comes of a line, with an AI that has tools, one that has none, and
// without any.
//
//   - Each file is about one subject. All of them are a part of
//     tests/assistant.rs, which has the pretend computer, model and cloud.
//   - compare.rs, looking.rs and whole_chats.rs are tools more than tests.
//     They need a real model or a person who answers, so they are only started
//     by hand.
// ============================================================================

mod advice;
pub mod at_the_tools;
mod at_the_tools_here;
mod back_then;
mod backup;
pub mod compare;
mod full_history;
mod in_the_chat;
pub mod looking;
mod loose_lines;
mod never_loses_the_thread;
mod numbers;
mod old_talk;
mod stays_here;
mod teaching;
mod ubuntus;
pub mod whole_chats;
mod without_an_ai;

use super::people::at_a_desk;
use super::*;
use std::collections::BTreeMap;
use std::time::Instant;

/// One line of a table: what is said, and what was said before it.
struct Ask {
    before: Vec<&'static str>,
    said: &'static str,
}

/// Reads such a table. A line has four parts with tabs between them: a family,
/// what was said before, what they say, and what has to come of it. Only the
/// two in the middle are used here.
fn asks(table: &'static str) -> Vec<Ask> {
    let lines = table
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines
        .map(|line| {
            let mut parts = line.split('\t');
            // The names with a line in front are read only to get past them.
            let mut next = || parts.next().unwrap_or_else(|| panic!("{line}"));
            let (_kind, before, said, _wanted) = (next(), next(), next(), next());
            Ask {
                before: before.split(" || ").filter(|b| *b != "-").collect(),
                said,
            }
        })
        .collect()
}

/// Returns what is said on its own, with nothing before it, from all of the
/// tables that are looked at.
pub fn all_of_them() -> Vec<&'static str> {
    let tables = [
        include_str!("../people/asks_hard.tsv"),
        include_str!("../people/asks_real.tsv"),
        include_str!("../people/asks_kinds.tsv"),
    ];
    let all = tables.into_iter().flat_map(asks);
    all.filter(|ask| ask.before.is_empty())
        .map(|ask| ask.said)
        .collect()
}

// END OF FILE
