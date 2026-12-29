//! "How many desktops are there?", "which app is in front?", "is firefox still
//! open?": what is so on the screen at this moment, read there and then.
//!
//! A sentence is taken apart into what it is about and what it wants to know.
//! It has an answer here only when nothing is left over, so "how many icons are
//! on my desktop?" is about something else and goes on. A model gets the same
//! state to read for anything that this doesn't answer.

use super::engine::Assistant;
use serde::Deserialize;

use super::windows::call;
use crate::t;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Desktop {
    /// TalkOS has one of them to itself.
    pub(super) own: bool,
    desktops: u32,
    /// The number of the one they look at.
    pub(super) here: u32,
    /// The desktop makes them as they are needed, and keeps an empty one last.
    grows: bool,
    screens: Vec<(u32, u32)>,
    pub(super) windows: Vec<Open>,
    /// From left to right.
    pub(super) spaces: Vec<Space>,
    /// An older part of the desktop only counts them from left to right.
    #[serde(skip)]
    pub(super) keeps_numbers: bool,
}

/// One desktop.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Space {
    pub(super) number: u32,
    pub(super) name: String,
    /// Stays when nothing is on it.
    pub(super) kept: bool,
    /// The empty one that always waits at the end.
    pub(super) spare: bool,
    /// Where TalkOS is.
    pub(super) home: bool,
    /// What it is for, when TalkOS has one of its own: "paco", "web", "work".
    pub(super) role: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Open {
    pub(super) id: u64,
    pub(super) app: String,
    title: String,
    pub(super) desktop: u32,
    pub(super) everywhere: bool,
    hidden: bool,
    front: bool,
}

/// Read `('{"desktops":2}',)`.
fn read(text: &str) -> Option<Desktop> {
    let inside = text.trim().strip_prefix('(')?.strip_suffix(",)")?;
    let mark = inside.chars().next().filter(|c| ['\'', '"'].contains(c))?;
    let inside = inside.strip_prefix(mark)?.strip_suffix(mark)?;
    let mut plain = String::new();
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => plain.extend(chars.next()),
            c => plain.push(c),
        }
    }
    let mut now: Desktop = serde_json::from_str(&plain).ok()?;
    now.keeps_numbers = !now.spaces.is_empty();
    if !now.keeps_numbers {
        let empty = |n: u32| now.windows.iter().all(|w| w.desktop != n);
        let spare = |n: u32| now.grows && n > 1 && n == now.desktops && n != now.here && empty(n);
        now.spaces = (1..=now.desktops)
            .map(|number| Space {
                number,
                spare: spare(number),
                ..Space::default()
            })
            .collect();
    }
    Some(now)
}

pub(super) fn state_command() -> String {
    call("State", "")
}

pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => t!("so_now.and", first = first.join(", "), last = last),
    }
}

impl Assistant {
    pub(super) fn desktop_now(&self) -> Option<Desktop> {
        let outcome = self.look_up(&state_command());
        outcome.success().then(|| read(&outcome.stdout)).flatten()
    }
}
