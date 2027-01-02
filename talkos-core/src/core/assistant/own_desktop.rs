// ============================================================================
// File: talkos-core/src/core/assistant/own_desktop.rs
// Module: Own Desktop
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// TalkOS on a desktop of its own, with the web beside it and everything else
// on a usual one, or as a window among the others.
//
//   - The desktop does it, and here is how to ask for it: a switch in the
//     settings (org.talkos.desktop) that the desktop part of TalkOS reads.
//   - Limit: with an older desktop part the switch isn't there. Then the
//     answer says that the new part is needed.
// ============================================================================

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::t;

/// What a button says to put TalkOS on its own desktop.
pub(super) const TAKE: &str = "take your own desktop";
/// What a button says to make it a window again.
pub(super) const WINDOW: &str = "go back to being a window";
/// The switch: "own", "window", or empty before anybody decided.
const KEY: &str = "org.talkos.desktop own-desktop";
/// The names of the three desktops.
const NAMES: &str = "org.talkos.desktop own-names";
/// The name of Paco's desktop. It is the same in every language, until the
/// user gives it another.
const HIS: &str = "TalkOS";

/// Returns whether TalkOS should have its own desktop (true) or be a window
/// (false), or None when the text asks for neither.
pub(super) fn understand(text: &str) -> Option<bool> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let all: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .collect();
    let words: Vec<&str> = all
        .iter()
        .copied()
        .filter(|w| !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let asks = [
        "what", "what's", "why", "how", "does", "do", "is", "are", "where", "who", "which", "did",
        "have",
    ];
    if words.len() > 18 || words.first().is_some_and(|w| asks.contains(w)) {
        return None;
    }
    // His name says hello as often as it names him, so `words` is without it.
    // It counts here, and so this looks at all of the words.
    const HIM: &[&str] = &[
        "you", "your", "yours", "yourself", "you're", "paco", "paco's", "talkos", "terminal",
    ];
    let him = all.iter().any(|w| HIM.contains(w));
    let as_window = has(&["window"])
        && [
            "a window",
            "window mode",
            "normal window",
            "as window",
            "your window back",
        ]
        .iter()
        .any(|said| low.contains(said));
    // "Be a window again", "go back to being a window".
    if as_window
        && has(&[
            "be", "become", "being", "back", "again", "mode", "just", "only", "live", "stay",
        ])
        && (him || has(&["be", "being", "mode"]))
        && !has(&["open", "close", "move", "make", "new"])
    {
        return Some(false);
    }
    let desktop = has(&["desktop", "desktops", "workspace", "workspaces"]);
    let whole = has(&["own", "yourself", "dedicated", "private"]) && him
        || low.contains("own desktop") && has(&["mode", "layout"])
        || has(&["3", "three"]) && has(&["mode", "layout", "setup", "system", "look"]);
    if !desktop || !whole {
        return None;
    }
    // "Close your own desktop" is as good a no as "stop having one".
    const NOT: &[&str] = &[
        "don't",
        "dont",
        "not",
        "stop",
        "without",
        "off",
        "leave",
        "close",
        "undo",
        "remove",
        "drop",
        "quit",
        "end",
        "disable",
        "never",
        "shouldn't",
    ];
    // An app or a file that opens there is something else.
    if has(&[
        "open",
        "called",
        "named",
        "rename",
        "move",
        "folder",
        "file",
        "wallpaper",
    ]) {
        return None;
    }
    Some(!has(NOT))
}

impl Assistant {
    /// Whether TalkOS has its own desktop now, or None if the desktop part
    /// doesn't know the switch.
    pub(super) fn has_its_own_desktop(&self) -> Option<bool> {
        let now = self.look_up(&format!("gsettings get {KEY}"));
        let now = now.success().then_some(now.stdout)?;
        Some(now.trim().trim_matches('\'') == "own")
    }

    /// Returns the command that gives it a desktop of its own, or makes it a
    /// window.
    pub(super) fn way_command(own: bool) -> String {
        format!("gsettings set {KEY} {}", if own { "own" } else { "window" })
    }

    /// Gives the three desktops names in the user's language, as long as nobody
    /// chose others.
    fn name_the_three(&self) {
        // The signs that would end the name too early are taken out of it.
        let quoted = |name: &str| format!("'{}'", name.replace(['"', '\\', '\''], ""));
        let list = |names: [&str; 3]| format!("[{}]", names.map(quoted).join(", "));
        let ours = list([t!("own_desktop.web"), HIS, t!("own_desktop.usual")]);
        let at_first = list(["Web", HIS, "Desktop"]);
        if ours == at_first {
            return;
        }
        let now = self.look_up(&format!("gsettings get {NAMES}"));
        if now.success() && now.stdout.trim() == at_first {
            self.run_quietly(&format!("gsettings set {NAMES} {}", quote(&ours)));
        }
    }

    /// Switches between its own desktop and a window, and returns the answer
    /// with the way back. If it is so already, only that is said.
    pub(super) fn own_desktop(&mut self, own: bool) -> Reply {
        let Some(now) = self.has_its_own_desktop() else {
            return Reply::sorry(t!("desktops.needs_the_new_part"));
        };
        if now == own {
            return Reply::say(match own {
                true => t!("own_desktop.has_one"),
                false => t!("own_desktop.is_a_window"),
            });
        }
        self.name_the_three();
        if !self.run_quietly(&Self::way_command(own)).success() {
            return Reply::sorry(t!("desktops.needs_the_new_part"));
        }
        self.desktop_names = None;
        let says = match own {
            true => t!("own_desktop.is_there"),
            false => t!("own_desktop.is_a_window_again"),
        };
        let back = Self::way_command(!own);
        self.remember_change(says, t!("own_desktop.about").into(), Vec::new(), vec![back])
    }

    /// Decides where TalkOS starts out: who is new gets the three desktops, and
    /// who has it some other way already keeps that. Only decided once, while
    /// the switch is still empty.
    pub fn finds_its_place(&self) {
        let now = self.look_up(&format!("gsettings get {KEY}"));
        if now.success() && now.stdout.trim() == "''" {
            self.name_the_three();
            self.run_quietly(&Self::way_command(self.is_new_here()));
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Both wishes are read in many wordings, and other talk about desktops is
    /// left alone.
    #[test]
    fn one_of_its_own_or_a_window() {
        for (said, own) in [
            (TAKE, Some(true)),
            ("i want you to have your own desktop", Some(true)),
            (
                "paco should live on his own desktop, give yourself one",
                Some(true),
            ),
            ("get a whole desktop to yourself", Some(true)),
            ("three desktop mode please", Some(true)),
            ("turn on own desktop mode", Some(true)),
            (WINDOW, Some(false)),
            ("be a window among my others", Some(false)),
            ("just be a normal window again", Some(false)),
            ("i don't want you to have your own desktop", Some(false)),
            ("turn own desktop mode off", Some(false)),
            // Something else.
            ("make a new desktop", None),
            ("open firefox on your own desktop", None),
            ("how many desktops do i have", None),
            ("do you have your own desktop?", None),
            ("make a window bigger", None),
            ("open a window on desktop 3", None),
            ("put this on my own desktop", None),
        ] {
            assert_eq!(understand(said), own, "{said}");
        }
    }
}

// END OF FILE
