// ============================================================================
// File: talkos-core/src/core/assistant/open_key.rs
// Module: Opening Key
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The key that opens TalkOS.
//
//   - Super+Space does it, as long as nobody chose another. A tap of Super
//     alone does too for whoever wants it, whatever the desktop looks like:
//     that and the first key are two different choices.
//   - Super and Tab together can show all windows or switch apps. That is
//     another choice here.
//   - How it works: the choices are switches in the settings of the desktop
//     part (org.talkos.desktop), and each change can be undone.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::spoken_key;
use crate::t;

/// What someone wants to know or change about the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// Which key is it?
    Which,
    /// Whether Super alone opens TalkOS. Otherwise it is Ubuntu's.
    Super(bool),
    /// Whether Super and Tab show all windows. Otherwise they switch apps.
    SuperTab(bool),
    /// The key does nothing, or not what it should.
    Broken,
}

/// The switch that turns all add-ons of the desktop off. After its desktop
/// crashed once, Ubuntu starts without any add-on until someone says
/// otherwise. Super is Ubuntu's again then.
const ADD_ONS: &str = "org.gnome.shell disable-user-extensions";

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads what is wanted about the opening key, or returns None if the text is
/// about another key or something else. The order of the checks matters: Tab
/// first, then a key that is broken, then who gets Super.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("talk os", "talkos");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 16 {
        return None;
    }
    let ours = has(&["you", "talkos", "paco", "yourself"]) || low.contains("smart terminal");
    let key = has(&["key", "keys", "shortcut", "hotkey", "button"]);
    // The key, not something that is super.
    let the_super = low.contains("windows key")
        || low.contains("win key")
        || words.iter().enumerate().any(|(i, word)| {
            let next = words.get(i + 1).copied().unwrap_or("key");
            *word == "super" && ["key", "back", "to", "should", "opens", "button"].contains(&next)
        });
    let asks = has(&["what", "what's", "whats", "which", "how"]);
    let tab = has(&["tab"]) && (has(&["super", "windows", "win"]) || low.contains("super tab"));
    if tab && !has(&["browser", "firefox", "alt"]) {
        if asks {
            return Some(Wish::Which);
        }
        if has(&[
            "switch", "switches", "apps", "ubuntu", "ubuntu's", "back", "stop", "don't", "dont",
            "normal", "flip", "flips", "off", "original",
        ]) {
            return Some(Wish::SuperTab(false));
        }
        return has(&["all", "overview", "windows", "show", "shows", "on"])
            .then_some(Wish::SuperTab(true));
    }
    // "What do the keys do?"
    if asks && (low.ends_with("keys do") || (has(&["keys", "shortcuts"]) && words.len() <= 5)) {
        return Some(Wish::Which);
    }
    let broken = has(&["fix", "broken", "dead", "stopped", "broke", "nothing"])
        || [
            "doesn't work",
            "does not work",
            "doesnt work",
            "not working",
            "isn't working",
            "doesn't open",
            "does not open",
            "doesnt open",
            "won't open",
            "wont open",
            "no longer opens",
            "quit working",
        ]
        .iter()
        .any(|p| low.contains(p));
    if broken && (the_super || low.contains("super key") || key && ours) {
        return Some(Wish::Broken);
    }
    let opens = has(&[
        "open", "opens", "start", "starts", "bring", "brings", "show", "shows", "get", "call",
        "launch", "use", "for",
    ]);
    if the_super && !asks {
        let to_ubuntu = has(&[
            "ubuntu",
            "ubuntu's",
            "overview",
            "activities",
            "gnome",
            "normal",
            "stop",
            "don't",
            "dont",
            "not",
            "no",
            "off",
            "original",
        ]);
        let wants = has(&[
            "use", "make", "let", "should", "want", "give", "have", "set", "stop", "don't", "dont",
            "turn", "back", "opens", "open", "put",
        ]);
        // "Give the Super key back" is for the desktop, "give me" is for them.
        let gives_up = has(&["give"]) && has(&["back"]) && !has(&["me"]);
        if wants && to_ubuntu || gives_up {
            return Some(Wish::Super(false));
        }
        return (wants && (ours || low.contains("use the") || low.contains("back")))
            .then_some(Wish::Super(true));
    }
    let named = low.contains("action key") || low.contains("quick key");
    let how_to = [
        "how do i open you",
        "how do i open talkos",
        "how do i get you back",
    ]
    .iter()
    .any(|start| low.starts_with(start));
    ((asks && key && opens && ours) || (asks && named) || how_to).then_some(Wish::Which)
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Answers the question or makes the change, and returns the answer with
    /// the way back.
    pub(super) fn open_key(&mut self, wish: Wish) -> Reply {
        match wish {
            Wish::Which => {
                let reply = Reply::say(self.keys_in_words()).for_anyone();
                let reply = match self.key_is_ours("super-key") {
                    true => reply.choice(
                        t!("open_key.give_the_super_key_back"),
                        "give the super key back",
                    ),
                    false => reply.choice(
                        t!("open_key.let_super_open_you_too"),
                        "use the super key to open you",
                    ),
                };
                match self.key_is_ours("super-tab") {
                    true => reply.choice(
                        t!("open_key.let_super_and_tab_switch_apps"),
                        "let super tab switch apps",
                    ),
                    false => reply.choice(
                        t!("open_key.let_super_and_tab_show_all"),
                        "super tab shows all windows",
                    ),
                }
            }
            Wish::Broken => self.mend_the_key(),
            Wish::Super(on) | Wish::SuperTab(on) => {
                let key = match wish {
                    Wish::Super(_) => "super-key",
                    _ => "super-tab",
                };
                let command = |on: bool| format!("gsettings set org.talkos.desktop {key} {on}");
                // The key may have been left without any job. Then it gets its
                // usual one back first.
                if key == "super-key" {
                    self.look_up(
                        "[ \"$(gsettings get org.gnome.mutter overlay-key 2>/dev/null)\" = \"''\" ] \
                         && gsettings reset org.gnome.mutter overlay-key",
                    );
                }
                let before = self.key_is_ours(key);
                let outcome = self.run_quietly(&command(on));
                if !outcome.success() {
                    return Reply::sorry(t!("open_key.the_key_didnt_change"))
                        .details(outcome.stderr);
                }
                let says = self.keys_in_words();
                let about = "the keys".to_string();
                self.remember_change(&says, about, Vec::new(), vec![command(before)])
            }
        }
    }

    /// Whether Ubuntu runs without the add-ons that someone has switched on.
    pub(super) fn add_ons_are_off(&self) -> bool {
        self.parts.desktop.has_preferences()
            && self
                .look_up(&format!("gsettings get {ADD_ONS}"))
                .stdout
                .trim()
                == "true"
    }

    /// Finds out why the key does nothing and returns the answer. If the
    /// add-ons are off, they are switched on again. Otherwise it only tells
    /// which key opens TalkOS.
    fn mend_the_key(&mut self) -> Reply {
        let key = spoken_key(&self.settings.desktop.hotkey);
        if self.add_ons_are_off() {
            let outcome = self.run_quietly(&format!("gsettings set {ADD_ONS} false"));
            if !outcome.success() {
                return Reply::sorry(t!("open_key.i_couldnt_switch_the_add_ons"))
                    .details(outcome.stderr);
            }
            let says = t!("open_key.the_desktop_had_crashed_and_switched");
            return self.remember_change(
                says,
                "the add-ons of the desktop".into(),
                Vec::new(),
                vec![format!("gsettings set {ADD_ONS} true")],
            );
        }
        if !self.key_is_ours("super-key") {
            return Reply::say(t!("open_key.opens_me_the_windows_key_alone", key = key)).choice(
                t!("open_key.let_it_open_you_too"),
                "use the super key to open you",
            );
        }
        Reply::say(t!("open_key.it_should_open_me_if_it", key = key))
    }

    /// Whether TalkOS has this key. `key` is the name of the switch,
    /// "super-key" or "super-tab".
    pub(super) fn key_is_ours(&self, key: &str) -> bool {
        let now = self.look_up(&format!("gsettings get org.talkos.desktop {key}"));
        now.stdout.trim() == "true"
    }

    /// Returns the sentences that tell which keys open this window and what
    /// Super and Tab do, as things are now.
    pub(super) fn keys_in_words(&self) -> String {
        let key = spoken_key(&self.settings.desktop.hotkey);
        let opens = match self.key_is_ours("super-key") {
            true if self.add_ons_are_off() => {
                t!("open_key.opens_me_the_windows_key_alone_2", key = key)
            }
            true => {
                t!("open_key.a_tap_of_super_the_windows", key = key)
            }
            false => {
                t!("open_key.opens_me_super_is_the_windows", key = key)
            }
        };
        let tab = match self.key_is_ours("super-tab") {
            true => t!("open_key.super_and_tab_show_all_your"),
            false => t!("open_key.super_and_tab_switch_between_apps"),
        };
        t!(
            "open_key.alt_and_tab_switch_between_windows",
            opens = opens,
            tab = tab
        )
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A key that does nothing is noticed, and other broken keys are left
    /// alone.
    #[test]
    fn a_dead_key_is_noticed() {
        for text in [
            "the windows key doesn't open you anymore",
            "fix the windows key",
            "my super key is dead",
            "the key to open you is not working",
        ] {
            assert_eq!(understand(text), Some(Wish::Broken), "{text}");
        }
        assert_eq!(understand("my car key is broken"), None);
        assert_eq!(understand("fix the page about keys"), None);
    }

    /// Questions, both choices and their way back are understood in many
    /// wordings.
    #[test]
    fn the_key_is_asked_for_in_many_ways() {
        for text in [
            "what key opens you?",
            "which key opens the smart terminal",
            "what's the shortcut to open talkos",
            "how do i open you",
            "what is the action key",
            "what do the keys do?",
            "what is win key tab do",
            "what does super tab do",
        ] {
            assert_eq!(understand(text), Some(Wish::Which), "{text}");
        }
        for text in [
            "use the super key to open you",
            "use the windows key to open you",
            "i want super to open the smart terminal",
            "make the super key open talkos",
            "i want my super key back for you",
        ] {
            assert_eq!(understand(text), Some(Wish::Super(true)), "{text}");
        }
        for text in [
            "give super back to ubuntu",
            "stop using the super key",
            "the super key should open the overview",
            "don't use the windows key",
        ] {
            assert_eq!(understand(text), Some(Wish::Super(false)), "{text}");
        }
        for (text, on) in [
            ("let super tab switch apps", false),
            ("make windows key tab switch between apps again", false),
            ("super tab shows all windows", true),
            ("make super tab show the overview", true),
        ] {
            assert_eq!(understand(text), Some(Wish::SuperTab(on)), "{text}");
        }
        for text in [
            "open a new tab in firefox",
            "make the super mario folder",
            "how do i open a file",
            "what is the super key",
            "which key is escape",
            "open the super mario folder",
            "remove my openai key",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}

// END OF FILE
