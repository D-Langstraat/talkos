//! "Always log out without asking": the question before the computer goes away
//! can stop, for each way on its own. It still comes when something would be
//! cut off, and when it was me who guessed that this is what was meant.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::PowerAction;
use crate::core::exec::always;
use crate::t;

/// The button beside "yes" and "no".
pub(super) fn label(action: PowerAction) -> Option<&'static str> {
    match action {
        PowerAction::LogOut => Some(t!("going.always_log_out")),
        PowerAction::Restart => Some(t!("going.always_restart")),
        PowerAction::ShutDown => Some(t!("going.always_shut_down")),
        _ => None,
    }
}

/// Which one, and whether it asks from now on.
pub(super) fn understand(text: &str) -> Option<(PowerAction, bool)> {
    let low = text.to_lowercase().replace(['\u{2019}', '\''], "");
    let low = low
        .replace("logout", "log out")
        .replace("shutdown", "shut down");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let pair = |a: &str, b: &str| words.windows(2).any(|w| w == [a, b]);
    let mut which = [
        (
            pair("log", "out") || pair("logging", "out") || pair("log", "me"),
            PowerAction::LogOut,
        ),
        (
            has(&["restart", "restarting", "reboot", "rebooting"]),
            PowerAction::Restart,
        ),
        (
            pair("shut", "down") || pair("shutting", "down") || pair("turn", "off"),
            PowerAction::ShutDown,
        ),
    ]
    .into_iter()
    .filter(|(said, _)| *said);
    let (Some((_, action)), None) = (which.next(), which.next()) else {
        return None;
    };
    const SAYS: &[&str] = &[
        "always",
        "never",
        "dont",
        "do",
        "not",
        "just",
        "please",
        "paco",
        "you",
        "can",
        "could",
        "without",
        "asking",
        "ask",
        "asks",
        "me",
        "first",
        "again",
        "before",
        "when",
        "if",
        "i",
        "say",
        "it",
        "so",
        "that",
        "to",
        "for",
        "a",
        "the",
        "my",
        "computer",
        "pc",
        "machine",
        "question",
        "confirmation",
        "confirming",
        "verification",
        "verifying",
        "from",
        "now",
        "on",
        "should",
        "want",
        "log",
        "logging",
        "out",
        "restart",
        "restarting",
        "reboot",
        "rebooting",
        "shut",
        "shutting",
        "down",
        "turn",
        "off",
        "with",
        "and",
        "then",
        "stop",
        "need",
        "no",
        "go",
        "have",
        "confirm",
        "ok",
    ];
    if words.len() > 18 || !words.iter().all(|w| SAYS.contains(w)) {
        return None;
    }
    let asks = has(&[
        "ask",
        "asking",
        "asks",
        "question",
        "confirmation",
        "confirming",
        "confirm",
        "verification",
        "verifying",
    ]);
    let without = has(&["without", "dont", "never", "stop", "no", "not"]);
    // "Log out without asking" is only about now, unless it says always.
    let lasts = has(&[
        "always", "never", "again", "dont", "stop", "from", "before", "when", "not",
    ]);
    (asks && lasts).then_some((action, !without))
}

impl Assistant {
    /// Whether it was allowed, asked for by the person themselves, and cuts
    /// nothing off.
    pub(super) fn may_just_go(&self, action: PowerAction) -> bool {
        let guessed = self.sensing || self.following || self.stood_for.is_some();
        let allowed = always::going(action);
        !guessed
            && !self.is_private()
            && allowed.is_some_and(|one| self.parts.always.all().contains(&one))
            && self.what_installs().is_none()
    }

    pub(super) fn go_without_asking(&mut self, action: PowerAction, asks: bool) -> Reply {
        let Some(one) = always::going(action) else {
            return Reply::sorry(t!("going.i_ask_again", what = action.describe()));
        };
        let what = one.in_words();
        let done = match asks {
            true => self.parts.always.take_off(&one),
            false => self.parts.always.add([one].into()),
        };
        match (done, asks) {
            (Err(e), _) => Reply::sorry(t!("engine.i_couldnt_change_that", e = e)),
            (Ok(()), true) => Reply::say(t!("going.i_ask_again", what = what)),
            (Ok(()), false) => Reply::say(t!("going.i_wont_ask", what = what)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_to_say_that_it_lasts() {
        let read = |text: &str| understand(text);
        for (text, action, asks) in [
            ("always log out without asking", PowerAction::LogOut, false),
            ("don't ask me before a restart", PowerAction::Restart, false),
            (
                "never ask when I say shut down",
                PowerAction::ShutDown,
                false,
            ),
            (
                "ask me again before you log me out",
                PowerAction::LogOut,
                true,
            ),
        ] {
            assert_eq!(read(text), Some((action, asks)), "{text}");
        }
        for text in [
            "log out",
            "log out without asking",
            "why do you always ask before a restart",
            "always restart the music player without asking",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
