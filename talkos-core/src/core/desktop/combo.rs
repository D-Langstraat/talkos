// ============================================================================
// File: talkos-core/src/core/desktop/combo.rs
// Module: Key Combinations
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Understands keys that are pressed together: how people say them, how the
// desktop writes them down, and back.
//
//   - "Windows and L", "command shift 4", "ctrl-alt-m" and "the power key
//     and p" are all read. Which name someone uses for a key is up to them.
//   - Many of these names are words of every day ("start", "option", "home").
//     Most of the care in here is about not hearing keys in such sentences.
//   - Limit: the names are English, with a few others such as "strg".
// ============================================================================

use crate::t;

/// Some keys that are held, and one that is pressed. Without a `key`, it is a
/// tap of what is held.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Super key, which has a Windows logo on most keyboards. `super` is a
    /// reserved word in Rust, so the field has a short name.
    pub sup: bool,
    /// The way the desktop calls it: "m", "Tab", "F5", "Page_Up".
    pub key: String,
}

/// What people call the Super key.
const SUPER: &[&str] = &[
    "super", "windows", "win", "window", "command", "cmd", "meta", "logo", "flag", "start",
];
/// Super when another key is with it. Alone it is the button that switches the
/// computer off.
const POWER: &str = "power";
/// What people call the Ctrl key. "Strg" is on German keyboards.
const CTRL: &[&str] = &["ctrl", "control", "ctl", "strg", "ctr"];
/// What people call the Alt key.
const ALT: &[&str] = &["alt", "option", "opt"];
/// What people call the Shift key.
const SHIFT: &[&str] = &["shift", "shft"];

/// Everyday names, the longest first, and what the desktop calls them.
const NAMED: &[(&str, &str)] = &[
    ("print screen", "Print"),
    ("printscreen", "Print"),
    ("prtscn", "Print"),
    ("prtsc", "Print"),
    ("screenshot", "Print"),
    ("space bar", "space"),
    ("spacebar", "space"),
    ("space", "space"),
    ("page up", "Page_Up"),
    ("page down", "Page_Down"),
    ("pgup", "Page_Up"),
    ("pgdn", "Page_Down"),
    ("caps lock", "Caps_Lock"),
    ("arrow up", "Up"),
    ("arrow down", "Down"),
    ("arrow left", "Left"),
    ("arrow right", "Right"),
    ("up arrow", "Up"),
    ("down arrow", "Down"),
    ("left arrow", "Left"),
    ("right arrow", "Right"),
    ("up", "Up"),
    ("down", "Down"),
    ("left", "Left"),
    ("right", "Right"),
    ("escape", "Escape"),
    ("esc", "Escape"),
    ("enter", "Return"),
    ("return", "Return"),
    ("backspace", "BackSpace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("insert", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("tab", "Tab"),
    ("comma", "comma"),
    ("period", "period"),
    ("dot", "period"),
    ("slash", "slash"),
    ("minus", "minus"),
    ("plus", "plus"),
];

/// Marks the key that `word` stands for as held. Returns false if it is no key
/// that can be held.
fn held(word: &str, combo: &mut Combo) -> bool {
    // ============================================================================
    // Internal Helpers
    // ============================================================================

    let set = match word {
        w if SUPER.contains(&w) => &mut combo.sup,
        w if CTRL.contains(&w) => &mut combo.ctrl,
        w if ALT.contains(&w) => &mut combo.alt,
        w if SHIFT.contains(&w) => &mut combo.shift,
        _ => return false,
    };
    *set = true;
    true
}

/// Returns the desktop's name for a function key, "F5" for "f5". None for other
/// words. There are 24 of them at most.
fn function_key(word: &str) -> Option<String> {
    let number: u8 = word.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&number).then(|| format!("F{number}"))
}

