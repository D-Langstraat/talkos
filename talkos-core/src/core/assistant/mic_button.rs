//! The mic beside the line to type in can be hidden and brought back. That is
//! only about the button: whether TalkOS may listen is a switch of its own.

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

/// What it is called on the screen.
const BUTTON: &[&str] = &["button", "icon", "symbol", "picture"];

/// Whether they say "button", which isn't needed and isn't about something
/// else either.
pub(super) fn by_name(text: &str) -> bool {
    text.to_lowercase()
        .split_whitespace()
        .any(|w| BUTTON.contains(&w))
}

/// Whether to show it, when that is what was asked.
pub(super) fn understand(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let the_button = has(BUTTON);
    if !has(&["mic", "microphone", "mike"]) || words.len() > 12 {
        return None;
    }
    let asks = ["what", "what's", "why", "how", "does", "is", "where", "who"];
    if words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    if takes_away(&low, &words) || the_button && has(&["off", "away", "no"]) {
        return Some(false);
    }
    let shown = brings_back(&words) || has(&["want", "see"]) || the_button && has(&["back", "on"]);
    shown.then_some(true)
}

/// Words for taking something out of sight.
pub(super) fn takes_away(low: &str, words: &[&str]) -> bool {
    const AWAY: &[&str] = &[
        "hide", "remove", "delete", "lose", "hidden", "gone", "without", "drop",
    ];
    const TOGETHER: &[&str] = &[
        "get rid",
        "take away",
        "take off",
        "don't show",
        "don't want to see",
        "stop showing",
    ];
    words.iter().any(|w| AWAY.contains(w)) || TOGETHER.iter().any(|said| low.contains(said))
}

/// And for having it back.
pub(super) fn brings_back(words: &[&str]) -> bool {
    const BACK: &[&str] = &["show", "unhide", "bring", "add", "display", "restore"];
    words.iter().any(|w| BACK.contains(w))
}

impl Assistant {
    pub(super) fn show_mic_button(&mut self, shown: bool) -> Reply {
        let before = std::mem::replace(&mut self.settings.window.shows_mic, shown);
        if let Err(e) = self.settings.save() {
            self.settings.window.shows_mic = before;
            return Reply::sorry(t!("copying.i_couldnt_keep_that", e = e));
        }
        match shown {
            true => Reply::say(t!("mic_button.is_there"))
                .choice(t!("mic_button.hide_it"), "hide the mic button"),
            false => Reply::say(t!("mic_button.is_hidden"))
                .choice(t!("mic_button.show_it"), "show the mic button"),
        }
        .for_anyone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_is_one_thing_and_listening_another() {
        for (said, shown) in [
            ("hide the mic button", Some(false)),
            ("get rid of the microphone icon", Some(false)),
            ("i don't want to see the mic", Some(false)),
            ("remove the mic", Some(false)),
            ("turn the mic button off", Some(false)),
            ("show the mic button", Some(true)),
            ("bring the mic back", Some(true)),
            ("put the mic icon back", Some(true)),
            // The switch for listening.
            ("microphone off", None),
            ("turn the mic on", None),
            ("mute the mic", None),
            ("what does the mic button do", None),
            ("hide the dock", None),
        ] {
            assert_eq!(understand(said), shown, "{said}");
        }
    }
}
