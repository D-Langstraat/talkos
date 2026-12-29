//! What comes of a line, with an AI that has tools, one that has none, and
//! without any.

mod advice;
pub mod at_the_tools;
mod at_the_tools_here;
mod back_then;
pub mod compare;
mod full_history;
mod in_the_chat;
pub mod looking;
mod loose_lines;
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

struct Ask {
    before: Vec<&'static str>,
    said: &'static str,
}

fn asks(table: &'static str) -> Vec<Ask> {
    let lines = table
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines
        .map(|line| {
            let mut parts = line.split('\t');
            let mut next = || parts.next().unwrap_or_else(|| panic!("{line}"));
            let (_kind, before, said, _wanted) = (next(), next(), next(), next());
            Ask {
                before: before.split(" || ").filter(|b| *b != "-").collect(),
                said,
            }
        })
        .collect()
}

/// What is said on its own, from all of the tables that are looked at.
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
