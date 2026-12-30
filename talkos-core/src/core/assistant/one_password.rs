//! One password, and then one click for a while.
//!
//! What stays is a time and never the password: `sudo` remembers that somebody
//! typed it, in one hidden terminal that belongs to one window. See
//! [`Kept`](crate::core::exec::one_job::Kept). Here is how long that lasts, and
//! how it is taken back.

use super::engine::Assistant;
use super::menu::{self, Row};
use super::reply::Reply;
use super::timer;
use crate::core::exec::one_job;
use crate::core::settings::PasswordLasts;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Lasts(PasswordLasts),
    LockNow,
}

/// What the button beside the time that is left says.
pub const LOCK_NOW: &str = "forget my password now";

/// "Keep my password for an hour", "ask for my password every time", "forget
/// my password now".
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\u{2019}', '\''], "");
    let words: Vec<String> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect();
    if words.len() > 16 {
        return None;
    }
    let (length, rest) = timer::length_in(&words);
    let has = |any: &[&str]| rest.iter().any(|word| any.contains(&word.as_str()));
    if !has(&["password", "sudo", "admin", "administrator"]) {
        return None;
    }
    const SMALL: &[&str] = &[
        "ask",
        "asked",
        "asking",
        "me",
        "for",
        "my",
        "the",
        "password",
        "sudo",
        "admin",
        "administrator",
        "every",
        "time",
        "each",
        "always",
        "keep",
        "stay",
        "stays",
        "leave",
        "it",
        "open",
        "unlocked",
        "unlock",
        "until",
        "till",
        "i",
        "lock",
        "once",
        "again",
        "after",
        "remember",
        "remembered",
        "dont",
        "not",
        "to",
        "a",
        "is",
        "enough",
        "please",
        "paco",
        "type",
        "typed",
        "you",
        "want",
        "be",
        "now",
        "forget",
        "let",
        "last",
        "lasts",
        "good",
        "only",
        "right",
        "away",
        "command",
        "commands",
        "that",
        "one",
        "and",
        "then",
        "with",
        "job",
        "of",
        "locks",
        "screen",
        "in",
        "stop",
    ];
    if !rest.iter().all(|word| SMALL.contains(&word.as_str())) {
        return None;
    }
    let not = has(&["dont", "not", "stop"]);
    if let Some(seconds) = length.filter(|seconds| *seconds > 0) {
        return Some(Wish::Lasts(PasswordLasts::Seconds(seconds as u64)));
    }
    if has(&["until", "till"]) && has(&["lock", "locks"]) {
        return Some(Wish::Lasts(PasswordLasts::UntilLocked));
    }
    let each = has(&["always"]) || has(&["every", "each"]) && has(&["time", "command", "job"]);
    if each && has(&["ask", "asked", "asking", "want"]) {
        return Some(Wish::Lasts(match not {
            true => PasswordLasts::default(),
            false => PasswordLasts::EveryTime,
        }));
    }
    let away = has(&["forget"]) || has(&["lock"]);
    (away && !not && rest.len() < 7).then_some(Wish::LockNow)
}

/// "15 minutes", "1 hour"
fn in_words(seconds: u64) -> String {
    let seconds = i64::try_from(seconds).unwrap_or(i64::MAX);
    let length = chrono::Duration::try_seconds(seconds).unwrap_or(chrono::Duration::MAX);
    timer::in_words(length)
}

impl PasswordLasts {
    /// `None` for no longer than its job.
    pub(super) fn seconds(self) -> Option<u64> {
        match self {
            Self::EveryTime => None,
            Self::Seconds(seconds) => Some(seconds),
            Self::UntilLocked => Some(one_job::UNTIL_LOCKED),
        }
    }
}

/// Said once, right where the password was typed.
pub(super) fn is_enough(lasts: PasswordLasts, reply: &mut Reply) {
    let says = match lasts {
        PasswordLasts::EveryTime => return,
        PasswordLasts::Seconds(seconds) => {
            t!("one_password.is_enough_for", time = in_words(seconds))
        }
        PasswordLasts::UntilLocked => t!("one_password.is_enough_until_locked").to_string(),
    };
    // On a line of its own: it's about the password, and not about what was
    // done with it.
    if !reply.text.is_empty() {
        reply.text.push_str("\n\n");
    }
    reply.text.push_str(&says);
}

/// For the sign in the window: how long is left. `None` in there is until it
/// is locked.
pub fn left(seconds: u64) -> String {
    match seconds {
        // Nobody waits for years.
        s if s > 10 * 365 * 86_400 => t!("one_password.until_locked").to_string(),
        s if s < 60 => t!("one_password.less_than_a_minute").to_string(),
        s => t!("one_password.left", time = in_words(s / 60 * 60)),
    }
}

