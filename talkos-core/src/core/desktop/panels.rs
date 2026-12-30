// ============================================================================
// File: talkos-core/src/core/desktop/panels.rs
// Module: Settings Pages
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds the page of GNOME's Settings for whatever TalkOS can't change by
// itself, so that it can at least be opened at the right place.
//
//   - GNOME says in a file for each page what can be found there. So no list
//     of pages is needed: one that a new Ubuntu adds is known at once.
//   - GNOME's own words miss a lot of what people say. KNOWN has more words
//     for the pages, and NOT_THERE has what a page can't do.
//   - Limit: our words are English, and the pages are those of GNOME 50.
// ============================================================================

use std::path::Path;

/// One page, like "Date & Time".
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub name: String,
    /// What to run, like "gnome-control-center system datetime".
    pub command: String,
    /// What GNOME says about the page, in small letters.
    words: Vec<String>,
}

// ============================================================================
// Public API: Reading the Pages
// ============================================================================

/// Returns every page that this computer has.
pub fn installed() -> Vec<Panel> {
    read(Path::new("/usr/share/applications"))
}

/// Returns the pages described in a folder, by name. A file that can't be read
/// or is no settings page is left out.
fn read(folder: &Path) -> Vec<Panel> {
    let mut panels: Vec<Panel> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("gnome-") && name.ends_with("-panel.desktop")
        })
        .filter_map(|entry| parse(&std::fs::read_to_string(entry.path()).ok()?))
        .collect();
    panels.sort_by(|a, b| a.name.cmp(&b.name));
    panels
}

/// Reads a page from the text of the file that GNOME has for it. Returns None
/// if it is something else.
pub fn parse(text: &str) -> Option<Panel> {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    let command = value("Exec")?;
    // The command is run later, so it may only be the settings program with
    // plain words behind it. Anything that a shell could read as more than a
    // word is refused.
    let plain = |c: char| c.is_ascii_alphanumeric() || " -_".contains(c);
    if !command.starts_with("gnome-control-center ") || !command.chars().all(plain) {
        return None;
    }
    let name = value("Name")?.to_string();
    let words = value("Keywords")
        .unwrap_or_default()
        .split(';')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    Some(Panel {
        name,
        command: command.to_string(),
        words,
    })
}

// ============================================================================
// Internal Helpers: What People Call Things
// ============================================================================

