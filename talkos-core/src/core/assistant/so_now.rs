// ============================================================================
// File: talkos-core/src/core/assistant/so_now.rs
// Module: The Desktop Right Now (state)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what is so on the screen at this moment: how many desktops there are,
// which one the user looks at, and which windows are open. It is read there
// and then, and not kept.
//
//   - Where it comes from: the TalkOS part of the desktop (an extension of
//     GNOME Shell) answers a call named "State" with JSON.
//   - How it fits in: desktops.rs answers the questions about desktops and
//     windows from it, and desktop_words.rs understands the sentences.
//     machine.rs has the same command, so a model gets the same state to read
//     for anything else.
//   - Older versions: after an update the old extension runs until the next
//     sign-in, and it tells less. `read` fills in what is missing.
// ============================================================================

use super::engine::Assistant;
use serde::Deserialize;

use super::windows::call;
use crate::t;

/// Everything the desktop told about itself. A field that is missing in the
/// JSON gets its default, which `serde(default)` takes care of.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Desktop {
    /// TalkOS has one of them to itself.
    pub(super) own: bool,
    /// How many desktops there are.
    desktops: u32,
    /// The number of the one they look at.
    pub(super) here: u32,
    /// The desktop makes them as they are needed, and keeps an empty one last.
    grows: bool,
    /// The width and the height of each screen.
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

/// One open window.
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

impl Desktop {
    /// Whether there is another monitor, so that "screen 2" can be a real one.
    pub(super) fn has_more_screens(&self) -> bool {
        self.screens.len() > 1
    }
}

/// Reads the answer of `gdbus call`, which looks like `('{"desktops":2}',)`.
///
/// The JSON stands in quotes inside of that, with a backslash before some
/// signs. Returns None when the text has another shape.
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
    // The old part sends no list of desktops. Then the list is made from the
    // count, without names, and an empty last desktop counts as the spare one.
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

/// Returns the shell command that asks the desktop for its state.
pub(super) fn state_command() -> String {
    call("State", "")
}

/// Returns the names as one piece of text: "a", "a and b" or "a, b and c". An
/// empty list gives an empty text.
pub(super) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => t!("so_now.and", first = first.join(", "), last = last),
    }
}

impl Assistant {
    /// Asks the desktop for its state. Returns None when it does not answer,
    /// for example because the TalkOS extension isn't running.
    pub(super) fn desktop_now(&self) -> Option<Desktop> {
        let outcome = self.look_up(&state_command());
        outcome.success().then(|| read(&outcome.stdout)).flatten()
    }
}

// END OF FILE
