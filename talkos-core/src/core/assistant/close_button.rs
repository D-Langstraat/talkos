// ============================================================================
// File: talkos-core/src/core/assistant/close_button.rs
// Module: Close Button (assistant wish)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Hides and shows the small x that closes the settings menu.
//
//   - Safe to hide: Esc and a press beside the menu close it too, so nobody
//     is locked in without it.
//   - How it fits in: `understand` reads the sentence, `show_the_x` saves
//     the choice in the settings.
// ============================================================================

use super::again::CHATTER;
use super::engine::Assistant;
use super::mic_button::{brings_back, by_name, takes_away};
use super::reply::Reply;
use crate::t;

/// Returns whether to show the x, or None if that is not what was asked.
///
/// `in_the_menu` is true for what is typed there, where nobody says which x.
pub(super) fn understand(text: &str, in_the_menu: bool) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{d7}')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let the_x = has(&["x", "\u{d7}", "cross"]) || has(&["close", "closing"]) && by_name(text);
    let there = in_the_menu || has(&["menu", "settings"]);
    if !the_x || !there || words.len() > 14 {
        return None;
    }
    let asks = ["what", "what's", "why", "how", "does", "is", "where", "who"];
    if words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    if takes_away(&low, &words) || has(&["off", "away", "no"]) {
        return Some(false);
    }
    (brings_back(&words) || has(&["want", "need", "back"])).then_some(true)
}

impl Assistant {
    /// Shows or hides the x, saves that and returns the answer with a button
    /// for the other way. If it can't be saved, the old choice stays.
    pub(super) fn show_the_x(&mut self, shown: bool) -> Reply {
        let before = std::mem::replace(&mut self.settings.window.no_x_in_the_menu, !shown);
        if let Err(e) = self.settings.save() {
            self.settings.window.no_x_in_the_menu = before;
            return Reply::sorry(t!("copying.i_couldnt_keep_that", e = e));
        }
        match shown {
            true => Reply::say(t!("close_button.is_there"))
                .choice(t!("mic_button.hide_it"), "hide the x of the settings menu"),
            false => Reply::say(t!("close_button.is_gone"))
                .choice(t!("mic_button.show_it"), "show the x of the settings menu"),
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

    /// Only a sentence about the x of the settings menu is understood, and no
    /// other x.
    #[test]
    fn it_is_the_x_of_the_menu_and_no_other() {
        for (said, in_the_menu, shown) in [
            (
                "can you remove the x from the settings menu?",
                false,
                Some(false),
            ),
            ("hide the close button in your menu", false, Some(false)),
            ("get rid of that cross in the settings", false, Some(false)),
            ("i don't want to see the x", true, Some(false)),
            ("lose the x", true, Some(false)),
            ("show the x of the settings menu", false, Some(true)),
            ("put the x back in the menu", false, Some(true)),
            ("i want the x back", true, Some(true)),
            // Somewhere else, or something else.
            ("lose the x", false, None),
            ("close the settings menu", false, None),
            ("what does the x in the menu do", false, None),
            ("remove the settings menu from the bar", false, None),
            ("solve x for me", true, None),
        ] {
            assert_eq!(understand(said, in_the_menu), shown, "{said}");
        }
    }
}

// END OF FILE