/// What people call things, as (page, name of the page, words). GNOME's own
/// words miss a lot of it. The pages within a page have a name of their own,
/// the others have "" and take GNOME's.
const KNOWN: &[(&str, &str, &[&str])] = &[
    (
        "applications",
        "",
        &[
            "default browser",
            "default app",
            "default apps",
            "default program",
            "default programs",
            "default email app",
            "default mail app",
            "default music player",
            "default video player",
            "app permissions",
            "permissions",
            "when i log in",
            "when i sign in",
            "when i start the computer",
            "when the computer starts",
            "starts by itself",
            "start by itself",
            "starting by itself",
            "opening by itself",
            "startup app",
            "startup apps",
            "startup programs",
            "autostart",
            "at startup",
            "on startup",
            "at login",
            "at boot",
        ],
    ),
    ("background", "", &["wallpaper", "background"]),
    (
        "bluetooth",
        "",
        &[
            "bluetooth",
            "pair",
            "pair headphones",
            "pair my headphones",
            "connect my headphones",
            "earbuds",
        ],
    ),
    (
        "color",
        "",
        &[
            "color profile",
            "color profiles",
            "calibrate",
            "calibration",
        ],
    ),
    (
        "system datetime",
        "Date & Time",
        &[
            "time zone",
            "timezone",
            "the date",
            "system time",
            "computer's time",
            "computer time",
        ],
    ),
    (
        "display",
        "",
        &[
            "resolution",
            "refresh rate",
            "hertz",
            "hz",
            "rotate the screen",
            "rotate my screen",
            "flip the screen",
            "screen orientation",
            "on its side",
            "sideways",
            "main display",
            "screen the main one",
            "monitor the main one",
            "second screen",
            "second monitor",
            "external monitor",
            "other monitor",
            "two monitors",
            "primary display",
            "primary screen",
            "primary monitor",
            "main screen",
            "main monitor",
            "mirror",
            "hdr",
            "fractional scaling",
            "refresh rate",
        ],
    ),
    (
        "keyboard",
        "",
        &[
            "shortcut",
            "shortcuts",
            "hotkey",
            "hotkeys",
            "caps lock",
            "compose key",
            "keyboard layout",
            "keyboard layouts",
            "input source",
            "input sources",
            "keyboard",
        ],
    ),
    (
        "mouse",
        "",
        &[
            "right click",
            "scroll speed",
            "scrolling speed",
            "two finger",
            "edge scrolling",
            "trackpad",
            "trackball",
            "primary button",
            "mouse",
        ],
    ),
    (
        "multitasking",
        "",
        &[
            "workspace",
            "workspaces",
            "virtual desktop",
            "virtual desktops",
            "hot corner",
            "snap to the edges",
            "active edges",
            "screen edges",
        ],
    ),
    (
        "network",
        "",
        &[
            "vpn",
            "proxy",
            "ethernet",
            "wired",
            "dns",
            "ip address",
            "static ip",
        ],
    ),
    (
        "notifications",
        "",
        &[
            "notifications",
            "notification",
            "popups",
            "pop-ups",
            "banners",
        ],
    ),
    (
        "online-accounts",
        "",
        &[
            "online account",
            "online accounts",
            "google account",
            "microsoft account",
            "nextcloud",
        ],
    ),
    (
        "power",
        "",
        &[
            "power mode",
            "power saver",
            "power saving",
            "battery saver",
            "performance mode",
            "power button",
            "screen saver",
            "screensaver",
            "lid",
            "hibernate",
            "suspend",
            "sleep",
            "charging",
            "charge limit",
            "stop charging",
            "dim the screen",
            "screen dimming",
        ],
    ),
    ("printers", "", &["printer", "printers"]),
    (
        "privacy camera",
        "Cameras",
        &["camera", "cameras", "webcam"],
    ),
    ("privacy location", "Location", &["location", "gps"]),
    (
        "privacy usage",
        "File History & Trash",
        &[
            "empty the trash automatically",
            "empty trash automatically",
            "temporary files",
            "file history",
            "recent files",
        ],
    ),
    (
        "privacy lock",
        "Screen Lock",
        &["screen lock", "lock screen"],
    ),
    (
        "privacy",
        "",
        &[
            "telemetry",
            "usage data",
            "error reports",
            "crash reports",
            "connectivity",
            "microphone access",
            "privacy",
            "security",
        ],
    ),
    (
        "search",
        "",
        &["search results", "search locations", "search box"],
    ),
    (
        "sharing",
        "",
        &["media sharing", "public folder", "sharing"],
    ),
    (
        "sound",
        "",
        &[
            "microphone",
            "mic",
            "speakers",
            "headphones",
            "headset",
            "output device",
            "input device",
            "sound balance",
            "alert sound",
            "startup sound",
            "sound when it starts",
            "volume levels",
        ],
    ),
    (
        "system about",
        "About",
        &[
            "computer name",
            "computer's name",
            "computers name",
            "device name",
            "hostname",
            "name of this computer",
            "name of my computer",
            "name of the computer",
            "rename this computer",
            "rename my computer",
            "rename the computer",
        ],
    ),
    (
        "system region",
        "Region & Language",
        &[
            "language",
            "number format",
            "date format",
            "number formats",
            "date formats",
            "region",
            "units",
            "currency",
        ],
    ),
    (
        "system remote-desktop",
        "Remote Desktop",
        &[
            "remote desktop",
            "remote login",
            "rdp",
            "screen sharing",
            "share my screen",
            "share the screen",
        ],
    ),
    (
        "system users",
        "Users",
        &[
            "password",
            "fingerprint",
            "another user",
            "new user",
            "user account",
            "automatic login",
            "log me in automatically",
            "log me in by itself",
            "log in automatically",
            "sign me in automatically",
            "auto login",
            "autologin",
            "profile picture",
            "avatar",
            "administrator",
        ],
    ),
    (
        "ubuntu",
        "",
        &[
            "dock",
            "taskbar",
            "task bar",
            "launcher",
            "desktop icons",
            "new icons",
        ],
    ),
    (
        "universal-access",
        "",
        &[
            "accessibility",
            "visual alerts",
            "double click",
            "double-click",
            "double clicking",
            "screen flash",
            "repeat faster",
            "repeat slower",
            "repeat speed",
            "repeat delay",
            "repeat rate",
            "color blind",
            "typing assist",
        ],
    ),
    (
        "wacom",
        "",
        &["drawing tablet", "graphics tablet", "stylus"],
    ),
    (
        "wellbeing",
        "",
        &[
            "break reminder",
            "break reminders",
            "screen time",
            "take breaks",
        ],
    ),
    (
        "wifi",
        "",
        &[
            "wifi",
            "wi-fi",
            "wireless",
            "hotspot",
            "hidden network",
            "airplane mode",
        ],
    ),
    ("wwan", "", &["sim card", "mobile data"]),
];

