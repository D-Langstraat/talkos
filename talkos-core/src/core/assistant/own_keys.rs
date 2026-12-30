// ============================================================================
// File: talkos-core/src/core/assistant/own_keys.rs
// Module: Own Keys
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Every key that means something in the Smart Terminal's window, in one
// list, so "what does Esc do" is answered from it.
//
//   - The window's own tests read its code and fail for a key that is handled
//     there and missing here.
//   - The list only tells. A key is handled in the window itself.
//   - Keys of Ubuntu and of the user are in hot_keys.rs.
// ============================================================================

use super::engine::Assistant;
use super::hot_keys::Wish;
use super::reply::Reply;
use crate::core::desktop::combo::Combo;
use crate::core::desktop::key_list::Key;
use crate::core::lang;
use crate::t;

/// The key, the way GNOME writes it, and what it does, by its name in the
/// language file.
pub const KEYS: &[(&str, &str)] = &[
    ("Return", "own_keys.enter"),
    ("<Shift>Return", "own_keys.shift_enter"),
    ("Escape", "own_keys.escape"),
    ("Up", "own_keys.up"),
    ("Down", "own_keys.down"),
    ("Left", "own_keys.left"),
    ("Right", "own_keys.right"),
    ("Page_Up", "own_keys.page_up"),
    ("Page_Down", "own_keys.page_down"),
    ("Tab", "own_keys.tab"),
    ("space", "own_keys.space"),
    ("F1", "own_keys.f1"),
    ("F10", "own_keys.f10"),
    ("F11", "own_keys.f11"),
    ("<Control>plus", "own_keys.bigger"),
    ("<Control>minus", "own_keys.smaller"),
    ("<Control>0", "own_keys.usual"),
    ("<Control>c", "own_keys.copy"),
    ("<Control>v", "own_keys.paste"),
    ("<Control>a", "own_keys.all"),
    ("<Control>r", "own_keys.search_back"),
    ("<Control>w", "own_keys.rub_word"),
    ("<Control>u", "own_keys.rub_line"),
];

/// Which keys someone asks about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Which {
    /// Every key of this window.
    All,
    /// F1 to F12.
    Functions,
    /// This one.
    One(Combo),
}

/// What people call a key that is pressed by itself.
const CALLED: &[(&str, &str)] = &[
    ("esc", "Escape"),
    ("escape", "Escape"),
    ("enter", "Return"),
    ("return", "Return"),
    ("tab", "Tab"),
    ("space", "space"),
    ("spacebar", "space"),
    ("page up", "Page_Up"),
    ("pageup", "Page_Up"),
    ("page down", "Page_Down"),
    ("pagedown", "Page_Down"),
    ("up arrow", "Up"),
    ("arrow up", "Up"),
    ("down arrow", "Down"),
    ("arrow down", "Down"),
    ("arrow keys", "Up"),
    ("arrows", "Up"),
    ("left arrow", "Left"),
    ("right arrow", "Right"),
];

// ============================================================================
// Public API: Reading the Question
// ============================================================================

/// Reads which keys of this window a question is about, or returns None if it
/// is none, or about a key in another program.
pub(super) fn understand(text: &str) -> Option<Which> {
    let low = text
        .to_lowercase()
        .replace('\u{2019}', "'")
        .replace("talk os", "talkos")
        .replace("f-key", "f key");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let joined = [" ", &words.join(" "), " "].concat();
    let says = |part: &str| joined.contains(&[" ", part, " "].concat());
    let asks = has(&[
        "what", "what's", "whats", "which", "does", "do", "list", "show", "tell", "explain",
    ]) || text.trim_end().ends_with('?');
    // "When I press F5, play music" gives a key a job, and "what does it do
    // when I press Esc" doesn't.
    let gives = !has(&["what", "what's", "whats", "which"])
        && has(&[
            "when", "whenever", "make", "should", "set", "change", "put", "use",
        ]);
    if !asks || gives || words.len() > 14 || has(&["how", "why", "find", "file", "ssh", "api"]) {
        return None;
    }
    // In another program a key has another job.
    let elsewhere = words.windows(2).any(|two| {
        ["in", "inside", "for"].contains(&two[0])
            && !["talkos", "here", "this", "your", "the", "paco", "you"].contains(&two[1])
    }) || words.windows(3).any(|three| {
        ["in", "inside"].contains(&three[0])
            && three[1] == "the"
            && !["smart", "terminal", "window", "chat"].contains(&three[2])
    });
    if elsewhere {
        return None;
    }
    if ["f keys", "fkeys", "function keys", "f key", "function key"]
        .iter()
        .any(|part| says(part))
    {
        return Some(Which::Functions);
    }
    // One key by itself. With another one held it is a combination.
    let holds = has(&[
        "ctrl", "control", "alt", "shift", "super", "windows", "win", "command", "cmd",
    ]);
    let about_a_key = has(&[
        "key", "keys", "button", "press", "hit", "pressing", "arrows",
    ]) || words.len() <= 6 && has(&["does", "do", "for"]);
    if !holds && about_a_key {
        let function = words.iter().find_map(|w| {
            let number: u8 = w.strip_prefix('f')?.parse().ok()?;
            (1..=12).contains(&number).then(|| w.to_uppercase())
        });
        let named = CALLED
            .iter()
            .filter(|(said, _)| says(said))
            .max_by_key(|(said, _)| said.len())
            .map(|(_, key)| key.to_string());
        if let Some(combo) = function.or(named).and_then(|key| Combo::read(&key)) {
            return Some(Which::One(combo));
        }
    }
    let keys = has(&["keys", "keyboard", "shortcuts"]);
    let here = has(&[
        "you", "your", "talkos", "here", "terminal", "window", "paco",
    ]);
    let around = |w: &&str| {
        [
            "what",
            "what's",
            "whats",
            "which",
            "are",
            "is",
            "the",
            "all",
            "of",
            "do",
            "does",
            "you",
            "your",
            "talkos",
            "here",
            "smart",
            "terminal",
            "window",
            "paco",
            "keys",
            "keyboard",
            "shortcuts",
            "show",
            "list",
            "tell",
            "me",
            "every",
            "in",
            "this",
            "have",
            "use",
            "can",
            "i",
            "press",
            "work",
            "there",
            "for",
            "know",
            "understand",
            "listen",
            "to",
            "single",
            "explain",
            "please",
            "special",
            "and",
        ]
        .contains(w)
    };
    (keys && here && words.iter().all(around)).then_some(Which::All)
}

