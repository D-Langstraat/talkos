//! Keys that are pressed together: how people say them, how the desktop
//! writes them down, and back.
//!
//! "Windows and L", "command shift 4", "ctrl-alt-m" and "the power key and p"
//! are all the same few keys. Which name someone uses for a key is up to them.

use crate::t;

/// Some keys that are held, and one that is pressed. Without a key, it is a
/// tap of what is held.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub sup: bool,
    /// The way the desktop calls it: "m", "Tab", "F5", "Page_Up".
    pub key: String,
}

const SUPER: &[&str] = &[
    "super", "windows", "win", "window", "command", "cmd", "meta", "logo", "flag", "start",
];
/// Super when another key is with it. Alone it is the button that switches the
/// computer off.
const POWER: &str = "power";
const CTRL: &[&str] = &["ctrl", "control", "ctl", "strg", "ctr"];
const ALT: &[&str] = &["alt", "option", "opt"];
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

fn held(word: &str, combo: &mut Combo) -> bool {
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

fn function_key(word: &str) -> Option<String> {
    let number: u8 = word.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&number).then(|| format!("F{number}"))
}

/// The keys that start here, and how many of the words they take.
fn at(words: &[&str]) -> Option<(Combo, usize, bool)> {
    let mut combo = Combo::default();
    let mut power = false;
    let mut i = 0;
    let mut end = 0;
    while i < words.len() {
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
    // Then it is one more of them.
    let alone = power && !combo.sup && !combo.ctrl && !combo.alt && combo.key.is_empty();
    if power && !alone {
        combo.sup = true;
    }
    Some((combo, end, alone))
}

/// "Start a new chat", "shift left", "open both windows and a browser": names
/// of keys that are words of every day, next to more of those.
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
    let loose = !said.contains(&"+") && held.len() == 1 && WORDS.contains(&held[0]);
    let last = said[said.len() - 1];
    let glued = said.contains(&"and") || said.contains(&"plus") && last != "plus";
    loose
        && (held[0] == "start"
            || ["a", "i"].contains(&last) && more_follows
            // "Option b" is one of a few things to choose from.
            || held[0] == "option" && last.len() == 1 && !glued
            || KEYS.contains(&last) && !glued)
}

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

/// The first keys in a sentence.
pub fn find(text: &str) -> Option<Said> {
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
        // "Alt" in the middle of nothing, or "start" as a verb, is no key.
        let Some((combo, taken, power_button)) = at(&words[from..]) else {
            continue;
        };
        let said = &words[from..from + taken];
        let is_key = said.iter().any(|w| ["key", "button"].contains(w));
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
    pub fn holds_something(&self) -> bool {
        self.ctrl || self.alt || self.shift || self.sup
    }

    /// A letter by itself, or with Shift, is needed for writing.
    pub fn is_for_writing(&self) -> bool {
        let one = self.key.chars().count() == 1 || self.key == "space";
        let edits = ["Return", "BackSpace", "Tab", "Escape", "Delete"];
        (one || edits.contains(&self.key.as_str())) && !self.ctrl && !self.alt && !self.sup
    }

    /// The way the desktop writes it down: "<Super>Tab".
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

    /// What the desktop wrote down. `None` for what isn't one.
    pub fn read(accelerator: &str) -> Option<Self> {
        let mut combo = Self::default();
        let mut rest = accelerator.trim();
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

    /// "Ctrl+Alt+M", "Super+Tab"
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

#[cfg(test)]
mod tests {
    use super::*;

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