/// Reads the keys that stand at the beginning of `words`.
///
/// Returns the keys, how many words they take, and whether it is the power
/// button alone. None if the first word is no key that can be held.
fn at(words: &[&str]) -> Option<(Combo, usize, bool)> {
    let mut combo = Combo::default();
    let mut power = false;
    let mut i = 0;
    let mut end = 0;
    while i < words.len() {
        // `i` is the word we look at. `end` is where the keys end so far, so a
        // word like "and" is only taken along if another key follows.
        let word = words[i];
        // "Ctrl and alt and m", "the windows key plus tab".
        let glue = ["and", "plus", "with", "key", "+", "the", "then", "button"];
        if end > 0 && glue.contains(&word) {
            i += 1;
            // "The windows key": the word belongs to it.
            if ["key", "button"].contains(&word) {
                end = i;
            }
            continue;
        }
        if held(word, &mut combo) {
            i += 1;
            end = i;
            continue;
        }
        if word == POWER && !power {
            power = true;
            i += 1;
            end = i;
            continue;
        }
        if end == 0 {
            break;
        }
        // Names of two words are tried first, because "page up" would not be
        // found by its first word.
        // The one that is pressed comes last.
        let two = words.get(i + 1).map(|next| [word, *next].join(" "));
        let named = |said: &str| {
            NAMED
                .iter()
                .find(|(name, _)| *name == said)
                .map(|(_, k)| *k)
        };
        if let Some(key) = two.as_deref().and_then(named) {
            combo.key = key.into();
            end = i + 2;
        } else if let Some(key) = named(word) {
            combo.key = key.into();
            end = i + 1;
        } else if let Some(key) = function_key(word) {
            combo.key = key;
            end = i + 1;
        } else if word.chars().count() == 1 && word.chars().all(char::is_alphanumeric) {
            combo.key = word.to_lowercase();
            end = i + 1;
        }
        break;
    }
    if end == 0 {
        return None;
    }
    // The power key together with others is one more name for Super.
    let alone = power && !combo.sup && !combo.ctrl && !combo.alt && combo.key.is_empty();
    if power && !alone {
        combo.sup = true;
    }
    Some((combo, end, alone))
}

/// Returns true if the words are more likely ones of every day than keys:
/// "start a new chat", "shift left", "open both windows and a browser".
///
/// `said` are the words that would be the keys, and `more_follows` says that
/// the sentence goes on after them.
fn is_everyday(said: &[&str], more_follows: bool) -> bool {
    const WORDS: &[&str] = &[
        "start", "window", "windows", "win", "flag", "logo", "power", "option", "command",
        "control", "shift",
    ];
    const KEYS: &[&str] = &[
        "up",
        "down",
        "left",
        "right",
        "home",
        "end",
        "return",
        "delete",
        "insert",
        "enter",
        "escape",
        "space",
        "dot",
        "period",
        "comma",
        "minus",
        "plus",
        "slash",
        "screenshot",
    ];
    let glue = ["and", "plus", "with", "+", "the", "then"];
    let held: Vec<&str> = said[..said.len() - 1]
        .iter()
        .copied()
        .filter(|w| !glue.contains(w))
        .collect();
    // Only one key is held, it is a word of every day, and no plus sign makes
    // it clear.
    let loose = !said.contains(&"+") && held.len() == 1 && WORDS.contains(&held[0]);
    let last = said[said.len() - 1];
    // In Rust, && binds stronger than ||. So "and" is always enough, and "plus"
    // only if it isn't itself the key that is pressed.
    let glued = said.contains(&"and") || said.contains(&"plus") && last != "plus";
    loose
        && (held[0] == "start"
            || ["a", "i"].contains(&last) && more_follows
            // "Option b" is one of a few things to choose from.
            || held[0] == "option" && last.len() == 1 && !glued
            || KEYS.contains(&last) && !glued)
}

// ============================================================================
// Public API
// ============================================================================

/// A combination that was found in a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub combo: Combo,
    /// Their own words for it, like "windows key and tab".
    pub words: String,
    /// What stands before and after it.
    pub before: String,
    pub after: String,
    /// The button that switches the computer off, and no combination.
    pub power_button: bool,
}