/// What people ask for that the page about it has no switch for, as far as the
/// labels on it go. Looked up in GNOME 50.
const NOT_THERE: &[(&str, &[&str])] = &[
    (
        "ubuntu",
        &[
            "transparent",
            "transparency",
            "translucent",
            "opacity",
            "opaque",
            "blur",
            "blurry",
            "color",
            "colour",
            "black",
            "white",
            "round",
            "rounded",
            "corners",
            "shadow",
            "thinner",
            "thicker",
            "width",
            "height",
            "top",
            "font",
            "clock",
        ],
    ),
    (
        "system datetime",
        &[
            "hide", "off", "remove", "font", "color", "colour", "bigger", "smaller", "size",
        ],
    ),
    (
        "background",
        &[
            "video",
            "live",
            "animated",
            "moving",
            "slideshow",
            "gif",
            "off",
            "hide",
            "remove",
        ],
    ),
    (
        "keyboard",
        &["light", "backlight", "color", "colour", "sound", "caps"],
    ),
    ("mouse", &["color", "colour", "sound", "shake"]),
    (
        "notifications",
        &[
            "color", "colour", "position", "corner", "left", "right", "bottom", "move",
        ],
    ),
    ("sound", &["equalizer", "bass", "treble"]),
    ("power", &["hibernate", "hibernation", "saver", "lid"]),
    ("display", &["contrast", "gamma", "saturation"]),
    ("wifi", &["faster", "speed", "slow"]),
];

// ============================================================================
// Public API: Does It Fit?
// ============================================================================

/// How sure it is that a page has what someone asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The page has it.
    Holds,
    /// The closest there is.
    MayHold,
    /// It is about the same thing, and has no switch for this.
    Not,
}

/// Returns whether this page has the switch for what was said. `panels` are
/// all pages of this computer.
pub fn fit(panels: &[Panel], panel: &Panel, said: &str) -> Fit {
    let words = words_of(said);
    let page = panel.command.trim_start_matches("gnome-control-center ");
    let not = NOT_THERE
        .iter()
        .filter(|(name, _)| *name == page)
        .any(|(_, not)| not.iter().any(|n| words.iter().any(|w| w == n)));
    if not {
        return Fit::Not;
    }
    match sure(panels, said) {
        Some(known) if known.command == panel.command => Fit::Holds,
        _ => Fit::MayHold,
    }
}

// ============================================================================
// Internal Helpers: Words
// ============================================================================

