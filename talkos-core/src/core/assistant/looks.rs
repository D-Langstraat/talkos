//! Two desktops to choose from: Ubuntu's usual one, and the bare screen.
//!
//! Whoever switches wants to know how to switch back, and "the old desktop"
//! is whichever isn't on now.

use super::engine::Assistant;
use super::reply::Reply;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    /// "What desktops are there?"
    Which,
    /// "The desktop I had before."
    Other,
}

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.len() > 14 || !has(&["desktop", "desktops"]) {
        return None;
    }
    // Things that are on a desktop, or about it.
    let other = [
        "icon",
        "icons",
        "file",
        "files",
        "folder",
        "background",
        "wallpaper",
        "picture",
        "put",
        "color",
        "size",
        "computer",
        "app",
    ];
    if has(&other) {
        return None;
    }
    if has(&["desktops"]) && has(&["what", "which", "are", "have", "show", "list"]) {
        return Some(Wish::Which);
    }
    let before = has(&[
        "old", "other", "previous", "before", "back", "last", "earlier",
    ]);
    // These say which one they mean.
    let named = has(&[
        "bare", "empty", "minimal", "usual", "normal", "regular", "ubuntu",
    ]);
    (before && !named).then_some(Wish::Other)
}

impl Assistant {
    pub(super) fn looks(&mut self, wish: Wish) -> Reply {
        let bare = self.is_bare();
        match wish {
            Wish::Other => self.bare_desktop(!bare),
            Wish::Which => {
                let (now, other, ask) = match bare {
                    true => (
                        "the bare screen, with only a clock",
                        "Ubuntu's usual one, with its bar, dock and icons",
                        "usual desktop",
                    ),
                    false => (
                        "Ubuntu's usual one, with its bar, dock and icons",
                        "the bare screen, with only a clock",
                        "bare desktop",
                    ),
                };
                Reply::say(format!("Two. You're on {now}. The other is {other}."))
                    .choice("Switch to the other", ask)
                    .for_anyone()
            }
        }
    }

    pub(super) fn is_bare(&self) -> bool {
        let now = self.run_quietly("gsettings get org.talkos.desktop bare");
        now.stdout.trim() == "true"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_desktop_has_many_names() {
        for text in [
            "old desktop",
            "how do I get the other desktop back",
            "how did i get the desktop back we had before",
            "give me the desktop I had before",
            "previous desktop please",
            "switch the desktop back",
        ] {
            assert_eq!(understand(text), Some(Wish::Other), "{text}");
        }
        assert_eq!(understand("what desktops are there?"), Some(Wish::Which));
        for text in [
            "bare desktop",
            "put the file back on the desktop",
            "change the desktop background back",
            "what is on my desktop",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
