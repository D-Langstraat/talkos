//! Settings the user can change by asking, and putting them back.
//!
//! Every desktop has a settings app that people have to learn. Here a setting
//! is one line in [`SETTINGS`]: what people call it, where it lives, and what
//! values make sense. Nothing outside that list can be changed this way, so a
//! language model that picks from it can't invent a setting or a value.
//!
//! Each change is written down with what was asked, what was set and what was
//! there before. That record is plain JSON a person can read, and it is all
//! that undoing needs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::apps::App;
use crate::core::exec::plan::quote;
use crate::core::exec::runner::Runner;

/// What someone wants a setting to be.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum To {
    On,
    Off,
    /// The other way round from now.
    Flip,
    More,
    Less,
    /// How it was made.
    Usual,
    /// A word from the setting's own choices, or a number.
    Exactly(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    /// A name from [`SETTINGS`].
    pub setting: String,
    pub to: To,
}

/// What to put back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PutBack {
    /// "undo that"
    Last,
    /// "undo the dark mode"
    About(String),
    /// "put all my settings back"
    Everything,
}

enum Kind {
    /// The values for on and off.
    Switch(&'static str, &'static str),
    /// What people say, and the value for it.
    Choice(&'static [(&'static str, &'static str)]),
    /// Lowest, highest, step and usual, shown as a percentage.
    Percent(f64, f64, f64, f64),
    /// From -1 to 1, usually 0.
    Speed,
    /// Sizes that exist. The first is the usual one.
    Sizes(&'static [u32]),
    /// Minutes until something happens, kept in seconds. 0 is never.
    Minutes,
}

struct Setting {
    /// Said back to the user: "The text size is 125% now."
    name: &'static str,
    /// What people call it.
    said: &'static [&'static str],
    /// The schemas and keys that hold it. Those that exist are all set.
    places: &'static [(&'static str, &'static str)],
    kind: Kind,
}

const INTERFACE: &str = "org.gnome.desktop.interface";
const MOUSE: &str = "org.gnome.desktop.peripherals.mouse";
const TOUCHPAD: &str = "org.gnome.desktop.peripherals.touchpad";
const DOCK: &str = "org.gnome.shell.extensions.dash-to-dock";
const HELPERS: &str = "org.gnome.desktop.a11y.applications";

const SETTINGS: &[Setting] = &[
    Setting {
        name: "text size",
        said: &[
            "text size",
            "font size",
            "text",
            "letters",
            "font",
            "fonts",
            "writing",
        ],
        places: &[(INTERFACE, "text-scaling-factor")],
        kind: Kind::Percent(0.75, 2.0, 0.25, 1.0),
    },
    Setting {
        name: "pointer size",
        said: &[
            "mouse pointer",
            "pointer size",
            "cursor size",
            "pointer",
            "cursor",
            "mouse arrow",
            "arrow",
        ],
        places: &[(INTERFACE, "cursor-size")],
        kind: Kind::Sizes(&[24, 32, 48, 64, 96]),
    },
    Setting {
        name: "pointer speed",
        said: &[
            "mouse speed",
            "pointer speed",
            "mouse",
            "touchpad speed",
            "touchpad",
        ],
        places: &[(MOUSE, "speed"), (TOUCHPAD, "speed")],
        kind: Kind::Speed,
    },
    Setting {
        name: "scroll direction",
        said: &[
            "natural scrolling",
            "scroll direction",
            "scrolling",
            "scroll",
        ],
        places: &[(MOUSE, "natural-scroll"), (TOUCHPAD, "natural-scroll")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "tap to click",
        said: &["tap to click", "tapping to click"],
        places: &[(TOUCHPAD, "tap-to-click")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "left-handed mouse",
        said: &[
            "left-handed mouse",
            "left handed mouse",
            "left-handed mode",
            "left handed mode",
        ],
        places: &[(MOUSE, "left-handed")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "clock",
        said: &["clock format", "time format", "clock"],
        places: &[(INTERFACE, "clock-format")],
        kind: Kind::Choice(&[
            ("24", "'24h'"),
            ("24-hour", "'24h'"),
            ("12", "'12h'"),
            ("12-hour", "'12h'"),
        ]),
    },
    Setting {
        name: "seconds on the clock",
        said: &[
            "seconds on the clock",
            "seconds in the clock",
            "clock seconds",
            "the seconds",
            "seconds",
        ],
        places: &[(INTERFACE, "clock-show-seconds")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "weekday on the clock",
        said: &["weekday on the clock", "weekday in the clock", "weekday"],
        places: &[(INTERFACE, "clock-show-weekday")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "battery percentage",
        said: &["battery percentage", "battery percent"],
        places: &[(INTERFACE, "show-battery-percentage")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "animations",
        said: &["animations", "animation"],
        places: &[(INTERFACE, "enable-animations")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "accent color",
        said: &[
            "accent color",
            "accent colour",
            "highlight color",
            "highlight colour",
            "accent",
            "accents",
        ],
        places: &[(INTERFACE, "accent-color")],
        kind: Kind::Choice(&[
            ("blue", "'blue'"),
            ("teal", "'teal'"),
            ("green", "'green'"),
            ("yellow", "'yellow'"),
            ("orange", "'orange'"),
            ("red", "'red'"),
            ("pink", "'pink'"),
            ("purple", "'purple'"),
            ("brown", "'brown'"),
            ("gray", "'slate'"),
            ("grey", "'slate'"),
        ]),
    },
    Setting {
        name: "dock",
        said: &["dock", "app bar", "taskbar"],
        places: &[(DOCK, "dock-position")],
        kind: Kind::Choice(&[
            ("left", "'LEFT'"),
            ("right", "'RIGHT'"),
            ("bottom", "'BOTTOM'"),
        ]),
    },
    Setting {
        name: "dock hiding",
        said: &["dock hiding"],
        places: &[(DOCK, "dock-fixed")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "screen timeout",
        said: &["screen timeout", "screen off"],
        places: &[("org.gnome.desktop.session", "idle-delay")],
        kind: Kind::Minutes,
    },
    Setting {
        name: "night light",
        said: &["night light"],
        places: &[(
            "org.gnome.settings-daemon.plugins.color",
            "night-light-enabled",
        )],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "do not disturb",
        said: &["do not disturb"],
        places: &[("org.gnome.desktop.notifications", "show-banners")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "event sounds",
        said: &["event sounds", "system sounds", "alert sounds"],
        places: &[("org.gnome.desktop.sound", "event-sounds")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "high contrast",
        said: &["high contrast mode", "high contrast"],
        places: &[("org.gnome.desktop.a11y.interface", "high-contrast")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "screen reader",
        said: &["screen reader"],
        places: &[(HELPERS, "screen-reader-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "magnifier",
        said: &["screen magnifier", "magnifying glass", "magnifier"],
        places: &[(HELPERS, "screen-magnifier-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "on-screen keyboard",
        said: &[
            "on-screen keyboard",
            "on screen keyboard",
            "screen keyboard",
        ],
        places: &[(HELPERS, "screen-keyboard-enabled")],
        kind: Kind::Switch("true", "false"),
    },
];

/// Whole sentences that don't name a setting the way the list does.
const SAYINGS: &[(&str, &str, To)] = &[
    ("the text is too small", "text size", To::More),
    ("the text is too big", "text size", To::Less),
    ("i can't read the text", "text size", To::More),
    ("the letters are too small", "text size", To::More),
    ("i can't see the mouse", "pointer size", To::More),
    ("i can't find the mouse", "pointer size", To::More),
    ("i can't see the pointer", "pointer size", To::More),
    ("the mouse is too fast", "pointer speed", To::Less),
    ("the mouse is too slow", "pointer speed", To::More),
    ("i'm left-handed", "left-handed mouse", To::On),
    ("i'm left handed", "left-handed mouse", To::On),
    ("hide the dock", "dock hiding", To::On),
    ("show the dock", "dock hiding", To::Off),
    ("always show the dock", "dock hiding", To::Off),
];

/// Ways to say that the screen should stay on.
const STAY_ON: &[&str] = &[
    "keep the screen on",
    "never turn off the screen",
    "never turn the screen off",
    "don't turn off the screen",
    "don't turn the screen off",
    "stop turning off the screen",
    "stop turning the screen off",
];

const FILLER: &[&str] = &[
    "the",
    "my",
    "a",
    "an",
    "to",
    "be",
    "it",
    "please",
    "make",
    "set",
    "turn",
    "change",
    "use",
    "put",
    "move",
    "switch",
    "give",
    "me",
    "on",
    "in",
    "at",
    "of",
    "and",
    "with",
    "i",
    "want",
    "need",
    "like",
    "would",
    "i'd",
    "bit",
    "little",
    "much",
    "lot",
    "hour",
    "time",
    "mode",
    "size",
    "speed",
    "color",
    "colour",
    "percent",
    "enable",
    "disable",
    "off",
    "show",
    "hide",
    "stop",
    "computer's",
    "screen",
    "now",
    "back",
    "side",
    "is",
    "should",
    "have",
    "all",
    "everywhere",
];
const MORE: &[&str] = &[
    "bigger", "larger", "big", "large", "increase", "faster", "huge", "raise",
];
const LESS: &[&str] = &[
    "smaller", "small", "tiny", "decrease", "slower", "reduce", "lower",
];
const USUAL: &[&str] = &["normal", "default", "usual", "reset", "regular"];
const FLIP: &[&str] = &["reverse", "flip", "invert"];

/// Read a request for a setting. Every word has to make sense for it, so
/// "make the text bigger in my essay" is left to others.
pub fn understand(words: &[String]) -> Option<Ask> {
    let text = words.join(" ");
    let ask = |setting: &str, to: To| {
        Some(Ask {
            setting: setting.to_string(),
            to,
        })
    };
    if let Some((_, setting, to)) = SAYINGS.iter().find(|(saying, ..)| *saying == text) {
        return ask(setting, to.clone());
    }
    if STAY_ON.contains(&text.as_str()) {
        return ask("screen timeout", To::Exactly("0".into()));
    }
    if let Some(minutes) = screen_off_after(words) {
        return ask("screen timeout", To::Exactly(minutes.to_string()));
    }

    // The longest name wins: "pointer speed" is not about the "pointer".
    let (setting, name) = SETTINGS
        .iter()
        .flat_map(|s| s.said.iter().map(move |name| (s, *name)))
        .filter(|(_, name)| find(words, name).is_some())
        .max_by_key(|(_, name)| name.len())?;
    let at = find(words, name)?;
    let rest: Vec<&str> = words[..at]
        .iter()
        .chain(&words[at + name.split(' ').count()..])
        .map(String::as_str)
        .collect();

    let mut to = None;
    for word in &rest {
        let number = word.trim_end_matches('%');
        let found = match &setting.kind {
            Kind::Choice(choices) if choices.iter().any(|(say, _)| say == word) => {
                Some(To::Exactly(word.to_string()))
            }
            Kind::Percent(..) if number.parse::<u32>().is_ok() => {
                Some(To::Exactly(number.to_string()))
            }
            Kind::Switch(..) if FLIP.contains(word) => Some(To::Flip),
            Kind::Percent(..) | Kind::Sizes(_) | Kind::Speed if MORE.contains(word) => {
                Some(To::More)
            }
            Kind::Percent(..) | Kind::Sizes(_) | Kind::Speed if LESS.contains(word) => {
                Some(To::Less)
            }
            _ if USUAL.contains(word) => Some(To::Usual),
            _ if FILLER.contains(word) => None,
            _ => return None,
        };
        to = to.or(found);
    }
    if to.is_none() && matches!(setting.kind, Kind::Switch(..)) {
        let has = |list: &[&str]| rest.iter().any(|w| list.contains(w));
        to = if has(&["off", "disable", "hide", "stop"]) {
            Some(To::Off)
        } else if has(&["on", "enable", "show", "use", "want", "turn", "need"]) || rest.is_empty() {
            Some(To::On)
        } else {
            None
        };
        // Saying only "scrolling" or "seconds" asks for nothing.
        if rest.is_empty() && !name.contains([' ', '-']) {
            to = None;
        }
    }
    ask(setting.name, to?)
}

/// "make everything dark", "i want the os and all apps in dark mode".
pub fn understand_dark(words: &[String]) -> Option<bool> {
    const SCOPE: &[&str] = &[
        "mode",
        "theme",
        "style",
        "everything",
        "apps",
        "app",
        "os",
        "system",
        "everywhere",
        "desktop",
        "computer",
        "windows",
    ];
    let has = |word: &str| words.iter().any(|w| w == word);
    let dark = match (has("dark"), has("light")) {
        (true, false) => true,
        (false, true) => false,
        _ => return None,
    };
    let fits = words.iter().all(|word| {
        let word = word.as_str();
        SCOPE.contains(&word)
            || FILLER.contains(&word) && !matches!(word, "off" | "stop" | "disable" | "screen")
            || matches!(
                word,
                "dark"
                    | "light"
                    | "whole"
                    | "every"
                    | "go"
                    | "for"
                    | "into"
                    | "settings"
                    | "setting"
                    | "entire"
                    | "this"
                    | "your"
            )
    });
    (fits && words.iter().any(|w| SCOPE.contains(&w.as_str()))).then_some(dark)
}

/// The change that "undo the dark mode" is about.
pub fn named(words: &[String]) -> Option<String> {
    if words.iter().any(|w| w == "dark" || w == "light")
        && words
            .iter()
            .all(|w| ["dark", "light", "mode", "theme", "change", "setting"].contains(&w.as_str()))
    {
        return Some(SHADE.to_string());
    }
    let words = match words {
        [rest @ .., last] if last == "change" || last == "setting" => rest,
        all => all,
    };
    let text = words.join(" ");
    SETTINGS
        .iter()
        .find(|s| s.name == text || s.said.contains(&text.as_str()))
        .map(|s| s.name.to_string())
}

/// What a change between dark and light is called.
pub const SHADE: &str = "dark or light style";

/// Read a model's words: "text size = bigger".
pub fn from_model(target: &str) -> Option<Ask> {
    let (name, value) = target.split_once(['=', ':'])?;
    let name = name.trim().to_lowercase();
    let value = value.trim().to_lowercase();
    let setting = SETTINGS.iter().find(|s| s.name == name)?;
    let to = match value.as_str() {
        "on" | "true" => To::On,
        "off" | "false" => To::Off,
        word if MORE.contains(&word) => To::More,
        word if LESS.contains(&word) => To::Less,
        word if USUAL.contains(&word) => To::Usual,
        word => To::Exactly(word.trim_end_matches('%').to_string()),
    };
    // Wrong pairs, like a size that is "blue", go no further.
    setting.kind.value(&to, "0").ok()?;
    Some(Ask { setting: name, to })
}

/// The names a model may use.
pub fn names() -> String {
    let names: Vec<&str> = SETTINGS.iter().map(|s| s.name).collect();
    names.join(", ")
}

/// "turn off the screen after 10 minutes", in minutes.
fn screen_off_after(words: &[String]) -> Option<u32> {
    let text = words.join(" ");
    if !text.contains("screen") || !text.contains(" off") && !text.contains("timeout") {
        return None;
    }
    let at = words.iter().position(|w| w == "after" || w == "to")?;
    let number: u32 = match words.get(at + 1)?.as_str() {
        "an" | "one" => 1,
        "five" => 5,
        "ten" => 10,
        "fifteen" => 15,
        "thirty" => 30,
        word => word.parse().ok()?,
    };
    match words.get(at + 2).map(String::as_str) {
        Some("minute" | "minutes") if words.len() == at + 3 => Some(number),
        Some("hour" | "hours") if words.len() == at + 3 => Some(number * 60),
        _ => None,
    }
    .filter(|minutes| (1..=720).contains(minutes))
}

fn find(words: &[String], name: &str) -> Option<usize> {
    let name: Vec<&str> = name.split(' ').collect();
    words
        .windows(name.len())
        .position(|window| window.iter().zip(&name).all(|(a, b)| a == b))
}

impl Kind {
    /// The value to write, given what is there now.
    fn value(&self, to: &To, now: &str) -> Result<String, String> {
        let number = || {
            now.rsplit(' ')
                .next()
                .and_then(|n| n.parse::<f64>().ok())
                .unwrap_or_default()
        };
        let no = || Err("that isn't a value it can have".to_string());
        Ok(match (self, to) {
            (Kind::Switch(on, _), To::On) => on.to_string(),
            (Kind::Switch(_, off), To::Off) => off.to_string(),
            (Kind::Switch(on, off), To::Flip) => if now == *on { off } else { on }.to_string(),
            (Kind::Choice(choices), To::Exactly(word)) => {
                match choices.iter().find(|(say, _)| say == word) {
                    Some((_, value)) => value.to_string(),
                    None => return no(),
                }
            }
            (Kind::Percent(low, high, step, usual), to) => {
                let wanted = match to {
                    To::More => number() + step,
                    To::Less => number() - step,
                    To::Usual => *usual,
                    To::Exactly(percent) => match percent.parse::<f64>() {
                        Ok(percent) => percent / 100.0,
                        Err(_) => return no(),
                    },
                    _ => return no(),
                };
                format!("{:?}", wanted.clamp(*low, *high))
            }
            (Kind::Speed, to) => {
                let wanted = match to {
                    To::More => number() + 0.25,
                    To::Less => number() - 0.25,
                    To::Usual => 0.0,
                    _ => return no(),
                };
                format!("{:?}", wanted.clamp(-1.0, 1.0))
            }
            (Kind::Sizes(sizes), to) => {
                let now = number() as u32;
                let size = match to {
                    To::More => sizes.iter().find(|s| **s > now).or(sizes.last()),
                    To::Less => sizes.iter().rev().find(|s| **s < now).or(sizes.first()),
                    To::Usual => sizes.first(),
                    _ => return no(),
                };
                size.copied().unwrap_or(24).to_string()
            }
            (Kind::Minutes, To::Exactly(minutes)) => match minutes.parse::<u32>() {
                Ok(minutes) if minutes <= 720 => format!("uint32 {}", minutes * 60),
                _ => return no(),
            },
            (Kind::Minutes, To::Off) => "uint32 0".to_string(),
            (Kind::Minutes, To::Usual) => "uint32 300".to_string(),
            _ => return no(),
        })
    }

    /// The value in words.
    fn in_words(&self, value: &str) -> String {
        match self {
            Kind::Switch(on, _) => if value == *on { "on" } else { "off" }.to_string(),
            Kind::Choice(choices) => choices
                .iter()
                .rev()
                .find(|(_, v)| *v == value)
                .map_or(value, |(say, _)| say)
                .to_string(),
            Kind::Percent(..) => {
                let share = value.parse::<f64>().unwrap_or(1.0);
                format!("{}%", (share * 100.0).round())
            }
            Kind::Speed => match value.parse::<f64>().unwrap_or_default() {
                0.0 => "normal".to_string(),
                speed => format!("{:+}%", (speed * 100.0).round()),
            },
            Kind::Sizes(_) => value.to_string(),
            Kind::Minutes => match value.trim_start_matches("uint32 ").parse::<u32>() {
                Ok(0) => "never".to_string(),
                Ok(60) => "1 minute".to_string(),
                Ok(seconds) => format!("{} minutes", seconds / 60),
                Err(_) => value.to_string(),
            },
        }
    }
}

/// Where a setting is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Place {
    Setting {
        schema: String,
        key: String,
    },
    /// A line in an app's own JSON settings file, under the home folder.
    File {
        file: PathBuf,
        key: String,
    },
}

/// One value that was changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub what: String,
    #[serde(flatten)]
    pub place: Place,
    /// `None` when nothing was set there.
    pub before: Option<String>,
    pub after: String,
}

/// One request and everything it changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub asked: String,
    pub when: chrono::DateTime<chrono::Local>,
    /// What it was about, to find it again.
    pub about: String,
    pub set: Vec<Set>,
    #[serde(default)]
    pub undone: bool,
}

/// The settings changed so far, newest last.
#[derive(Debug, Clone)]
pub struct Changes {
    path: PathBuf,
}

/// Older changes than this many are let go.
const KEPT: usize = 200;

impl Changes {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn all(&self) -> Vec<Change> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, mut all: Vec<Change>) -> Result<(), String> {
        let extra = all.len().saturating_sub(KEPT);
        all.drain(..extra);
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        if let Some(folder) = self.path.parent() {
            crate::core::paths::create_private_dir(folder).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, text).map_err(|e| e.to_string())
    }

    pub fn add(&self, change: Change) -> Result<(), String> {
        let mut all = self.all();
        all.push(change);
        self.save(all)
    }
}

/// Reads and writes settings for one person.
pub struct Hand<'a> {
    pub runner: &'a dyn Runner,
    pub home: &'a Path,
}

/// What came of a request.
#[derive(Debug, Default)]
pub struct Outcome {
    pub set: Vec<Set>,
    /// What to tell the user.
    pub says: String,
    pub failed: Vec<String>,
}

impl Hand<'_> {
    fn run(&self, command: &str) -> Option<String> {
        let outcome = self.runner.run(command, self.home, Duration::from_secs(10));
        outcome.success().then(|| outcome.stdout.trim().to_string())
    }

    /// The outer `None` means there is no such place on this computer.
    fn read(&self, place: &Place) -> Option<Option<String>> {
        match place {
            Place::Setting { schema, key } => self
                .run(&format!("gsettings get {schema} {key}"))
                .filter(|value| !value.is_empty())
                .map(Some),
            Place::File { file, key } => {
                let file = self.home.join(file);
                match std::fs::read_to_string(&file) {
                    Ok(text) => Some(json_get(&text, key)),
                    // The app is there but has never saved a setting.
                    Err(_) if file.parent().is_some_and(Path::is_dir) => Some(None),
                    Err(_) => None,
                }
            }
        }
    }

    fn write(&self, place: &Place, value: Option<&str>) -> Result<(), String> {
        match (place, value) {
            (Place::Setting { schema, key }, Some(value)) => self
                .run(&format!("gsettings set {schema} {key} {}", quote(value)))
                .map(|_| ())
                .ok_or_else(|| "the desktop didn't accept it".to_string()),
            (Place::Setting { schema, key }, None) => self
                .run(&format!("gsettings reset {schema} {key}"))
                .map(|_| ())
                .ok_or_else(|| "the desktop didn't accept it".to_string()),
            (Place::File { file, key }, value) => {
                let file = self.home.join(file);
                let text = match std::fs::read_to_string(&file) {
                    Ok(text) => text,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                    Err(e) => return Err(e.to_string()),
                };
                let new = json_set(&text, key, value)
                    .ok_or_else(|| "I can't read its settings file".to_string())?;
                std::fs::write(&file, new).map_err(|e| e.to_string())
            }
        }
    }

    /// Set one value, unless it already is.
    fn set(&self, what: &str, place: Place, after: String, done: &mut Outcome) {
        let Some(before) = self.read(&place) else {
            return;
        };
        if before.as_deref() == Some(after.as_str()) {
            return;
        }
        match self.write(&place, Some(&after)) {
            Ok(()) => done.set.push(Set {
                what: what.to_string(),
                place,
                before,
                after,
            }),
            Err(why) => done.failed.push(format!("{what}: {why}")),
        }
    }

    /// Change one setting from the list.
    pub fn change(&self, ask: &Ask) -> Result<Outcome, String> {
        let setting = SETTINGS
            .iter()
            .find(|s| s.name == ask.setting)
            .ok_or("I don't know that setting.")?;
        let mut done = Outcome::default();
        let mut now = None;
        for (schema, key) in setting.places {
            let place = Place::Setting {
                schema: schema.to_string(),
                key: key.to_string(),
            };
            let Some(Some(before)) = self.read(&place) else {
                continue;
            };
            let after = setting
                .kind
                .value(&ask.to, &before)
                .map_err(|why| format!("I can't set the {} to that: {why}.", setting.name))?;
            self.set(setting.name, place, after.clone(), &mut done);
            now = Some(after);
        }
        let Some(now) = now else {
            return Err(format!(
                "I can't find a {} setting on this computer.",
                setting.name
            ));
        };
        if done.set.is_empty() {
            if !done.failed.is_empty() {
                return Err(format!("The {} didn't change.", setting.name));
            }
            done.says = format!(
                "The {} is already {}.",
                setting.name,
                setting.kind.in_words(&now)
            );
        } else {
            done.says = say(setting, &now);
        }
        Ok(done)
    }

    /// Dark or light: the desktop, older apps that look at the theme's name,
    /// and apps with a setting of their own, which are told to follow along.
    pub fn dark(&self, dark: bool, installed: &[App]) -> Result<Outcome, String> {
        let mut done = Outcome::default();
        let shade = if dark { "dark" } else { "light" };
        let interface = |key: &str| Place::Setting {
            schema: INTERFACE.to_string(),
            key: key.to_string(),
        };
        let scheme = interface("color-scheme");
        let Some(Some(now)) = self.read(&scheme) else {
            return Err("I can't find a dark setting on this desktop.".to_string());
        };
        let was_dark = now == "'prefer-dark'";
        if was_dark != dark {
            let value = if dark { "'prefer-dark'" } else { "'default'" };
            self.set("the desktop", scheme, value.to_string(), &mut done);
        }
        for (key, folder) in [("gtk-theme", "themes"), ("icon-theme", "icons")] {
            let place = interface(key);
            if let Some(Some(theme)) = self.read(&place) {
                if let Some(theme) = self.other_shade(theme.trim_matches('\''), dark, folder) {
                    self.set("older apps", place, format!("'{theme}'"), &mut done);
                }
            }
        }

        let (mut told, mut follow, mut own) = (Vec::new(), Vec::new(), Vec::new());
        for look in LOOKS {
            let Some(app) = installed.iter().find(|app| look.is(app)) else {
                continue;
            };
            let (place, value) = match look.how {
                How::Setting(schema, key, value) => (
                    Place::Setting {
                        schema: schema.to_string(),
                        key: key.to_string(),
                    },
                    value,
                ),
                How::File(file, key, value) => (
                    Place::File {
                        file: file.into(),
                        key: key.to_string(),
                    },
                    value,
                ),
                How::Follows => {
                    follow.push(app.name.clone());
                    continue;
                }
                How::Own => {
                    own.push(app.name.clone());
                    continue;
                }
            };
            let (before, failures) = (done.set.len(), done.failed.len());
            self.set(&app.name, place, value.to_string(), &mut done);
            if done.set.len() > before {
                told.push(app.name.clone());
            } else if done.failed.len() == failures {
                follow.push(app.name.clone());
            } else {
                own.push(app.name.clone());
            }
        }

        let mut says = if done.set.is_empty() {
            format!("It's already {shade}.")
        } else if was_dark == dark {
            format!("The desktop was already {shade}.")
        } else {
            format!("Done, it's {shade}.")
        };
        if !told.is_empty() {
            let verb = if told.len() == 1 { "follows" } else { "follow" };
            says += &format!(" {} now {verb} the system too.", list(&told));
        }
        if !own.is_empty() {
            let (keep, their) = if own.len() == 1 {
                ("keeps its own switch", "its settings")
            } else {
                ("keep their own switch", "their settings")
            };
            says += &format!(" {} {keep}, so that one is in {their}.", list(&own));
        }
        if !follow.is_empty() {
            let verb = if follow.len() == 1 {
                "follows"
            } else {
                "follow"
            };
            says += &format!(
                " {} {verb} along unless you told {} otherwise.",
                list(&follow),
                if follow.len() == 1 { "it" } else { "them" }
            );
        }
        done.says = says;
        Ok(done)
    }

    /// "Yaru-blue" and "Yaru-blue-dark" are one theme in two shades. `None`
    /// when it already fits or the other shade isn't installed.
    fn other_shade(&self, theme: &str, dark: bool, folder: &str) -> Option<String> {
        let other = match (dark, theme.strip_suffix("-dark")) {
            (true, None) => format!("{theme}-dark"),
            (false, Some(light)) => light.to_string(),
            _ => return None,
        };
        [
            Path::new("/usr/share").join(folder),
            self.home.join(".local/share").join(folder),
            self.home.join(format!(".{folder}")),
        ]
        .iter()
        .any(|place| place.join(&other).is_dir())
        .then_some(other)
    }

    /// Put every setting back, newest change first.
    pub fn put_all_back(&self, changes: &Changes) -> Result<(), String> {
        let mut all = changes.all();
        for change in all.iter_mut().rev().filter(|change| !change.undone) {
            self.put_back(change)?;
            change.undone = true;
        }
        if all.is_empty() {
            return Ok(());
        }
        changes.save(all)
    }

    /// Put a change back. Returns what was left alone because it has been
    /// changed again since.
    pub fn put_back(&self, change: &Change) -> Result<Vec<String>, String> {
        let mut left = Vec::new();
        for set in change.set.iter().rev() {
            match self.read(&set.place) {
                Some(Some(now)) if now == set.after => {
                    self.write(&set.place, set.before.as_deref())?;
                }
                _ => left.push(set.what.clone()),
            }
        }
        left.dedup();
        Ok(left)
    }
}

fn say(setting: &Setting, value: &str) -> String {
    let value = setting.kind.in_words(value);
    match (setting.name, value.as_str()) {
        ("do not disturb", "on") => "I'll keep notifications quiet.".into(),
        ("do not disturb", _) => "Notifications are back.".into(),
        ("dock hiding", "on") => {
            "The dock hides now. Push the edge of the screen to see it.".into()
        }
        ("dock hiding", _) => "The dock stays in sight now.".into(),
        ("scroll direction", _) => "Scrolling goes the other way now.".into(),
        ("screen timeout", "never") => "The screen stays on now.".into(),
        ("screen timeout", time) => format!("The screen turns off after {time} now."),
        ("clock", _) if value.starts_with("24") => "The clock counts to 24 now.".into(),
        ("clock", _) => "The clock counts to 12 now.".into(),
        ("dock", side) => format!("The dock is at the {side} now."),
        (name @ ("animations" | "event sounds" | "seconds on the clock"), value) => {
            format!("{} are {value} now.", capital(name))
        }
        (name, value) => format!("The {name} is {value} now."),
    }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + letters.as_str())
        .unwrap_or_default()
}

/// "Files, Firefox and Terminal". A long list ends in a count.
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] if names.len() <= 4 => format!("{} and {last}", rest.join(", ")),
        _ => format!("{} and {} more", names[..3].join(", "), names.len() - 3),
    }
}

/// How an app decides between dark and light.
enum How {
    /// A desktop setting of its own, and the value that follows the system.
    Setting(&'static str, &'static str, &'static str),
    /// A line in its settings file, and the value that follows the system.
    File(&'static str, &'static str, &'static str),
    /// Follows the system as it comes.
    Follows,
    /// Only the app itself can switch.
    Own,
}

struct Look {
    /// Ends of the app's desktop file name, without its extension.
    ids: &'static [&'static str],
    how: How,
}

impl Look {
    fn is(&self, app: &App) -> bool {
        // Snaps are called "code_code".
        let id = app.id.to_lowercase();
        let id = id.rsplit('_').next().unwrap_or(&id);
        self.ids.contains(&id)
    }
}

const FOLLOW_IN_CODE: &str = "window.autoDetectColorScheme";

const LOOKS: &[Look] = &[
    Look {
        ids: &["org.gnome.ptyxis"],
        how: How::Setting("org.gnome.Ptyxis", "interface-style", "'system'"),
    },
    Look {
        ids: &["org.gnome.terminal"],
        how: How::Setting(
            "org.gnome.Terminal.Legacy.Settings",
            "theme-variant",
            "'system'",
        ),
    },
    Look {
        ids: &["org.gnome.texteditor"],
        how: How::Setting("org.gnome.TextEditor", "style-variant", "'follow'"),
    },
    Look {
        ids: &["code"],
        how: How::File(".config/Code/User/settings.json", FOLLOW_IN_CODE, "true"),
    },
    Look {
        ids: &["codium", "vscodium"],
        how: How::File(
            ".config/VSCodium/User/settings.json",
            FOLLOW_IN_CODE,
            "true",
        ),
    },
    Look {
        ids: &["cursor"],
        how: How::File(".config/Cursor/User/settings.json", FOLLOW_IN_CODE, "true"),
    },
    Look {
        ids: &["firefox", "firefox-esr", "org.mozilla.firefox"],
        how: How::Follows,
    },
    Look {
        ids: &["thunderbird", "org.mozilla.thunderbird"],
        how: How::Follows,
    },
    Look {
        ids: &["google-chrome", "chromium", "chromium-browser"],
        how: How::Follows,
    },
    Look {
        ids: &["org.gnome.nautilus"],
        how: How::Follows,
    },
    Look {
        ids: &["discord"],
        how: How::Own,
    },
    Look {
        ids: &["slack"],
        how: How::Own,
    },
    Look {
        ids: &["zoom"],
        how: How::Own,
    },
];

/// A key with its value: where the key starts, and the value's two ends.
type Line = (usize, usize, usize);

/// Where a top-level key's value stands in JSON that may have comments, as
/// editors write it. Also returns where the first `{` ends.
fn json_find(text: &str, key: &str) -> Option<(usize, Option<Line>)> {
    let bytes = text.as_bytes();
    let (mut i, mut depth, mut open) = (0, 0usize, None);
    let mut last_string: Option<(usize, String)> = None;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if depth == 1 {
                    last_string = Some((start, text.get(start + 1..i)?.to_string()));
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += text.get(i..)?.find("*/")? + 1;
            }
            b'{' | b'[' => {
                depth += 1;
                if depth == 1 {
                    open = Some(i + 1);
                }
            }
            b'}' | b']' => depth = depth.checked_sub(1)?,
            b':' if depth == 1 => {
                if let Some((start, _)) = last_string.take().filter(|(_, name)| name == key) {
                    let rest = text.get(i + 1..)?;
                    let from = i + 1 + (rest.len() - rest.trim_start().len());
                    let to = from + text.get(from..)?.find([',', '\n', '}'])?;
                    let value = text.get(from..to)?.trim_end();
                    return Some((open?, Some((start, from, from + value.len()))));
                }
            }
            _ => {}
        }
        i += 1;
    }
    (depth == 0).then_some((open?, None))
}

fn json_get(text: &str, key: &str) -> Option<String> {
    let (_, found) = json_find(text, key)?;
    found.map(|(_, from, to)| text[from..to].to_string())
}

/// Change, add or remove one simple value and leave everything else, comments
/// included, as it is.
fn json_set(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    if text.trim().is_empty() {
        return Some(value.map_or(String::new(), |v| format!("{{\n    \"{key}\": {v}\n}}\n")));
    }
    let (open, found) = json_find(text, key)?;
    let mut new = text.to_string();
    match (found, value) {
        (Some((_, from, to)), Some(value)) => new.replace_range(from..to, value),
        (Some((start, _, to)), None) => {
            // Its comma goes too, and the line it stood on.
            let after = &text[to..];
            let comma = after.trim_start().starts_with(',');
            let to = if comma { to + after.find(',')? + 1 } else { to };
            let line = text[..start]
                .rfind('\n')
                .filter(|at| text[*at..start].trim().is_empty());
            new.replace_range(line.unwrap_or(start)..to, "");
        }
        (None, Some(value)) => {
            let comma = if text[open..].trim_start().starts_with('}') {
                ""
            } else {
                ","
            };
            new.insert_str(open, &format!("\n    \"{key}\": {value}{comma}"));
        }
        (None, None) => {}
    }
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<(String, To)> {
        let words: Vec<String> = text.split(' ').map(str::to_string).collect();
        understand(&words).map(|ask| (ask.setting, ask.to))
    }

    #[test]
    fn plain_words_name_a_setting() {
        let exactly = |v: &str| To::Exactly(v.to_string());
        for (text, setting, to) in [
            ("make the text bigger", "text size", To::More),
            ("make the letters a bit smaller", "text size", To::Less),
            ("set the text size to 150%", "text size", exactly("150")),
            ("the text is too small", "text size", To::More),
            ("reset the font size", "text size", To::Usual),
            ("make the mouse pointer bigger", "pointer size", To::More),
            ("make the mouse slower", "pointer speed", To::Less),
            ("reverse the scrolling", "scroll direction", To::Flip),
            ("use a 24 hour clock", "clock", exactly("24")),
            ("show the seconds", "seconds on the clock", To::On),
            ("show the battery percentage", "battery percentage", To::On),
            ("turn off animations", "animations", To::Off),
            (
                "make the accent color green",
                "accent color",
                exactly("green"),
            ),
            ("move the dock to the bottom", "dock", exactly("bottom")),
            ("hide the dock", "dock hiding", To::On),
            ("keep the screen on", "screen timeout", exactly("0")),
            (
                "turn off the screen after 10 minutes",
                "screen timeout",
                exactly("10"),
            ),
            ("turn on the magnifier", "magnifier", To::On),
            ("i'm left-handed", "left-handed mouse", To::On),
        ] {
            assert_eq!(said(text), Some((setting.to_string(), to)), "{text}");
        }
    }

    #[test]
    fn other_sentences_are_left_alone() {
        for text in [
            "make the text bigger in my essay",
            "find the text about scrolling",
            "seconds",
            "how do i move the dock",
            "what is a dock",
            "send a text to robin",
            "why is the mouse slower",
            "turn off the screen",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
    }

    #[test]
    fn dark_for_everything() {
        let dark = |text: &str| {
            let words: Vec<String> = text.split(' ').map(str::to_string).collect();
            understand_dark(&words)
        };
        for text in [
            "make everything dark",
            "i want os and all apps to be dark mode",
            "make the os and all apps dark",
            "change the system to dark",
            "go dark everywhere",
        ] {
            assert_eq!(dark(text), Some(true), "{text}");
        }
        assert_eq!(dark("make everything light"), Some(false));
        for text in [
            "turn on the light",
            "why is everything dark",
            "make a dark photo",
            "it is dark",
        ] {
            assert_eq!(dark(text), None, "{text}");
        }
    }

    #[test]
    fn a_model_can_only_name_what_exists() {
        assert_eq!(
            from_model("text size = bigger").map(|a| a.to),
            Some(To::More)
        );
        for wrong in [
            "text size = blue",
            "password = off",
            "dock = top",
            "text size",
        ] {
            assert_eq!(from_model(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn values_stay_within_reason() {
        let text = Kind::Percent(0.75, 2.0, 0.25, 1.0);
        assert_eq!(text.value(&To::More, "1.0").unwrap(), "1.25");
        assert_eq!(text.value(&To::More, "2.0").unwrap(), "2.0");
        assert_eq!(
            text.value(&To::Exactly("900".into()), "1.0").unwrap(),
            "2.0"
        );
        let pointer = Kind::Sizes(&[24, 32, 48]);
        assert_eq!(pointer.value(&To::More, "24").unwrap(), "32");
        assert_eq!(pointer.value(&To::Less, "24").unwrap(), "24");
        assert_eq!(
            Kind::Minutes
                .value(&To::Exactly("10".into()), "uint32 300")
                .unwrap(),
            "uint32 600"
        );
    }

    #[test]
    fn an_editors_settings_file_keeps_its_comments() {
        let key = "a.b";
        let file =
            "{\n    // \"a.b\": false,\n    \"x\": { \"a.b\": 1 },\n    \"y\": \"a.b: no\"\n}\n";
        assert_eq!(json_get(file, key), None);
        let set = json_set(file, key, Some("true")).unwrap();
        assert_eq!(json_get(&set, key).as_deref(), Some("true"));
        assert!(set.contains("// \"a.b\": false,") && set.contains("\"y\": \"a.b: no\""));
        assert_eq!(json_set(&set, key, None).unwrap(), file);

        let changed = json_set("{\"a.b\": false, \"c\": 2}", key, Some("true")).unwrap();
        assert_eq!(changed, "{\"a.b\": true, \"c\": 2}");
        assert_eq!(
            json_get(&json_set("", key, Some("true")).unwrap(), key).as_deref(),
            Some("true")
        );
        assert_eq!(json_set("not json", key, Some("true")), None);
    }
}