/// Words of GNOME's that say too little by themselves: "make me a video" is
/// about no setting.
const VAGUE: &[&str] = &[
    "name",
    "video",
    "videos",
    "photo",
    "photos",
    "picture",
    "pictures",
    "movies",
    "media",
    "audio",
    "music",
    "find",
    "search",
    "hide",
    "index",
    "results",
    "files",
    "light",
    "dark",
    "number",
    "numbers",
    "date",
    "mail",
    "calendar",
    "contact",
    "web",
    "online",
    "chat",
    "message",
    "print",
    "paper",
    "private",
    "history",
    "error",
    "bug",
    "issue",
    "usage",
    "information",
    "details",
    "model",
    "memory",
    "software",
    "version",
    "application",
    "window",
    "windows",
    "desktop",
    "screen",
    "button",
    "click",
    "text",
    "size",
    "big",
    "high",
    "large",
    "high",
    "speed",
    "find",
    "locate",
    "visual",
    "typing",
    "face",
    "kid",
    "child",
    "login",
    "logo",
    "customize",
    "corner",
    "productivity",
    "daily",
    "time",
    "share",
    "host",
    "server",
    "country",
    "network",
    "source",
    "input",
    "output",
    "balance",
    "card",
    "power",
    "energy",
    "blue",
    "color",
    "panel",
    "zoom",
    "lock",
    "access",
    "style",
    "document",
    "documents",
    "units",
    "operating",
    "usb",
    "disc",
    "breaks",
    "limits",
    "character",
    "sound",
    "bluetooth",
    "default",
    "preferred",
];

