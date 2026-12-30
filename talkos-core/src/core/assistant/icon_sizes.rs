// ============================================================================
// File: talkos-core/src/core/assistant/icon_sizes.rs
// Module: Icon Sizes (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Make these icons smaller", "fit more on one page". There are icons in the
// list of apps, in the dock and on the desktop, and people mostly don't say
// which.
//
//   - What they do say about them tells: only the list of apps has pages.
//   - When nothing tells, the likeliest one is changed and the other two are
//     offered as buttons.
//   - Limit: the rule counts only when it knows every word of the sentence.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::preferences::{Ask, To};
use crate::t;

/// Which icons are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    Apps,
    Dock,
    Desktop,
}

/// What someone wants: which icons, and what size.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Wish {
    /// None when they didn't say which.
    pub which: Option<Which>,
    pub to: To,
}

const SMALLER: &[&str] = &[
    "smaller", "small", "tiny", "tinier", "shrink", "reduce", "decrease", "compact", "littler",
];
const BIGGER: &[&str] = &[
    "bigger", "big", "larger", "large", "huge", "enlarge", "increase", "grow",
];
const USUAL: &[&str] = &["normal", "usual", "default", "regular", "reset", "original"];
/// What can stand around it without making it about something else.
const AROUND: &[&str] = &[
    "can",
    "could",
    "would",
    "will",
    "we",
    "you",
    "i",
    "i'd",
    "id",
    "want",
    "like",
    "need",
    "to",
    "please",
    "make",
    "the",
    "these",
    "those",
    "this",
    "that",
    "my",
    "all",
    "a",
    "an",
    "bit",
    "little",
    "lot",
    "much",
    "way",
    "too",
    "are",
    "is",
    "be",
    "it",
    "them",
    "they",
    "so",
    "and",
    "or",
    "just",
    "on",
    "in",
    "of",
    "for",
    "me",
    "at",
    "once",
    "one",
    "1",
    "per",
    "each",
    "single",
    "every",
    "same",
    "have",
    "has",
    "get",
    "let",
    "let's",
    "lets",
    "show",
    "see",
    "fit",
    "fits",
    "fitting",
    "put",
    "set",
    "size",
    "sizes",
    "sized",
    "icon",
    "icons",
    "app",
    "apps",
    "page",
    "pages",
    "screen",
    "grid",
    "list",
    "menu",
    "launcher",
    "drawer",
    "overview",
    "dock",
    "taskbar",
    "desktop",
    "more",
    "fewer",
    "less",
    "back",
    "again",
    "up",
    "down",
    "even",
    "how",
    "there",
    "where",
    "if",
    "possible",
    "than",
    "as",
    "not",
    "really",
    "scroll",
    "scrolling",
    "only",
    "here",
    "programs",
    "applications",
    "view",
    "from",
    "over",
    "when",
    "open",
    "with",
    "their",
    "its",
    "smaller",
    "bigger",
    "instead",
    "two",
    "three",
    "2",
    "3",
    "don't",
    "dont",
    "through",
    "flip",
    "many",
    "few",
    "wish",
    "ones",
    "now",
    "ok",
    "hey",
    "paco",
    "should",
    "maybe",
    "kind",
];

// ============================================================================
// Public API: Reading the Request
// ============================================================================

/// Reads a wish about the size of icons, or returns None when it is about
/// something else.
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.!?;:".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |some: &[&str]| words.iter().any(|w| some.contains(w));
    let icons = has(&["icon", "icons"]);
    let apps = has(&["apps", "app", "programs", "applications"]);
    let pages = has(&["page", "pages", "grid", "launcher", "drawer", "overview"]);
    let known = |w: &&str| {
        AROUND.contains(w) || SMALLER.contains(w) || BIGGER.contains(w) || USUAL.contains(w)
    };
    if !(icons || apps && pages) || words.len() > 24 || !words.iter().all(known) {
        return None;
    }
    // "Why are the icons so small" and "how big are the icons" only ask.
    if ["why", "what", "how", "which"].contains(&words[0]) && !low.contains("how about") {
        return None;
    }
    let at_once = pages || has(&["screen", "once", "fit"]);
    // "Too big" and "so small" name what is wrong now, so they ask for the
    // opposite.
    let too = |of: &[&str]| {
        words
            .windows(2)
            .any(|w| ["too", "so"].contains(&w[0]) && of.contains(&w[1]))
    };
    let to = if too(BIGGER) || has(SMALLER) && !too(SMALLER) {
        To::Less
    } else if too(SMALLER) || has(BIGGER) {
        To::More
    } else if has(USUAL) {
        To::Usual
    // More on one page only fits when the icons are smaller, and so do fewer
    // pages.
    } else if at_once && has(&["more"])
        || has(&["fewer", "less"]) && has(&["pages", "scroll", "scrolling"])
    {
        To::Less
    } else if at_once && has(&["fewer", "less"]) {
        To::More
    } else {
        return None;
    };
    let which = if has(&["dock", "taskbar"]) {
        Some(Which::Dock)
    } else if pages || low.contains("show apps") || apps && !has(&["desktop"]) {
        Some(Which::Apps)
    } else if has(&["desktop"]) {
        Some(Which::Desktop)
    } else {
        None
    };
    Some(Wish { which, to })
}

