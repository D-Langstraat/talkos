//! TalkOS on a desktop of its own, with the web beside it and everything else
//! on a usual one, or as a window among the others. The desktop does it, and
//! here is how to ask for it.

use super::again::CHATTER;
use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::t;

pub(super) const TAKE: &str = "take your own desktop";
pub(super) const WINDOW: &str = "go back to being a window";
const KEY: &str = "org.talkos.desktop own-desktop";
const NAMES: &str = "org.talkos.desktop own-names";
/// The name of his is the same in every language, until they give it another.
const HIS: &str = "TalkOS";

/// Whether it should have one, when that is what they say.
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
    // His name says hello as often as it names him, so it only counts here.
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
    pub(super) fn has_its_own_desktop(&self) -> Option<bool> {
        let now = self.look_up(&format!("gsettings get {KEY}"));
        let now = now.success().then_some(now.stdout)?;
        Some(now.trim().trim_matches('\'') == "own")
    }

    pub(super) fn way_command(own: bool) -> String {
        format!("gsettings set {KEY} {}", if own { "own" } else { "window" })
    }

    /// The three names in their language, as long as nobody chose others.
    fn name_the_three(&self) {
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

    /// Where it starts out: who is new gets the three desktops, and who has it
    /// some other way already keeps that. Only decided once.
    pub fn finds_its_place(&self) {
        let now = self.look_up(&format!("gsettings get {KEY}"));
        if now.success() && now.stdout.trim() == "''" {
            self.name_the_three();
            self.run_quietly(&Self::way_command(self.is_new_here()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    /// A button whose words are only half understood does nothing.
    #[test]
    fn the_buttons_say_it_whole() {
        use super::super::reading;
        for said in [TAKE, WINDOW] {
            let read = reading::of(said).unwrap();
            assert!(reading::left_over(said, &read).is_empty(), "{said}");
        }
    }
}