/// Returns the words of a sentence in small letters, without marks. An
/// apostrophe or a hyphen inside stays.
fn words_of(said: &str) -> Vec<String> {
    said.to_lowercase()
        .replace('\u{2019}', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

// ============================================================================
// Public API: Finding a Page
// ============================================================================

/// Returns the page for something that is a setting beyond doubt, by the names
/// that people have for it. The longest name decides. None if no name is in
/// `said`, or this computer has no such page.
pub fn sure(panels: &[Panel], said: &str) -> Option<Panel> {
    let words = words_of(said);
    // True if all words of the name stand in the sentence, next to each other
    // and in that order.
    let there = |name: &str| {
        let name: Vec<&str> = name.split(' ').collect();
        words
            .windows(name.len())
            .any(|w| w.iter().zip(&name).all(|(a, b)| a == b))
    };
    let (page, called, _) = KNOWN
        .iter()
        .filter_map(|(page, called, names)| {
            let longest = names.iter().filter(|n| there(n)).map(|n| n.len()).max()?;
            Some((page, called, longest))
        })
        .max_by_key(|(.., longest)| *longest)?;
    let command = format!("gnome-control-center {page}");
    if let Some(panel) = panels.iter().find(|p| p.command == command) {
        return Some(panel.clone());
    }
    // A page within a page is there when the outer one is.
    let (outer, _) = page.split_once(' ')?;
    let outer = format!("gnome-control-center {outer}");
    panels.iter().find(|p| p.command == outer).map(|p| Panel {
        name: match called.is_empty() {
            true => p.name.clone(),
            false => called.to_string(),
        },
        command,
        words: Vec::new(),
    })
}

/// Returns the longest name of something on a page that is in `said`, such as
/// "startup sound". None if there is none.
pub fn named(said: &str) -> Option<&'static str> {
    let words = words_of(said);
    let names = KNOWN.iter().flat_map(|(_, _, names)| names.iter().copied());
    let there = names.filter(|name| {
        let name: Vec<&str> = name.split(' ').collect();
        words
            .windows(name.len())
            .any(|w| w.iter().zip(&name).all(|(a, b)| a == b))
    });
    there.max_by_key(|name| name.len())
}

/// Returns a few things that are on a page, for people to read: "keyboard
/// layout, compose key".
pub fn some_of(panel: &Panel) -> String {
    const MOST: usize = 7;
    let page = panel.command.trim_start_matches("gnome-control-center ");
    let known = KNOWN.iter().filter(|(known, ..)| *known == page);
    let names = known.flat_map(|(_, _, names)| names.iter().map(|name| name.to_string()));
    let all = names.chain(panel.words.iter().cloned());
    all.take(MOST).collect::<Vec<_>>().join(", ")
}

/// Returns true if this word belongs to the page: one of its names, or a word
/// that the page says about itself. An "s" at the end makes no difference.
pub fn knows(panel: &Panel, word: &str) -> bool {
    let word = word.to_lowercase();
    let page = panel.command.trim_start_matches("gnome-control-center ");
    let same = |other: &str| other.trim_end_matches('s') == word.trim_end_matches('s');
    let named = KNOWN
        .iter()
        .filter(|(known, ..)| *known == page)
        .any(|(_, _, names)| names.iter().any(|name| name.split(' ').any(same)));
    named
        || panel.name.to_lowercase().split(' ').any(same)
        || panel
            .words
            .iter()
            .any(|w| w.to_lowercase().split(' ').any(same))
}

/// Returns the page that fits best what someone says, or None if none does.
///
/// First come the names in KNOWN. If there is none, each page gets points: a
/// word in its name counts more than one it only mentions.
pub fn best(panels: &[Panel], said: &str) -> Option<Panel> {
    if let Some(panel) = sure(panels, said) {
        return Some(panel);
    }
    const SMALL: &[&str] = &[
        "the", "my", "a", "to", "of", "in", "on", "for", "and", "i", "want", "change", "set",
        "settings", "setting", "make", "can", "you", "please", "it", "is", "computer", "add",
        "new", "turn", "off", "open", "how", "do", "use", "device", "system",
    ];
    let words: Vec<String> = words_of(said)
        .into_iter()
        .filter(|w| w.len() > 2 && !SMALL.contains(&w.as_str()))
        .collect();
    let same = |a: &str, b: &str| {
        let bare = |w: &str| w.trim_end_matches('s').to_string();
        bare(a) == bare(b)
    };
    let score = |panel: &Panel| -> usize {
        let name = panel.name.to_lowercase();
        words
            .iter()
            .map(|word| {
                let named = name
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|n| same(n, word));
                let vague = VAGUE.iter().any(|v| same(v, word));
                let mentioned = !vague && panel.words.iter().any(|w| same(w, word));
                3 * usize::from(named && !vague) + 2 * usize::from(mentioned)
            })
            .sum()
    };
    let top = panels.iter().map(score).max().filter(|s| *s > 0)?;
    panels.iter().find(|p| score(p) == top).cloned()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a page the way GNOME's file would describe it.
    fn panel(name: &str, page: &str, words: &str) -> Panel {
        parse(&format!(
            "[Desktop Entry]\nName={name}\nExec=gnome-control-center {page}\nKeywords={words}\n"
        ))
        .unwrap()
    }

    /// Checks that everyday requests find the right page, and that nonsense
    /// finds none.
    #[test]
    fn finds_the_page_from_gnomes_own_words() {
        let panels = [
            panel("Date & Time", "system datetime", "Clock;Timezone;Location;"),
            panel(
                "Printers",
                "printers",
                "Printer;Queue;Print;Paper;Ink;Toner;",
            ),
            panel(
                "Users",
                "system users",
                "Login;Name;Fingerprint;Avatar;Password;",
            ),
            panel("System", "system", "timezone;password;clock;"),
        ];
        for (said, page) in [
            ("change my timezone", "system datetime"),
            ("add a printer", "printers"),
            ("i want to change my password", "system users"),
            ("set up my fingerprint", "system users"),
            // A page within one that is there, under the name people have.
            ("let my friend use remote desktop", "system remote-desktop"),
            ("turn down the ink use", "printers"),
        ] {
            let found = best(&panels, said).expect(said);
            assert_eq!(
                found.command,
                format!("gnome-control-center {page}"),
                "{said}"
            );
        }
        assert_eq!(best(&panels, "make me a sandwich"), None);
    }

    /// Checks that a file with another command, or with a second one behind it,
    /// is refused.
    #[test]
    fn takes_no_command_that_is_not_a_settings_page() {
        assert_eq!(parse("Name=X\nExec=rm -rf /\n"), None);
        assert_eq!(parse("Name=X\nExec=gnome-control-center a; rm b\n"), None);
    }
}

// END OF FILE