// ============================================================================
// Integration Points
// ============================================================================

impl Which {
    /// Returns the name of the setting for these icons.
    fn setting(self) -> &'static str {
        match self {
            Which::Apps => "app icon size",
            Which::Dock => "dock icon size",
            Which::Desktop => "desktop icon size",
        }
    }

    /// Returns the words on the button for these icons.
    fn label(self) -> &'static str {
        match self {
            Which::Apps => t!("icon_sizes.the_apps"),
            Which::Dock => t!("icon_sizes.the_dock"),
            Which::Desktop => t!("icon_sizes.the_desktop"),
        }
    }

    /// Returns the sentence that a button says for the person. `understand`
    /// reads it again.
    fn say(self, to: &To) -> String {
        let how = match to {
            To::More => "bigger",
            To::Less => "smaller",
            _ => "normal",
        };
        match self {
            Which::Apps => format!("make the icons in the list of apps {how}"),
            Which::Dock => format!("make the dock icons {how}"),
            Which::Desktop => format!("make the icons on the desktop {how}"),
        }
    }
}

impl Assistant {
    /// Changes the size and returns the answer. If they didn't say which icons,
    /// the answer has buttons for the others.
    pub(super) fn icon_size(&mut self, wish: &Wish) -> Reply {
        // Without a word on which, those on the desktop, when there are any.
        // That is what the word means to most.
        let which = wish.which.unwrap_or_else(|| {
            // These two switches tell whether the desktop shows the home folder
            // or the trash.
            let shown = |key: &str| {
                let now = self.look_up(&format!(
                    "gsettings get org.gnome.shell.extensions.ding {key}"
                ));
                now.stdout.trim() == "true"
            };
            match shown("show-home") || shown("show-trash") {
                true => Which::Desktop,
                false => Which::Dock,
            }
        });
        let mut reply = self.change_setting(&Ask {
            setting: which.setting().into(),
            to: wish.to.clone(),
        });
        if wish.which.is_none() && reply.ok {
            for other in [Which::Apps, Which::Desktop, Which::Dock] {
                if other != which {
                    reply = reply.choice(other.label(), other.say(&wish.to));
                }
            }
        }
        reply
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts the cases in a table and returns that number with the ones that
    /// were read wrongly. Each line holds a sentence, which icons and what
    /// size, with tabs between.
    fn right_of(cases: &str) -> (usize, Vec<String>) {
        let cases: Vec<&str> = cases
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        let mut wrong = Vec::new();
        for case in &cases {
            let mut parts = case.split('\t');
            let mut next = || parts.next().unwrap_or("").trim();
            let (said, which, to) = (next(), next(), next());
            let got = match understand(said) {
                Some(wish) => (
                    wish.which
                        .map_or("ANY".into(), |w| format!("{w:?}").to_uppercase()),
                    format!("{:?}", wish.to).to_lowercase(),
                ),
                None => ("NONE".to_string(), String::new()),
            };
            if got != (which.to_string(), to.to_string()) {
                wrong.push(format!("{said}: {got:?}"));
            }
        }
        (cases.len(), wrong)
    }

    /// Proves that all known sentences are read rightly, and at least three out
    /// of four of those that nobody wrote rules for.
    #[test]
    fn what_they_say_about_icons_tells_which() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/icon_sizes.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!("../../../tests/people/icon_sizes_unseen.tsv"));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }
}

// END OF FILE