impl Assistant {
    pub(super) fn password_wish(&mut self, wish: Wish) -> Reply {
        let lasts = match wish {
            Wish::LockNow => {
                let was_open = one_job::open_for().is_some();
                one_job::close_all();
                return Reply::say(match was_open {
                    true => t!("one_password.locked"),
                    false => t!("one_password.was_locked"),
                });
            }
            Wish::Lasts(lasts) => lasts,
        };
        let mut settings = self.settings.clone();
        settings.commands.password_lasts = lasts;
        if let Err(e) = settings.save() {
            return Reply::sorry(t!("engine.i_couldnt_save_that", e = e));
        }
        self.settings = settings;
        // What is open now was opened for another time.
        one_job::close_all();
        Reply::say(match lasts {
            PasswordLasts::EveryTime => t!("one_password.every_time").to_string(),
            PasswordLasts::Seconds(seconds) => {
                t!("one_password.from_the_next_on", time = in_words(seconds))
            }
            PasswordLasts::UntilLocked => t!("one_password.from_the_next_on_until").to_string(),
        })
    }

    pub(super) fn about_the_password(&self) -> Row {
        let now = self.settings.commands.password_lasts;
        let usual = [
            (PasswordLasts::EveryTime, "ask for my password every time"),
            (
                PasswordLasts::Seconds(5 * 60),
                "one password is enough for 5 minutes",
            ),
            (
                PasswordLasts::Seconds(15 * 60),
                "one password is enough for 15 minutes",
            ),
            (
                PasswordLasts::Seconds(3600),
                "one password is enough for 1 hour",
            ),
            (
                PasswordLasts::UntilLocked,
                "one password is enough until i lock it",
            ),
        ];
        let called = |lasts: PasswordLasts| match lasts {
            PasswordLasts::EveryTime => t!("one_password.ask_each_time").to_string(),
            PasswordLasts::Seconds(seconds) => in_words(seconds),
            PasswordLasts::UntilLocked => t!("one_password.till_i_lock_it").to_string(),
        };
        let mut all: Vec<(String, String)> = usual
            .iter()
            .map(|(lasts, say)| (called(*lasts), (*say).to_string()))
            .collect();
        let mut at = usual.iter().position(|(lasts, _)| *lasts == now);
        // A length of their own has its place as well.
        if let (None, PasswordLasts::Seconds(_)) = (at, now) {
            let own = called(now);
            let say = ["one password is enough for", own.as_str()].join(" ");
            let before = usual.iter().filter(|(lasts, _)| *lasts < now).count();
            all.insert(before, (own, say));
            at = Some(before);
        }
        let all: Vec<(&str, &str)> = all.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        menu::pick(t!("one_password.one_is_enough"), &all, at).more(t!("menu_more.one_password"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_in_words_of_ones_own() {
        use PasswordLasts::{EveryTime, Seconds, UntilLocked};
        for (said, means) in [
            ("ask for my password every time", Some(EveryTime)),
            ("always ask me for the password", Some(EveryTime)),
            ("keep my password for 15 minutes", Some(Seconds(900))),
            (
                "one password is enough for 1 hour 20 minutes",
                Some(Seconds(4800)),
            ),
            ("one password is enough until i lock it", Some(UntilLocked)),
            ("remember sudo for half an hour", Some(Seconds(1800))),
            ("let my password last 90 seconds", Some(Seconds(90))),
            (
                "keep it unlocked for 2 hours with one password",
                Some(Seconds(7200)),
            ),
            ("keep my password until I lock it", Some(UntilLocked)),
            ("don't ask for my password every time", Some(Seconds(900))),
            ("what is my wifi password", None),
            ("set a timer for 15 minutes for the password reset", None),
            ("change my password", None),
            ("how do I change my sudo password", None),
            ("lock the screen in 5 minutes", None),
        ] {
            let means = means.map(Wish::Lasts);
            assert_eq!(understand(said), means, "{said}");
        }
        assert_eq!(understand(LOCK_NOW), Some(Wish::LockNow));
        assert_eq!(understand("lock sudo"), Some(Wish::LockNow));
        assert_eq!(understand("don't forget my password"), None);
    }

    #[test]
    fn what_cant_be_read_in_the_file_is_the_strictest() {
        use PasswordLasts::{EveryTime, Seconds, UntilLocked};
        for lasts in [
            EveryTime,
            Seconds(90),
            Seconds(900),
            Seconds(3600),
            UntilLocked,
        ] {
            assert_eq!(PasswordLasts::from(String::from(lasts)), lasts);
        }
        for text in [
            "",
            "forever",
            "0 minutes",
            "-5 minutes",
            "5",
            "5 minutes or so",
        ] {
            assert_eq!(PasswordLasts::from(text.to_string()), EveryTime, "{text}");
        }
    }

    #[test]
    fn the_time_that_is_left_is_never_too_long() {
        assert!(left(899).contains("14"));
        assert!(!left(59).contains(|c: char| c.is_ascii_digit()));
        assert!(!left(u64::MAX - 5000).contains(|c: char| c.is_ascii_digit()));
    }
}
