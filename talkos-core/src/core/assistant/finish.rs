//! "Finish up and shut down": the updates first, a look at whether something
//! is wrong or unsaved, and then the computer goes off. One yes for all of
//! it, because whoever says this wants to walk away.

use super::engine::{Assistant, OnProgress, Pending, Session};
use super::reply::Reply;
use super::upkeep;
use crate::core::desktop::PowerAction;
use crate::core::exec::plan::Plan;
use crate::t;

/// What to do at the end, when something comes before it.
pub(super) fn understand(text: &str) -> Option<PowerAction> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let next = |a: &[&str], b: &[&str]| {
        // "Shut the computer down", "turn this thing off".
        (0..words.len()).any(|i| {
            let till = (i + 5).min(words.len());
            a.contains(&words[i]) && words[i + 1..till].iter().any(|w| b.contains(w))
        })
    };
    let asks = [
        "how", "why", "what", "when", "did", "does", "is", "was", "who", "which",
    ];
    if words.len() > 20
        || asks.contains(words.first()?)
        || has(&["dont", "never", "without", "every"])
    {
        return None;
    }
    let off = has(&["shutdown"]) || next(&["shut", "turn", "power", "switch"], &["down", "off"]);
    let again = has(&["restart", "reboot"]);
    let last = match (off, again) {
        (true, false) => PowerAction::ShutDown,
        (false, true) => PowerAction::Restart,
        _ => return None,
    };
    let updates = has(&[
        "update",
        "updates",
        "updating",
        "upgrade",
        "upgrades",
        "upgrading",
    ]);
    let ends = next(
        &["finish", "wrap", "tidy", "clean", "close"],
        &["up", "everything"],
    ) || has(&["housekeeping"]);
    // "Restart to finish the update" wants only the restart.
    let only_finishes = again && next(&["finish", "complete", "apply"], &["update", "updates"]);
    let together = has(&["and", "then", "after", "before", "once", "first", "when"]);
    ((updates || ends) && together && !only_finishes).then_some(last)
}

/// Editors put a sign before the name of what isn't saved.
fn seems_unsaved(title: &str) -> bool {
    let title = title.trim();
    title.starts_with(['*', '•', '●']) || title.to_lowercase().contains("(modified)")
}

impl Assistant {
    pub(super) fn finish_up(&mut self, session: &mut Session, last: PowerAction) -> Reply {
        let list = self.look_up("apt list --upgradable 2>/dev/null").stdout;
        let count = list.lines().filter(|l| l.contains("[upgradable")).count();
        let goes = match last {
            PowerAction::Restart => t!("finish.and_restart"),
            _ => t!("finish.and_shut_down"),
        };
        let mut text = match count {
            0 => t!("finish.look_for_updates", goes = goes),
            n => t!("finish.updates", count = n, goes = goes),
        };
        let unsaved: Vec<String> = self
            .windows()
            .iter()
            .filter(|window| seems_unsaved(&window.title))
            .map(|window| window.app.clone())
            .collect();
        if !unsaved.is_empty() {
            let apps = super::changed::some_of(&unsaved, 3);
            text.push(' ');
            text.push_str(&t!("finish.unsaved", apps = apps));
        }
        if let Some(wrong) = self.check_the_computer().wrong.first() {
            text.push(' ');
            text.push_str(&t!("finish.also_wrong", wrong = wrong));
        }
        if self.is_private() {
            text.push_str(t!("engine.this_private_chat_goes_too"));
        }
        let plan = Plan::new(goes, self.update_commands(upkeep::UPDATE));
        let (plan, notes) = match self.fit(session, plan) {
            Ok(fitting) => fitting,
            Err((_, problem)) => return Reply::sorry(problem.meaning),
        };
        if !notes.is_empty() {
            text.push(' ');
            text.push_str(&notes);
        }
        session.pending = Some(Pending::PowerAfter(plan, last));
        let alone = match last {
            PowerAction::Restart => (t!("finish.only_restart"), "restart the computer"),
            _ => (t!("finish.only_shut_down"), "shut down the computer"),
        };
        Reply::ask(text, "yes").choice(alone.0, alone.1)
    }

    /// The yes was for all of it. When something went wrong, the computer
    /// stays on, so that there is something to read.
    pub(super) fn then_power(
        &mut self,
        session: &mut Session,
        plan: &Plan,
        last: PowerAction,
        progress: OnProgress,
    ) -> Reply {
        let mut reply = self.run_plan(session, plan, progress);
        if !reply.ok {
            reply.text = [&reply.text, " ", t!("finish.stays_on")].concat();
            return reply;
        }
        self.do_power(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_before_the_end_is_heard() {
        use PowerAction::{Restart, ShutDown};
        for (text, wanted) in [
            ("finish up and shut down", Some(ShutDown)),
            (
                "update everything and then shut down the computer",
                Some(ShutDown),
            ),
            ("install the updates and turn off the pc", Some(ShutDown)),
            ("shut the computer down after updating", Some(ShutDown)),
            (
                "wrap everything up and turn it off for the night",
                Some(ShutDown),
            ),
            ("once the updates are done, power off", Some(ShutDown)),
            ("update and restart", Some(Restart)),
            ("clean up, then reboot", Some(Restart)),
            ("shut down", None),
            ("restart to finish the update", None),
            ("update everything", None),
            ("turn off automatic updates", None),
            ("why did it shut down after the update", None),
            ("don't shut down after the update", None),
            ("clean up my downloads", None),
        ] {
            assert_eq!(understand(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_star_before_the_name_means_unsaved() {
        assert!(seems_unsaved("*notes.txt - Text Editor"));
        assert!(!seems_unsaved("notes.txt - Text Editor"));
    }
}
