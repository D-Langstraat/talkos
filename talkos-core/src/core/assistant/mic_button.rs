// ============================================================================
// File: talkos-core/src/core/assistant/mic_button.rs
// Module: Mic Button (shown or hidden)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The mic beside the line to type in can be hidden and brought back. That is
// only about the button: whether TalkOS may listen is a switch of its own.
//
//   - How it fits in: the engine asks `understand` about a sentence and then
//     calls `show_mic_button`, which keeps the choice in the settings.
//   - `takes_away` and `brings_back` also serve the close button and the
//     clock, which are hidden with the same words.
// ============================================================================

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::t;

/// What the button is called on the screen.
const BUTTON: &[&str] = &["button", "icon", "symbol", "picture"];

/// Whether they say "button" or a word like it. That isn't needed to mean the
/// button, and isn't about something else either.
pub(super) fn by_name(text: &str) -> bool {
    text.to_lowercase()
        .split_whitespace()
        .any(|w| BUTTON.contains(&w))
}

/// Returns whether the button should be shown (true) or hidden (false), or
/// None when the text asks for neither.
///
/// "Off" and "on" only count when they say "button". "Turn the mic off" is
/// about listening.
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

/// Whether something should go out of sight. `low` is the whole sentence in
/// small letters and `words` are its words.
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

/// Whether something hidden should be shown again, going by its words.
pub(super) fn brings_back(words: &[&str]) -> bool {
    const BACK: &[&str] = &["show", "unhide", "bring", "add", "display", "restore"];
    words.iter().any(|w| BACK.contains(w))
}

impl Assistant {
    /// Shows or hides the button and keeps that in the settings. If it can not
    /// be saved, the button stays as it was and the answer says why.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Words about the button are read, and those about listening are left
    /// alone.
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

// END OF FILE
