//! The key that opens TalkOS.
//!
//! Super+Space always does. A tap of Super alone does too for whoever wants
//! it, on the bare screen and on Ubuntu's usual desktop alike: how the screen
//! looks and which key opens this window are two different choices.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::spoken_key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// Which key is it?
    Which,
    /// Whether Super alone opens TalkOS. Otherwise it is Ubuntu's.
    Super(bool),
}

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
        if wants && to_ubuntu {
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

impl Assistant {
    pub(super) fn open_key(&mut self, wish: Wish) -> Reply {
        match wish {
            Wish::Which => {
                let ours = self.super_is_ours();
                let reply = Reply::say(self.keys_in_words()).for_anyone();
                match ours {
                    true => reply.choice("Give Super back to Ubuntu", "give super back to ubuntu"),
                    false => {
                        reply.choice("Let Super open you too", "use the super key to open you")
                    }
                }
            }
            Wish::Super(on) => {
                let command = |on: bool| format!("gsettings set org.talkos.desktop super-key {on}");
                let before = self.super_is_ours();
                let outcome = self.run_quietly(&command(on));
                if !outcome.success() {
                    return Reply::sorry("The key didn't change.").details(outcome.stderr);
                }
                let says = self.keys_in_words();
                let about = "the key that opens me".to_string();
                self.remember_change(&says, about, Vec::new(), vec![command(before)])
            }
        }
    }

    fn super_is_ours(&self) -> bool {
        let now = self.run_quietly("gsettings get org.talkos.desktop super-key");
        now.stdout.trim() == "true"
    }

    /// Which keys open this window, as things are now.
    pub(super) fn keys_in_words(&self) -> String {
        let key = spoken_key(&self.settings.desktop.hotkey);
        if self.super_is_ours() {
            format!(
                "A tap of Super, the Windows key, opens me, and so does {key}. Two quick taps \
                 show all your windows."
            )
        } else {
            format!("{key} opens me. Super is the Windows key, and alone it's Ubuntu's.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_asked_for_in_many_ways() {
        for text in [
            "what key opens you?",
            "which key opens the smart terminal",
            "what's the shortcut to open talkos",
            "how do i open you",
            "what is the action key",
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
        for text in [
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