/// Finds the first keys in a sentence and returns them with the words around
/// them. None if there are none.
pub fn find(text: &str) -> Option<Said> {
    // The curly apostrophe becomes a plain one, so both ways to write "what's"
    // are the same.
    let low = text.to_lowercase().replace('\u{2019}', "'");
    // "Ctrl+Alt+M" and "ctrl-alt-m" are words as well.
    let around = |c: char| matches!(c, '.' | ',' | '!' | '?' | '"' | '\'' | ':' | ';');
    let mut words: Vec<&str> = Vec::new();
    for word in low.split_whitespace().map(|w| w.trim_matches(around)) {
        let parts: Vec<&str> = word.split(['+', '-']).filter(|p| !p.is_empty()).collect();
        // "Wi-fi" stays the word that it is.
        if parts.len() < 2 || !(parts[0] == POWER || held(parts[0], &mut Combo::default())) {
            words.push(word);
            continue;
        }
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                words.push("+");
            }
            words.push(part);
        }
    }
    words.retain(|w| !w.is_empty());
    for from in 0..words.len() {
        // Each word can be the first of the keys. "Alt" in the middle of
        // nothing, or "start" as a verb, is no key.
        let Some((combo, taken, power_button)) = at(&words[from..]) else {
            continue;
        };
        let said = &words[from..from + taken];
        let is_key = said.iter().any(|w| ["key", "button"].contains(w));
        // A key that is held and one that is pressed are enough. A key alone
        // has to be called one, as in "the windows key".
        let sure = !combo.key.is_empty() && combo.holds_something();
        let named_alone = combo.key.is_empty() && (is_key || said == ["super"]);
        if sure && !is_key && is_everyday(said, words.get(from + taken).is_some()) {
            continue;
        }
        if !sure && !named_alone && !(power_button && is_key) {
            continue;
        }
        return Some(Said {
            combo,
            words: said.join(" "),
            before: words[..from].join(" "),
            after: words[from + taken..].join(" "),
            power_button,
        });
    }
    // "F9" is enough by itself, and so is "print screen".
    let at = words.iter().position(|w| function_key(w).is_some())?;
    Some(Said {
        combo: Combo {
            key: function_key(words[at])?,
            ..Combo::default()
        },
        words: words[at].to_string(),
        before: words[..at].join(" "),
        after: words[at + 1..].join(" "),
        power_button: false,
    })
}

impl Combo {
    /// Returns true if at least one key is held.
    pub fn holds_something(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.sup
    }

    /// Returns true for keys that are needed for writing: a letter by itself or
    /// with Shift, and keys such as Enter and Tab. These should not be taken for
    /// something else.
    pub fn is_for_writing(&self) -> bool {
        let one = self.key.chars().count() == 1 || self.key == "space";
        let edits = ["Return", "BackSpace", "Tab", "Escape", "Delete"];
        (one || edits.contains(&self.key.as_str())) && !self.ctrl && !self.alt && !self.sup
    }

    /// Returns the way the desktop writes it down: "<Super>Tab". Super alone is
    /// "Super_L", its left key.
    pub fn accelerator(&self) -> String {
        let mut out = String::new();
        for (on, name) in [
            (self.sup, "<Super>"),
            (self.ctrl, "<Control>"),
            (self.alt, "<Alt>"),
            (self.shift, "<Shift>"),
        ] {
            if on {
                out.push_str(name);
            }
        }
        match self.key.as_str() {
            "" if self.sup => "Super_L".into(),
            key => out + key,
        }
    }

    /// Reads what the desktop wrote down. Returns None for what isn't one. It is
    /// the opposite of `accelerator`.
    pub fn read(accelerator: &str) -> Option<Self> {
        let mut combo = Self::default();
        let mut rest = accelerator.trim();
        // Each round takes one held key in angle brackets off the front.
        while let Some((held, after)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
            match held.to_lowercase().as_str() {
                "super" | "mod4" => combo.sup = true,
                "control" | "primary" | "ctrl" => combo.ctrl = true,
                "alt" | "mod1" => combo.alt = true,
                "shift" => combo.shift = true,
                _ => return None,
            }
            rest = after;
        }
        if rest.is_empty() {
            return None;
        }
        if ["Super_L", "Super_R", "Super"].contains(&rest) {
            combo.sup = true;
            return Some(combo);
        }
        combo.key = match rest.chars().count() {
            1 => rest.to_lowercase(),
            _ => NAMED
                .iter()
                .find(|(_, key)| key.eq_ignore_ascii_case(rest))
                .map_or(rest, |(_, key)| key)
                .to_string(),
        };
        Some(combo)
    }

