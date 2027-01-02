// ============================================================================
// File: talkos-core/src/core/assistant/power_mode.rs
// Module: Power Mode (saver, balanced, performance)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Hears "use the power saver" or "switch to performance mode" and sets how
// hard the computer works. These are the three ways of the power page in the
// settings of Ubuntu.
//
//   - How it fits: the engine calls understand() and then power_mode().
//   - The work is done by the program powerprofilesctl. A computer that has
//     only two of the modes offers only those two.
//   - Limit: only for now. "When the battery is low" is left to other code.
// ============================================================================

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::exec::plan::{Plan, Undo};
use crate::t;

/// As the system calls them.
const MODES: [&str; 3] = ["power-saver", "balanced", "performance"];

/// What the user wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// Only asks which mode is on.
    Which,
    /// Switch to this one of MODES.
    To(&'static str),
}

/// Finds out whether `text` asks for a power mode, and which one. None when it
/// is about something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace(['-', '\u{2019}'], " ");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 10 {
        return None;
    }
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let says = |all: &str| low.contains(all);
    let mode = has(&["mode", "profile"]);
    // By itself, at some point, or a talk about it: those are others.
    let others = [
        "when",
        "if",
        "automatically",
        "itself",
        "low",
        "game",
        "why",
        "how",
        "does",
        "should",
        "don't",
        "dont",
        "not",
        "never",
        "display",
        "screen",
        "dark",
        "at",
        "every",
        "is",
    ];
    // This question comes before the words in `others`, because "is" is one of
    // them: "which power mode is this".
    if has(&["what", "which"]) && says("power") && mode {
        return Some(Wish::Which);
    }
    if has(&others) || has(&["what", "which"]) {
        return None;
    }
    let off = has(&["off", "stop", "disable", "leave"]);
    let on = has(&[
        "on", "use", "switch", "set", "enable", "go", "turn", "change", "to",
    ]);
    let saver = [
        "power saver",
        "power saving",
        "battery saver",
        "battery saving",
        "low power",
    ]
    .iter()
    .any(|name| says(name));
    let fast = mode && has(&["performance", "fast", "full"]) && !has(&["battery"]);
    let even = has(&["balanced"]) && (mode || says("power"));
    match (saver, fast, even) {
        // To turn the saver or the fast mode off means the one in the middle.
        (true, false, false) | (false, true, false) if off => Some(Wish::To(MODES[1])),
        (true, false, false) if on || mode => Some(Wish::To(MODES[0])),
        (false, true, false) => Some(Wish::To(MODES[2])),
        (false, false, true) => Some(Wish::To(MODES[1])),
        _ => None,
    }
}

/// Returns the name of a mode in the language of the user. `mode` is one of
/// MODES.
fn name_of(mode: &str) -> &'static str {
    match mode {
        "power-saver" => t!("power_mode.saver"),
        "performance" => t!("power_mode.performance"),
        _ => t!("power_mode.balanced"),
    }
}

impl Assistant {
    /// Tells which mode is on, or switches to the one that is wished.
    ///
    /// The switch goes through a plan with an undo, like every other command.
    /// When the mode is on already, or this computer does not have it, the
    /// reply says so and nothing changes.
    pub(super) fn power_mode(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        let list = self.look_up("powerprofilesctl list").stdout;
        // "* balanced:" is the one in use, the others have no star.
        let there: Vec<&str> = MODES
            .into_iter()
            .filter(|mode| list.lines().any(|l| l.contains(&format!("{mode}:"))))
            .collect();
        let now = there.iter().copied().find(|mode| {
            let mut lines = list.lines().map(str::trim);
            lines.any(|line| line.starts_with('*') && line.contains(&format!("{mode}:")))
        });
        let Some(now) = now else {
            return Reply::sorry(t!("power_mode.none_here"));
        };
        let others = |mut reply: Reply| {
            for mode in there.iter().filter(|mode| **mode != now) {
                let ask = format!("switch to {} mode", mode.replace('-', " "));
                reply = reply.choice(name_of(mode), ask);
            }
            reply
        };
        let to = match wish {
            Wish::Which => return others(Reply::say(t!("power_mode.it_is", name = name_of(now)))),
            Wish::To(to) if to == now => {
                return Reply::say(t!("power_mode.is_that_already", name = name_of(now)))
            }
            Wish::To(to) if !there.contains(&to) => {
                return others(Reply::sorry(t!("power_mode.cant", name = name_of(to))))
            }
            Wish::To(to) => to,
        };
        let set = |mode: &str| format!("powerprofilesctl set {mode}");
        let mut plan = Plan::new(t!("power_mode.let_me", name = name_of(to)), vec![set(to)]);
        plan.undo = Some(Undo {
            done: t!("power_mode.it_is", name = name_of(to)),
            commands: vec![set(now)],
        });
        self.propose(session, plan, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves which mode is heard in a sentence, and that conditions and
    /// questions are left alone.
    #[test]
    fn how_hard_it_works_is_heard() {
        for (text, mode) in [
            ("use the power saver mode", 0),
            ("turn on battery saver", 0),
            ("turn off power saving", 1),
            ("switch to balanced mode", 1),
            ("switch to performance mode", 2),
            ("switch to power saver mode", 0),
        ] {
            assert_eq!(understand(text), Some(Wish::To(MODES[mode])), "{text}");
        }
        assert_eq!(understand("which power mode is this"), Some(Wish::Which));
        for text in [
            "turn on the power saver when the battery is low",
            "how is the performance",
            "turn off the power",
            "is power saver on",
            "performance of my stocks",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}

// END OF FILE