// ============================================================================
// Public API: Telling What a Key Does
// ============================================================================

/// Returns what a key does in this window, or None if it has no job there.
pub(super) fn does(combo: &Combo) -> Option<&'static str> {
    KEYS.iter()
        .find(|(key, _)| Combo::read(key).as_ref() == Some(combo))
        .map(|(_, does)| lang::text(does))
}

/// Returns the line that says what a key does.
fn line(combo: &Combo, does: &str) -> String {
    t!("hot_keys.does", keys = combo.in_words(), does = does)
}

/// Returns each key in words, with what it does.
pub(super) fn pairs() -> impl Iterator<Item = (String, &'static str)> {
    KEYS.iter()
        .filter_map(|(key, does)| Some((Combo::read(key)?.in_words(), lang::text(does))))
}

/// Returns the same as finished lines, for the list.
pub(super) fn in_words() -> Vec<String> {
    KEYS.iter()
        .filter_map(|(key, does)| Some(line(&Combo::read(key)?, lang::text(does))))
        .collect()
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Answers a question about the keys of this window. `all` are the keys of
    /// Ubuntu and of the user. They are looked up when this window has no job
    /// for the key, and for the list of F1 to F12.
    pub(super) fn own_keys(&mut self, all: &[Key], which: Which) -> Reply {
        match which {
            Which::All => {
                let ours = in_words().join("\n");
                let opens = self.keys_in_words();
                Reply::say(t!("own_keys.these", opens = opens)).details(ours)
            }
            Which::One(combo) => match does(&combo) {
                Some(does) => Reply::say(line(&combo, does)),
                None => self.what_a_key_does(all, &combo),
            },
            Which::Functions => {
                let functions = (1..=12).filter_map(|n| Combo::read(&format!("F{n}")));
                let (mut lines, mut free) = (Vec::new(), Vec::new());
                for combo in functions {
                    let own = does(&combo).map(str::to_string);
                    // Those of Ubuntu and of the person work from anywhere.
                    let other = all.iter().find(|key| key.is_on(&combo));
                    match own.or_else(|| other.map(|key| key.does.clone())) {
                        Some(does) => lines.push(line(&combo, &does)),
                        None => free.push(combo.in_words()),
                    }
                }
                // With Alt or Ctrl held they have other jobs.
                let held = all.iter().filter(|key| key.command.is_none());
                for key in held {
                    let combos = key.set.iter().filter_map(|one| Combo::read(one));
                    for combo in combos.filter(is_a_function_key_held) {
                        lines.push(line(&combo, &key.does));
                    }
                }
                let mut text = lines.join("\n");
                // F5 is the first one offered, if it is free.
                if let Some(first) = free.iter().find(|key| *key == "F5").or(free.first()) {
                    text.push_str("\n\n");
                    text.push_str(&t!("own_keys.free", key = first));
                }
                Reply::say(text)
            }
        }
    }
}

/// Whether this is F1 to F12 with only Alt or only Ctrl held.
fn is_a_function_key_held(combo: &Combo) -> bool {
    let number = combo.key.strip_prefix('F').map(str::parse::<u8>);
    // Ctrl+Alt+F3 goes to a screen without windows, which nobody means here.
    matches!(number, Some(Ok(_))) && combo.alt != combo.ctrl && !combo.shift && !combo.sup
}

/// Reads the same question for hot_keys.rs, as one of its own wishes.
pub(super) fn wish(text: &str) -> Option<Wish> {
    understand(text).map(Wish::Mine)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Questions about keys are read in many wordings, and a key that gets a
    /// job or is none is left alone.
    #[test]
    fn keys_are_asked_about_in_any_words() {
        let one = |key: &str| Some(Which::One(Combo::read(key).unwrap()));
        for (text, wanted) in [
            ("what do the f keys do in talk os?", Some(Which::Functions)),
            ("what are the function keys for", Some(Which::Functions)),
            ("what does esc do", one("Escape")),
            ("what happens when i press f11", one("F11")),
            ("what is the tab key for?", one("Tab")),
            ("what does page up do here", one("Page_Up")),
            ("which keys do you use", Some(Which::All)),
            ("show me all your keys", Some(Which::All)),
            (
                "what are the keyboard shortcuts in the smart terminal",
                Some(Which::All),
            ),
            ("when i press f5, play music", None),
            ("where are my keys", None),
            ("what's the api key for", None),
            ("open a new tab", None),
            ("make some space", None),
            ("what are my hot keys", None),
        ] {
            assert_eq!(understand(text), wanted, "{text}");
        }
    }

    /// Each key in the list can be read and has a text in the language file.
    #[test]
    fn every_key_says_what_it_does() {
        for (key, does) in KEYS {
            assert!(Combo::read(key).is_some(), "{key}");
            assert!(!lang::text(does).is_empty(), "{does}");
        }
    }
}

// END OF FILE