    /// Returns the keys the way people read them: "Ctrl+Alt+M", "Super+Tab".
    pub fn in_words(&self) -> String {
        let key = match self.key.as_str() {
            "space" => "Space".to_string(),
            "Return" => "Enter".to_string(),
            "Print" => t!("hot_keys.print_screen").to_string(),
            "Page_Up" => t!("hot_keys.page_up").to_string(),
            "Page_Down" => t!("hot_keys.page_down").to_string(),
            key if key.chars().count() == 1 => key.to_uppercase(),
            key => key.to_string(),
        };
        [
            (self.sup, "Super"),
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| name.to_string())
        .chain((!key.is_empty()).then_some(key))
        .collect::<Vec<_>>()
        .join("+")
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that many ways to say the same keys are read alike, and that the
    /// desktop's way of writing can be read back.
    #[test]
    fn everyday_names_are_the_same_keys() {
        for (said, accelerator) in [
            ("super and tab", "<Super>Tab"),
            ("the windows key plus tab", "<Super>Tab"),
            ("command tab", "<Super>Tab"),
            ("cmd+shift+4", "<Super><Shift>4"),
            ("the logo key and l", "<Super>l"),
            ("flag key + e", "<Super>e"),
            ("the power key and p", "<Super>p"),
            ("Ctrl+Alt+M", "<Control><Alt>m"),
            ("control-alt-delete", "<Control><Alt>Delete"),
            ("ctrl space bar", "<Control>space"),
            ("alt f4", "<Alt>F4"),
            ("option page down", "<Alt>Page_Down"),
            ("windows l", "<Super>l"),
            ("start+l", "<Super>l"),
            ("windows and space", "<Super>space"),
            ("F9", "F9"),
            ("super", "Super_L"),
            ("the windows key", "Super_L"),
        ] {
            let found = find(said).unwrap_or_else(|| panic!("{said}"));
            assert_eq!(found.combo.accelerator(), accelerator, "{said}");
            assert_eq!(
                Combo::read(accelerator).as_ref(),
                Some(&found.combo),
                "{said}"
            );
        }
        // Alone it switches the computer off.
        assert!(find("what does the power button do").unwrap().power_button);
    }

    /// Checks that the words around the keys are kept, and that sentences
    /// without keys have none.
    #[test]
    fn what_stands_around_it_stays() {
        let said = find("when i press ctrl alt m, play music").unwrap();
        assert_eq!(
            (said.before.as_str(), said.after.as_str()),
            ("when i press", "play music")
        );
        assert_eq!(said.combo.in_words(), "Ctrl+Alt+M");
        for none in [
            "start the music",
            "open the windows folder",
            "give me an option",
            "what is the command for this",
            "power off the computer",
            "play alt rock",
            "turn left",
            "shift the picture up a bit",
        ] {
            let found = find(none).filter(|s| !s.power_button);
            assert!(found.is_none(), "{none}: {found:?}");
        }
    }

    /// Checks which keys count as needed for writing.
    #[test]
    fn a_letter_is_for_writing() {
        for (accelerator, writes) in [
            ("m", true),
            ("<Shift>m", true),
            ("space", true),
            ("<Control>m", false),
            ("<Super>1", false),
            ("F9", false),
        ] {
            assert_eq!(Combo::read(accelerator).unwrap().is_for_writing(), writes);
        }
    }

    /// Checks that everyday sentences with names of keys in them are left
    /// alone.
    #[test]
    fn words_of_every_day_are_no_keys() {
        for text in [
            "start a new chat",
            "start a packing list with socks and a map",
            "open both windows and a browser",
            "shift left",
            "move the window up",
            "control home lights",
            "a wi-fi password",
            "option a or option b",
        ] {
            assert_eq!(find(text).map(|s| s.words), None, "{text}");
        }
    }
}

// END OF FILE
