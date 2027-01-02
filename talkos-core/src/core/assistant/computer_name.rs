// ============================================================================
// File: talkos-core/src/core/assistant/computer_name.rs
// Module: Computer Name (assistant wish)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Gives the computer a new name: "Call this computer Harbor". It is the name
// that others on the network see.
//
//   - How it fits in: `understand` finds the name, `name_the_computer` makes
//     a plan with hostnamectl. It goes the usual way of a plan, with a
//     question first when one is needed, and it has a way back.
//   - Limits: a name has at most three words of plain letters, digits and
//     hyphens. Anything else is not taken as a name, so nothing odd gets
//     into the command.
// ============================================================================

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::exec::plan::{quote, Plan, Undo};
use crate::t;

/// Returns the new name for the computer as it was typed, or None if `text`
/// doesn't give it one.
pub(super) fn understand(text: &str) -> Option<String> {
    let said = text.trim().trim_end_matches(['.', '!']);
    let low = said.to_lowercase();
    // `at` counts bytes in `low` and is used on `said` further down. That only
    // works when both are equally long, which a few letters outside ASCII
    // break.
    if low.len() != said.len() || low.contains([',', ';']) {
        return None;
    }
    let mut at = 0;
    for polite in ["please ", "can you ", "could you ", "i want to "] {
        if low[at..].starts_with(polite) {
            at += polite.len();
        }
    }
    let rest = &low[at..];
    const IT: &[&str] = &["computer", "pc", "laptop", "machine", "desktop pc"];
    const WHOSE: &[&str] = &["this", "my", "the"];
    let ways = WHOSE.iter().flat_map(|whose| {
        IT.iter().flat_map(move |it| {
            [
                format!("call {whose} {it} "),
                format!("rename {whose} {it} to "),
                format!("rename {whose} {it} "),
                format!("change {whose} {it}'s name to "),
                format!("change {whose} {it} name to "),
                format!("change the name of {whose} {it} to "),
                format!("set {whose} {it} name to "),
                format!("set {whose} {it}'s name to "),
            ]
        })
    });
    // "Name the computer parts I need" asks for a list.
    let name = ["this", "my"].iter().flat_map(|whose| {
        let of = move |it: &&str| format!("name {whose} {it} ");
        IT.iter().map(of)
    });
    let host = ["set the hostname to ", "change the hostname to "].map(str::to_string);
    let way = ways
        .chain(name)
        .chain(host)
        .find(|way| rest.starts_with(way))?;
    let name = said[at + way.len()..].trim().trim_matches(['"', '\'']);
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let words = name.split(' ').count();
    let is_one = words <= 3 && name.len() <= 40 && name.split(' ').all(|word| !word.is_empty());
    const NOT_ONE: &[&str] = &[
        "when",
        "if",
        "something",
        "back",
        "again",
        "a",
        "now",
        "tomorrow",
    ];
    let first = name.split(' ').next()?.to_lowercase();
    let is_one = is_one && !NOT_ONE.contains(&first.as_str());
    (is_one && name.chars().all(|c| fits(c) || c == ' ') && name.starts_with(fits))
        .then(|| name.to_string())
}

/// The command that prints the present name.
const NOW: &str = "hostname";

/// Returns `name` the way it is written on a network: small letters and no
/// spaces.
fn on_the_network(name: &str) -> String {
    let name = name.to_lowercase().replace(' ', "-");
    name.trim_matches('-').to_string()
}

impl Assistant {
    /// Proposes the plan that names the computer, or says that it has this name
    /// already.
    ///
    /// `name` is what they typed. The plan runs with sudo, and its undo sets
    /// the name that the computer has now.
    pub(super) fn name_the_computer(
        &mut self,
        session: &mut Session,
        name: &str,
        progress: OnProgress,
    ) -> Reply {
        let name = on_the_network(name);
        let now = self.look_up(NOW).stdout.trim().to_string();
        if now == name {
            return Reply::say(t!("computer_name.that_already", name = name));
        }
        let to = |name: &str| format!("sudo hostnamectl set-hostname {}", quote(name));
        let mut plan = Plan::new(t!("computer_name.let_me", name = name), vec![to(&name)]);
        plan.undo = Some(Undo {
            done: t!("computer_name.done", name = name),
            commands: (!now.is_empty()).then(|| to(&now)).into_iter().collect(),
        });
        self.propose(session, plan, progress)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The name is found in common ways to say it, and dangerous or unrelated
    /// text gives none.
    #[test]
    fn the_name_is_heard() {
        for (text, name) in [
            ("call this computer harbor", Some("harbor")),
            ("Please rename my laptop to Blue Door.", Some("Blue Door")),
            (
                "change my computer's name to kitchen-pc",
                Some("kitchen-pc"),
            ),
            ("set the hostname to attic", Some("attic")),
            ("what is this computer called", None),
            ("call me harbor", None),
            ("call this computer when it rings", None),
            ("rename my computer to a; reboot", None),
            ("rename my computer to $(id)", None),
            ("name the computer parts i need", None),
        ] {
            assert_eq!(understand(text).as_deref(), name, "{text}");
        }
        assert_eq!(on_the_network("Blue Door"), "blue-door");
    }
}

// END OF FILE
