//! Settings the user can change by asking, and putting them back.
//!
//! Every desktop has a settings app that people have to learn. Here a setting
//! is one line in [`SETTINGS`]: what people call it, where it lives, and what
//! values make sense. Nothing outside that list can be changed this way, so a
//! language model that picks from it can't invent a setting or a value.
//!
//! Each change goes into the undo journal ([`crate::core::undo`]).

use crate::t;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::apps::App;
use crate::core::undo::{Hand, Place, Set};

/// What someone wants a setting to be.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum To {
    On,
    Off,
    /// The other way round from now.
    Flip,
    More,
    Less,
    /// So many times what it is now, like "2" or "0.5".
    Times(String),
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
    /// Sizes with a name, from small to large, and the usual one.
    Steps(&'static [(&'static str, &'static str)], &'static str),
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
/// What is on Ubuntu's desktop.
const ICONS: &str = "org.gnome.shell.extensions.ding";
/// Settings of our own, from the extension in packaging/.
const OURS: &str = "org.talkos.desktop";
const HELPERS: &str = "org.gnome.desktop.a11y.applications";
/// Ubuntu throws away what lay in the trash for 30 days, if you want it to.
const BY_ITSELF: &str = "emptying the trash after 30 days";

const SETTINGS: &[Setting] = &[
    Setting {
        name: "text size",
        said: &[
            "text size",
            "font size",
            "letter size",
            "type size",
            "size of the text",
            "size of the letters",
            "size of the font",
            "print",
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
            "mouse cursor",
            "mouse size",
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
            "mouse sensitivity",
            "pointer sensitivity",
            "cursor speed",
            "touchpad sensitivity",
            "trackpad sensitivity",
            "trackpad speed",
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
            "natural scroll",
            "inverted scrolling",
            "inverse scrolling",
            "inverted scroll",
            "reverse scrolling",
            "reversed scrolling",
            "scroll direction",
            "scroll wheel",
            "scrolling",
            "scroll",
        ],
        places: &[(MOUSE, "natural-scroll"), (TOUCHPAD, "natural-scroll")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "tap to click",
        said: &[
            "tap to click",
            "tapping to click",
            "tap clicking",
            "touch to click",
            "tap click",
        ],
        places: &[(TOUCHPAD, "tap-to-click")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "left-handed mouse",
        said: &[
            "left-handed mouse",
            "left handed mouse",
            "lefty mouse",
            "lefty mode",
            "mouse for left-handers",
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
            "seconds in the time",
            "seconds with the time",
            "clock seconds",
            "the seconds",
            "seconds",
        ],
        places: &[(INTERFACE, "clock-show-seconds")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "weekday on the clock",
        said: &[
            "weekday on the clock",
            "weekday in the clock",
            "weekday by the clock",
            "day of the week on the clock",
            "day of the week in the clock",
            "day of the week by the clock",
            "day of the week next to the clock",
            "day of the week",
            "weekday",
        ],
        places: &[(INTERFACE, "clock-show-weekday")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "battery percentage",
        said: &[
            "battery percentage",
            "battery percent",
            "percentage of the battery",
            "percent of the battery",
            "battery level in the bar",
            "battery level",
            "battery number",
        ],
        places: &[(INTERFACE, "show-battery-percentage")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "animations",
        said: &[
            "animations",
            "animation",
            "window effects",
            "visual effects",
            "desktop effects",
            "screen effects",
            "motion effects",
            "transitions",
        ],
        places: &[(INTERFACE, "enable-animations")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "accent color",
        said: &[
            "accent color",
            "accent colour",
            "theme color",
            "theme colour",
            "system color",
            "system colour",
            "color of the buttons",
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
        name: "dock in sight",
        said: &["dock in sight"],
        places: &[(DOCK, "manualhide")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "dock hiding",
        said: &[
            "dock hiding",
            "auto-hide the dock",
            "autohide the dock",
            "auto hide the dock",
        ],
        places: &[(DOCK, "dock-fixed")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "home icon",
        said: &["home icon", "home folder icon"],
        places: &[(ICONS, "show-home")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "trash icon",
        said: &["trash icon", "trash can icon"],
        places: &[(ICONS, "show-trash")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "drive icons",
        said: &["drive icons", "drive icon", "disk icons"],
        places: &[(ICONS, "show-volumes")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "top bar",
        said: &["top bar", "top panel", "menu bar"],
        places: &[(OURS, "hide-top-bar")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "corner clock",
        said: &["corner clock", "clock in the corner"],
        places: &[(OURS, "show-clock")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "place of the clock",
        said: &["clock corner", "place of the clock"],
        places: &[(OURS, "clock-corner")],
        kind: Kind::Choice(&[
            ("top-left", "'top-left'"),
            ("top-right", "'top-right'"),
            ("bottom-left", "'bottom-left'"),
            ("bottom-right", "'bottom-right'"),
        ]),
    },
    Setting {
        name: "arrow to the next desktop",
        said: &[
            "arrow to the next desktop",
            "arrow to desktop two",
            "arrow to desktop 2",
            "desktop arrow",
            "arrow at the top right",
            "arrow in the corner",
            "arrow at the top",
        ],
        places: &[(OURS, "desktop-arrow")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "side of the arrow",
        said: &["side of the arrow", "side of the desktop arrow"],
        places: &[(OURS, "desktop-arrow-side")],
        kind: Kind::Choice(&[("right", "'right'"), ("left", "'left'")]),
    },
    Setting {
        name: "same bar on every desktop",
        said: &[
            "same bar on every desktop",
            "same bar on all desktops",
            "same bar everywhere",
            "one bar on every desktop",
            "one bar on all desktops",
            "bar on every desktop",
            "bar on all desktops",
            "buttons to the other desktops",
            "buttons to the next desktops",
            "buttons to the next desktop",
            "desktop buttons",
            "buttons at the top of the desktops",
            "buttons between desktops",
            "buttons between the desktops",
        ],
        places: &[(OURS, "way-buttons")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "what the time opens",
        said: &[
            "what the time opens",
            "what a click on the time opens",
            "what clicking the time opens",
            "clicking the time",
            "click on the time",
            "clicking the clock",
            "click on the clock",
        ],
        places: &[(OURS, "time-opens")],
        kind: Kind::Choice(&[
            ("settings", "'settings'"),
            ("the settings", "'settings'"),
            ("calendar", "'calendar'"),
            ("the calendar", "'calendar'"),
        ]),
    },
    Setting {
        name: "double click on the time",
        said: &[
            "double click on the time",
            "double clicking the time",
            "double click on the clock",
        ],
        places: &[(OURS, "time-twice")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "look of the desktop buttons",
        said: &[
            "look of the desktop buttons",
            "desktop button look",
            "desktop button style",
            "style of the desktop buttons",
            "look of the buttons to the other desktops",
            "way to the other desktops",
        ],
        places: &[(OURS, "way-look")],
        kind: Kind::Choice(&[
            ("names", "'names'"),
            ("arrows", "'arrows'"),
            ("dots", "'dots'"),
            ("sleek", "'dots'"),
        ]),
    },
    Setting {
        name: "color of the desktop buttons",
        said: &[
            "color of the desktop buttons",
            "colour of the desktop buttons",
            "desktop button color",
            "desktop buttons color",
            "color of the desktop dots",
            "color of the desktop arrows",
            "desktop dots color",
            "desktop arrows color",
            "color of the buttons to the other desktops",
        ],
        places: &[(OURS, "way-color")],
        // In the middle between light and dark, so that they can be seen on
        // either bar.
        kind: Kind::Choice(&[
            ("usual", "''"),
            ("blue", "'#4c8fe0'"),
            ("teal", "'#2a9d94'"),
            ("green", "'#3f9e4d'"),
            ("yellow", "'#c79a10'"),
            ("orange", "'#dd7a2b'"),
            ("red", "'#dc5050'"),
            ("pink", "'#d9609c'"),
            ("purple", "'#9a6fe0'"),
            ("brown", "'#a5764d'"),
            ("gray", "'#868e99'"),
            ("grey", "'#868e99'"),
            ("white", "'#ffffff'"),
            ("black", "'#000000'"),
        ]),
    },
    Setting {
        name: "coming to me after a drop on the taco",
        said: &["coming to me after a drop on the taco"],
        places: &[(OURS, "drop-goes")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "super key",
        said: &["super key", "windows key", "win key", "start key"],
        places: &[(OURS, "super-key")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "screen timeout",
        said: &[
            "screen timeout",
            "display timeout",
            "monitor timeout",
            "screen time out",
            "screen sleep time",
            "screensaver",
            "screen saver",
            "screen off",
        ],
        places: &[("org.gnome.desktop.session", "idle-delay")],
        kind: Kind::Minutes,
    },
    Setting {
        name: "night light",
        said: &[
            "night light",
            "nightlight",
            "night shift",
            "blue light filter",
            "blue-light filter",
            "bluelight filter",
            "blue light reduction",
            "warm colors at night",
            "warm screen",
            "eye saver",
        ],
        places: &[(
            "org.gnome.settings-daemon.plugins.color",
            "night-light-enabled",
        )],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "do not disturb",
        said: &[
            "do not disturb",
            "don't disturb",
            "dnd",
            "focus mode",
            "quiet mode",
            "concentration mode",
        ],
        places: &[("org.gnome.desktop.notifications", "show-banners")],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "event sounds",
        said: &[
            "event sounds",
            "system sounds",
            "alert sounds",
            "warning sounds",
            "notification sounds",
            "error sounds",
        ],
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
        said: &["screen reader", "narrator", "voiceover", "voice over"],
        places: &[(HELPERS, "screen-reader-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "magnifier",
        said: &[
            "screen magnifier",
            "magnifying glass",
            "magnifier",
            "screen zoom",
        ],
        places: &[(HELPERS, "screen-magnifier-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "on-screen keyboard",
        said: &[
            "on-screen keyboard",
            "on screen keyboard",
            "onscreen keyboard",
            "virtual keyboard",
            "touch keyboard",
            "software keyboard",
            "screen keyboard",
        ],
        places: &[(HELPERS, "screen-keyboard-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "centered dock icons",
        said: &["centered dock icons", "dock icons in the middle"],
        places: &[(DOCK, "always-center-icons")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "dock icon size",
        said: &[
            "dock icons",
            "icons in the dock",
            "icons on the dock",
            "dock size",
            "dock",
        ],
        places: &[(DOCK, "dash-max-icon-size")],
        kind: Kind::Sizes(&[48, 24, 32, 40, 56, 64]),
    },
    Setting {
        name: "app icon size",
        said: &[
            "app icons",
            "icons in show apps",
            "icons in the list of apps",
            "icons in the app grid",
        ],
        places: &[(OURS, "apps-icon-size")],
        kind: Kind::Sizes(&[96, 40, 48, 64, 80, 128]),
    },
    Setting {
        name: "desktop icon size",
        said: &[
            "desktop icons",
            "icons on the desktop",
            "icons on my desktop",
        ],
        places: &[(ICONS, "icon-size")],
        kind: Kind::Steps(
            &[
                ("tiny", "'tiny'"),
                ("small", "'small'"),
                ("normal", "'standard'"),
                ("large", "'large'"),
            ],
            "'standard'",
        ),
    },
    Setting {
        name: "long dock",
        said: &["long dock", "full-width dock", "full width dock"],
        places: &[(DOCK, "extend-height")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "dock on every screen",
        said: &[
            "dock on every screen",
            "dock on every monitor",
            "dock on all screens",
            "dock on all my screens",
            "dock on all monitors",
            "dock on all my monitors",
            "dock on both screens",
            "dock on both monitors",
        ],
        places: &[(DOCK, "multi-monitor")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "trash in the dock",
        said: &[
            "trash in the dock",
            "trash on the dock",
            "trash can in the dock",
        ],
        places: &[(DOCK, "show-trash")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "drives in the dock",
        said: &[
            "drives in the dock",
            "drives on the dock",
            "disks in the dock",
        ],
        places: &[(DOCK, "show-mounts")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "apps button in the dock",
        said: &["apps button in the dock", "apps button", "show apps button"],
        places: &[(DOCK, "show-show-apps-button")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: BY_ITSELF,
        said: &[
            "automatic trash emptying",
            BY_ITSELF,
            "emptying the trash automatically",
        ],
        places: &[("org.gnome.desktop.privacy", "remove-old-trash-files")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "hot corner",
        said: &["hot corner", "hot corners"],
        places: &[(INTERFACE, "enable-hot-corners")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "window buttons",
        said: &[
            "window buttons",
            "close button",
            "close buttons",
            "minimize button",
            "title bar buttons",
        ],
        places: &[("org.gnome.desktop.wm.preferences", "button-layout")],
        kind: Kind::Choice(&[
            ("left", "'close,minimize,maximize:'"),
            ("right", "':minimize,maximize,close'"),
        ]),
    },
    Setting {
        name: "cursor blinking",
        said: &["cursor blinking", "blinking cursor"],
        places: &[(INTERFACE, "cursor-blink")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "middle-click paste",
        said: &[
            "middle-click paste",
            "middle click paste",
            "middle-click pasting",
            "middle click pasting",
        ],
        places: &[(INTERFACE, "gtk-enable-primary-paste")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "mouse acceleration",
        said: &["mouse acceleration", "pointer acceleration"],
        places: &[(MOUSE, "accel-profile")],
        kind: Kind::Switch("'default'", "'flat'"),
    },
    Setting {
        name: "touchpad",
        said: &["touchpad", "trackpad"],
        places: &[(TOUCHPAD, "send-events")],
        kind: Kind::Switch("'enabled'", "'disabled'"),
    },
    Setting {
        name: "key repeat",
        said: &[
            "key repeat",
            "keyboard repeat",
            "repeat keys",
            "repeating keys",
        ],
        places: &[("org.gnome.desktop.peripherals.keyboard", "repeat")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "sticky keys",
        said: &["sticky keys"],
        places: &[("org.gnome.desktop.a11y.keyboard", "stickykeys-enable")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "slow keys",
        said: &["slow keys"],
        places: &[("org.gnome.desktop.a11y.keyboard", "slowkeys-enable")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "bounce keys",
        said: &["bounce keys"],
        places: &[("org.gnome.desktop.a11y.keyboard", "bouncekeys-enable")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "mouse keys",
        said: &["mouse keys"],
        places: &[("org.gnome.desktop.a11y.keyboard", "mousekeys-enable")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "screen rotation",
        said: &[
            "automatic screen rotation",
            "screen rotation",
            "auto-rotate",
            "auto rotate",
            "auto-rotation",
            "auto rotation",
            "automatic rotation",
        ],
        places: &[(
            "org.gnome.settings-daemon.peripherals.touchscreen",
            "orientation-lock",
        )],
        kind: Kind::Switch("false", "true"),
    },
    Setting {
        name: "automatic brightness",
        said: &[
            "automatic brightness",
            "auto brightness",
            "auto-brightness",
            "adaptive brightness",
        ],
        places: &[("org.gnome.settings-daemon.plugins.power", "ambient-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "automatic sleep",
        said: &[
            "automatic sleep",
            "auto sleep",
            "auto-sleep",
            "automatic suspend",
            "auto suspend",
        ],
        places: &[
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-ac-type",
            ),
            (
                "org.gnome.settings-daemon.plugins.power",
                "sleep-inactive-battery-type",
            ),
        ],
        kind: Kind::Switch("'suspend'", "'nothing'"),
    },
    Setting {
        name: "power button",
        said: &["power button"],
        places: &[(
            "org.gnome.settings-daemon.plugins.power",
            "power-button-action",
        )],
        kind: Kind::Choice(&[
            ("ask", "'interactive'"),
            ("sleep", "'suspend'"),
            ("suspend", "'suspend'"),
            ("hibernate", "'hibernate'"),
            ("nothing", "'nothing'"),
        ]),
    },
    Setting {
        name: "automatic screen lock",
        said: &[
            "automatic screen lock",
            "automatic lock",
            "auto lock",
            "auto-lock",
            "screen lock",
        ],
        places: &[("org.gnome.desktop.screensaver", "lock-enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "notifications on the lock screen",
        said: &[
            "notifications on the lock screen",
            "notifications on my lock screen",
            "lock screen notifications",
        ],
        places: &[("org.gnome.desktop.notifications", "show-in-lock-screen")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "location services",
        said: &[
            "location services",
            "location service",
            "location tracking",
            "location access",
            "location",
            "gps",
        ],
        places: &[("org.gnome.system.location", "enabled")],
        kind: Kind::Switch("true", "false"),
    },
    Setting {
        name: "list of recent files",
        said: &["list of recent files", "recent files list", "file history"],
        places: &[("org.gnome.desktop.privacy", "remember-recent-files")],
        kind: Kind::Switch("true", "false"),
    },
];

/// Names for one value of a setting: who says "military time" has said both
/// what it is about and how it should be.
const VALUES: &[(&str, &str, Way)] = &[
    ("military time", "clock", TO_24),
    ("military clock", "clock", TO_24),
    ("24 hour time", "clock", TO_24),
    ("24-hour time", "clock", TO_24),
    ("24 hour format", "clock", TO_24),
    ("24-hour format", "clock", TO_24),
    ("24 hour clock", "clock", TO_24),
    ("24-hour clock", "clock", TO_24),
    ("twenty four hour clock", "clock", TO_24),
    ("twenty-four hour clock", "clock", TO_24),
    ("24h", "clock", TO_24),
    ("24 hours", "clock", TO_24),
    ("regular time", "clock", TO_12),
    ("normal time", "clock", TO_12),
    ("civilian time", "clock", TO_12),
    ("12 hour time", "clock", TO_12),
    ("12-hour time", "clock", TO_12),
    ("12 hour format", "clock", TO_12),
    ("12-hour format", "clock", TO_12),
    ("12 hour clock", "clock", TO_12),
    ("12-hour clock", "clock", TO_12),
    ("twelve hour clock", "clock", TO_12),
    ("12h", "clock", TO_12),
    ("12 hours", "clock", TO_12),
    ("am and pm", "clock", TO_12),
    ("am or pm", "clock", TO_12),
    ("am pm", "clock", TO_12),
    ("notifications", "do not disturb", Way::Off),
    ("popups", "do not disturb", Way::Off),
    ("pop-ups", "do not disturb", Way::Off),
    ("notification banners", "do not disturb", Way::Off),
];
const TO_24: Way = Way::Is("24", "12");
const TO_12: Way = Way::Is("12", "24");

#[derive(Clone, Copy)]
enum Way {
    /// Having it means that the setting is off.
    Off,
    /// This choice, and the other one for who doesn't want it.
    Is(&'static str, &'static str),
}

impl Way {
    fn to(self, wanted: bool) -> To {
        match (self, wanted) {
            (Way::Off, true) => To::Off,
            (Way::Off, false) => To::On,
            (Way::Is(this, _), true) | (Way::Is(_, this), false) => To::Exactly(this.into()),
        }
    }
}

/// "Switch the clock to military time", "no more military time", "I hate
/// military time, go back to am and pm". The last one that is wanted counts.
fn value_named(words: &[String], longer_than: usize) -> Option<Ask> {
    const NOT: &[&str] = &[
        "no", "not", "off", "stop", "disable", "without", "don't", "dont", "hate", "mute",
        "silence", "hide", "against", "kill", "block", "quit", "never", "lose",
    ];
    const AROUND: &[&str] = &[
        "format", "clock", "clocks", "more", "go", "over", "again", "say", "display", "instead",
        "just", "can", "could", "you", "let's", "lets", "using", "showing", "see", "get", "rid",
        "do", "for", "from", "into", "as", "your", "this", "these", "those", "any", "system",
        "ubuntu", "computer", "way", "prefer", "rather", "keep", "start", "by", "only",
    ];
    let mut found: Vec<(usize, usize, &'static str, Way)> = Vec::new();
    for (name, setting, way) in VALUES {
        if let Some(at) = find(words, name) {
            let end = at + name.split(' ').count();
            found.push((at, end, *setting, *way));
        }
    }
    // "24 hour clock" and not the "24 hour" in it.
    found.sort_by_key(|(at, end, ..)| (*at, std::cmp::Reverse(*end)));
    let mut kept: Vec<(usize, usize, &'static str, Way)> = Vec::new();
    for one in found {
        if kept.last().is_none_or(|last| one.0 >= last.1) {
            kept.push(one);
        }
    }
    let first = kept.first()?;
    let long: usize = words[first.0..first.1].iter().map(|w| w.len() + 1).sum();
    if long <= longer_than || kept.iter().any(|one| one.2 != first.2) {
        return None;
    }
    let inside = |i: usize| kept.iter().any(|(at, end, ..)| (*at..*end).contains(&i));
    let fits = (0..words.len()).all(|i| {
        let word = words[i].as_str();
        inside(i) || NOT.contains(&word) || AROUND.contains(&word) || FILLER.contains(&word)
    });
    if !fits {
        return None;
    }
    let mut from = 0;
    let mut ways = kept.iter().enumerate().map(|(n, (at, end, _, way))| {
        // What stands after the last one is about that one.
        let to = if n + 1 == kept.len() {
            words.len()
        } else {
            *at
        };
        let part = (from..to).filter(|i| !inside(*i));
        let refused = part.filter(|i| NOT.contains(&words[*i].as_str())).count() % 2 == 1;
        from = *end;
        (*way, !refused)
    });
    let all: Vec<(Way, bool)> = ways.by_ref().collect();
    let (way, wanted) = *all
        .iter()
        .rev()
        .find(|(_, wanted)| *wanted)
        .or(all.last())?;
    // Only a name asks for nothing: "notifications".
    if words.len() == 1 {
        return None;
    }
    Some(Ask {
        setting: first.2.to_string(),
        to: way.to(wanted),
    })
}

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
    ("always show the dock", "dock hiding", To::Off),
    ("make the cursor stop blinking", "cursor blinking", To::Off),
    ("make the cursor blink", "cursor blinking", To::On),
    ("lock the screen by itself", "automatic screen lock", To::On),
    ("never lock the screen", "automatic screen lock", To::Off),
    ("never lock my screen", "automatic screen lock", To::Off),
    ("stop locking the screen", "automatic screen lock", To::Off),
    ("stop locking my screen", "automatic screen lock", To::Off),
    (
        "stop asking for my password when i come back",
        "automatic screen lock",
        To::Off,
    ),
    ("never sleep", "automatic sleep", To::Off),
    ("never go to sleep", "automatic sleep", To::Off),
    ("stop going to sleep", "automatic sleep", To::Off),
    ("stop falling asleep", "automatic sleep", To::Off),
    ("keep the computer awake", "automatic sleep", To::Off),
    ("keep my computer awake", "automatic sleep", To::Off),
    ("keep this computer awake", "automatic sleep", To::Off),
    ("stay awake", "automatic sleep", To::Off),
    (
        "rotate the screen when i turn it",
        "screen rotation",
        To::On,
    ),
    ("turn the screen when i tilt it", "screen rotation", To::On),
    (
        "make the screen turn when i tilt it",
        "screen rotation",
        To::On,
    ),
    ("stop rotating the screen", "screen rotation", To::Off),
    ("stop the screen from rotating", "screen rotation", To::Off),
    ("lock the screen rotation", "screen rotation", To::Off),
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
    let words = &with_the_dock(words)[..];
    let text = words.join(" ");
    let ask = |setting: &str, to: To| {
        Some(Ask {
            setting: setting.to_string(),
            to,
        })
    };
    if let Some(on) = empties_by_itself(words) {
        return ask(BY_ITSELF, if on { To::On } else { To::Off });
    }
    if let Some(corner) = clock_corner(words) {
        return ask("place of the clock", To::Exactly(corner));
    }
    if let Some((_, setting, to)) = SAYINGS.iter().find(|(saying, ..)| *saying == text) {
        return ask(setting, to.clone());
    }
    if STAY_ON.contains(&text.as_str()) {
        return ask("screen timeout", To::Exactly("0".into()));
    }
    if let Some(ask) = so_many_times(words) {
        return Some(ask);
    }
    if let Some(minutes) = screen_off_after(words) {
        return ask("screen timeout", To::Exactly(minutes.to_string()));
    }

    // The longest name wins: "pointer speed" is not about the "pointer". One
    // name can stand for two settings: the dock has a place and a size.
    let named = |s: &'static Setting| {
        let names = s.said.iter().filter(|name| find(words, name).is_some());
        names.max_by_key(|name| name.len()).map(|name| (s, *name))
    };
    let all: Vec<_> = SETTINGS.iter().filter_map(named).collect();
    let longest = all.iter().map(|(_, name)| name.len()).max();
    if let Some(ask) = value_named(words, longest.unwrap_or(0)) {
        return Some(ask);
    }
    let longest = longest?;
    all.into_iter()
        .filter(|(_, name)| name.len() == longest)
        .find_map(|(setting, name)| read_for(setting, name, words))
}

/// "Twice as big", "double the size of", "three times larger", "half as big":
/// how many times, and the same wish with only "bigger" or "smaller" in it.
fn so_many_times(words: &[String]) -> Option<Ask> {
    let word = |at: usize| words.get(at).map_or("", String::as_str);
    let is_size = |word: &str| MORE.contains(&word) || LESS.contains(&word);
    let count = |word: &str| match word {
        "two" => Some(2.0),
        "three" => Some(3.0),
        "four" => Some(4.0),
        word => word
            .parse::<f64>()
            .ok()
            .filter(|n| (0.1..=10.0).contains(n)),
    };
    let at = words.iter().position(|word| {
        [
            "twice", "double", "doubled", "triple", "half", "halve", "times",
        ]
        .contains(&word.as_str())
    })?;
    let (from, times) = match word(at) {
        "twice" | "double" | "doubled" => (at, 2.0),
        "triple" => (at, 3.0),
        "times" => (at.checked_sub(1)?, count(word(at - 1))?),
        _ => (at, 0.5),
    };
    // "As big as it is now", "larger", or only "the size of".
    let mut to = at + 1;
    while ["as", "the"].contains(&word(to)) {
        to += 1;
    }
    // "Twice as small" is half of it.
    let smaller = LESS.contains(&word(to)) && times > 1.0;
    if is_size(word(to)) {
        to += 1;
        let long = words[to..].join(" ");
        for tail in [
            "as it is now",
            "as now",
            "as before",
            "as it is",
            "than now",
        ] {
            if long.starts_with(tail) {
                to += tail.split(' ').count();
                break;
            }
        }
    }
    let times = if smaller { 1.0 / times } else { times };
    let way = if times > 1.0 { "bigger" } else { "smaller" };
    let rest = words[..from].iter().cloned().chain([way.to_string()]);
    let rest: Vec<String> = rest.chain(words[to..].iter().cloned()).collect();
    let ask = understand(&rest)?;
    if !matches!(ask.to, To::More | To::Less) {
        return None;
    }
    let to = To::Times(format!("{times:.2}"));
    let setting = SETTINGS.iter().find(|s| s.name == ask.setting)?;
    setting.kind.value(&to, "1").ok()?;
    Some(Ask { to, ..ask })
}

/// "Empty the trash automatically", "stop deleting my old trash by itself".
/// Any other number of days than Ubuntu's own is a matter for its page.
fn empties_by_itself(words: &[String]) -> Option<bool> {
    let has = |any: &[&str]| words.iter().any(|w| any.contains(&w.as_str()));
    let text = words.join(" ");
    let by_itself = has(&["automatically", "automatic", "auto"])
        || [
            "by itself",
            "on its own",
            "every month",
            "after 30 days",
            "after a month",
        ]
        .iter()
        .any(|way| text.contains(way));
    let other = words.iter().any(|w| w != "30" && w.parse::<u32>().is_ok());
    let gone = has(&[
        "empty", "emptying", "empties", "clean", "clear", "delete", "deleting", "remove", "purge",
    ]);
    let question = has(&["does", "do", "is", "will", "how", "why", "when", "did"])
        && !text.starts_with("do not");
    if !by_itself || !gone || other || question || !has(&["trash", "bin"]) || words.len() > 14 {
        return None;
    }
    Some(!has(&[
        "stop", "don't", "dont", "never", "not", "off", "disable",
    ]))
}

/// "The taskbar" and "the task bar" are the dock.
fn with_the_dock(words: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::with_capacity(words.len());
    for word in words {
        match word.as_str() {
            "taskbar" => all.push("dock".into()),
            "bar" if all.last().is_some_and(|last| last == "task") => {
                all.pop();
                all.push("dock".into());
            }
            _ => all.push(word.clone()),
        }
    }
    all
}

/// "Don't show the seconds": the other way around, for what is on or off.
pub fn forbidden(words: &[String]) -> Option<Ask> {
    if let Some(ask) = understand(words) {
        return Some(ask);
    }
    let rest = match words {
        [first, rest @ ..] if ["don't", "dont", "never"].contains(&first.as_str()) => rest,
        [first, second, rest @ ..] if first == "do" && second == "not" => rest,
        _ => return None,
    };
    let never: Vec<String> = std::iter::once("never".to_string())
        .chain(rest.iter().cloned())
        .collect();
    if let Some((_, setting, to)) = SAYINGS.iter().find(|(s, ..)| *s == never.join(" ")) {
        return Some(Ask {
            setting: setting.to_string(),
            to: to.clone(),
        });
    }
    let ask = understand(rest)?;
    let to = match ask.to {
        To::On => To::Off,
        To::Off => To::On,
        _ => return None,
    };
    Some(Ask { to, ..ask })
}

/// What someone wants a setting to be, when every other word makes sense.
fn read_for(setting: &Setting, name: &str, words: &[String]) -> Option<Ask> {
    let ask = |setting: &str, to: To| {
        Some(Ask {
            setting: setting.to_string(),
            to,
        })
    };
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
            Kind::Percent(..) | Kind::Sizes(_) | Kind::Steps(..) | Kind::Speed
                if MORE.contains(word) =>
            {
                Some(To::More)
            }
            Kind::Percent(..) | Kind::Sizes(_) | Kind::Steps(..) | Kind::Speed
                if LESS.contains(word) =>
            {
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

/// Whether a sentence has the name of something in the list in it.
pub fn mentioned(text: &str) -> bool {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && !"'-".contains(c))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let words = with_the_dock(&words);
    SETTINGS
        .iter()
        .flat_map(|s| s.said)
        .any(|name| find(&words, name).is_some())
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

/// Whether the setting that these words name is only on or off.
pub fn is_a_switch(words: &[String]) -> Option<bool> {
    let name = named(words)?;
    let setting = SETTINGS.iter().find(|s| s.name == name)?;
    Some(matches!(setting.kind, Kind::Switch(..)))
}

/// How a setting is now, in words, and the change people want most, as a
/// label and what to say for it.
pub fn now(
    name: &str,
    read: impl Fn(&Place) -> Option<String>,
) -> Option<(String, Option<(String, String)>)> {
    let setting = SETTINGS.iter().find(|s| s.name == name)?;
    let value = setting.places.iter().find_map(|(schema, key)| {
        read(&Place::Setting {
            schema: schema.to_string(),
            key: key.to_string(),
        })
    })?;
    let words = setting.kind.in_words(&value);
    let called = setting.said[0];
    let change = match &setting.kind {
        Kind::Switch(..) if words == "on" => Some((
            t!("preferences.turn_it_off").to_string(),
            format!("turn {called} off"),
        )),
        Kind::Switch(..) => Some((
            t!("preferences.turn_it_on").to_string(),
            format!("turn {called} on"),
        )),
        Kind::Percent(..) | Kind::Sizes(_) | Kind::Steps(..) => {
            Some(("Bigger".to_string(), format!("make the {called} bigger")))
        }
        Kind::Speed => Some(("Faster".to_string(), format!("make the {called} faster"))),
        Kind::Choice(_) | Kind::Minutes => None,
    };
    let mut says = match &setting.kind {
        Kind::Switch(..) => t!("preferences.is", name = name, words = words),
        _ => format!("the {name} is {words}."),
    };
    let first = says.remove(0).to_uppercase().to_string();
    says.insert_str(0, &first);
    Some((says, change))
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

/// How to ask for this change, when that would be understood.
pub fn in_words(ask: &Ask) -> Option<String> {
    let setting = SETTINGS.iter().find(|s| s.name == ask.setting)?;
    let way = |said: &&str| {
        Some(match (&ask.to, &setting.kind) {
            (To::On, _) => format!("turn {said} on"),
            (To::Off, _) => format!("turn {said} off"),
            (To::More, Kind::Speed) => format!("make the {said} faster"),
            (To::Less, Kind::Speed) => format!("make the {said} slower"),
            (To::More, _) => format!("make the {said} bigger"),
            (To::Less, _) => format!("make the {said} smaller"),
            (To::Exactly(to), Kind::Minutes) => format!("set {said} to {to} minutes"),
            (To::Exactly(to), Kind::Percent(..)) => format!("set {said} to {to}%"),
            (To::Exactly(to), _) => format!("set {said} to {to}"),
            (To::Flip | To::Usual | To::Times(_), _) => return None,
        })
    };
    let understood = |way: &String| {
        let words: Vec<String> = way.split(' ').map(str::to_string).collect();
        understand(&words).as_ref() == Some(ask)
    };
    setting.said.iter().filter_map(way).find(understood)
}

/// What a setting is called in the middle of a sentence.
pub fn called(ask: &Ask) -> Option<String> {
    let setting = SETTINGS.iter().find(|s| s.name == ask.setting)?;
    setting.said.first().map(|said| format!("the {said}"))
}

/// The setting that these words speak of, somewhere among them. The longest
/// name wins: "text size" is more than "text".
pub fn asked_about(words: &[String]) -> Option<&'static str> {
    let names = SETTINGS.iter().flat_map(|s| {
        s.said
            .iter()
            .chain([&s.name])
            .map(move |said| (said, s.name))
    });
    names
        .filter(|(said, _)| find(words, said).is_some())
        .max_by_key(|(said, _)| said.len())
        .map(|(_, name)| name)
}

/// Where the setting with this name lives. The first place, when it has more.
pub fn place_of(name: &str) -> Option<(&'static str, &'static str)> {
    let setting = SETTINGS.iter().find(|s| s.name == name)?;
    setting.places.first().copied()
}

/// "125%" for "1.25", when it is a setting of the list.
pub fn value_in_words(name: &str, value: &str) -> Option<String> {
    let setting = SETTINGS.iter().find(|s| s.name == name)?;
    Some(setting.kind.in_words(value))
}

/// What people call the setting in this place.
pub fn name_of(schema: &str, key: &str) -> Option<&'static str> {
    SETTINGS
        .iter()
        .find(|s| s.places.contains(&(schema, key)))
        .map(|s| s.name)
}

/// The names a model may use.
pub fn names() -> String {
    let names: Vec<&str> = SETTINGS.iter().map(|s| s.name).collect();
    names.join(", ")
}

/// Everything that people call this setting, by its own name or by what a
/// change to it is listed under.
pub fn names_of(name: &str) -> Vec<String> {
    let name = name.trim_start_matches("the ");
    let Some(setting) = SETTINGS.iter().find(|s| s.name == name) else {
        return Vec::new();
    };
    let values = VALUES.iter().filter(|(_, of, _)| *of == setting.name);
    let own = setting.said.iter().map(|s| s.to_string());
    own.chain(values.map(|(name, ..)| name.to_string()))
        .collect()
}

/// Each way each setting can be, as a request that is understood, with the
/// names that people have for it.
pub fn every_way() -> Vec<(String, Vec<String>)> {
    let mut all = Vec::new();
    for setting in SETTINGS {
        let ways = match &setting.kind {
            Kind::Switch(..) => vec![To::On, To::Off],
            Kind::Choice(choices) => choices
                .iter()
                .map(|(say, _)| To::Exactly(say.to_string()))
                .collect(),
            Kind::Percent(..) | Kind::Sizes(_) | Kind::Steps(..) | Kind::Speed => {
                vec![To::More, To::Less]
            }
            Kind::Minutes => Vec::new(),
        };
        for to in ways {
            let ask = Ask {
                setting: setting.name.to_string(),
                to,
            };
            let Some(request) = in_words(&ask) else {
                continue;
            };
            let named = VALUES
                .iter()
                .filter(|(_, of, way)| *of == setting.name && way.to(true) == ask.to);
            let names = named.map(|(name, ..)| name.to_string());
            let mut words: Vec<String> = setting.said.iter().map(|s| s.to_string()).collect();
            words.extend(names);
            words.push(request.clone());
            all.push((request, words));
        }
    }
    all
}

/// What can be changed by asking: a name, and how to say it.
pub fn all() -> Vec<(&'static str, String)> {
    let mut all: Vec<(&'static str, String)> = SETTINGS
        .iter()
        .map(|setting| {
            let said = setting.said[0];
            let example = match &setting.kind {
                Kind::Switch(..) => format!("turn {said} on"),
                Kind::Choice(choices) => format!("set {said} to {}", choices[0].0),
                Kind::Percent(..) | Kind::Sizes(_) | Kind::Steps(..) => {
                    format!("make the {said} bigger")
                }
                Kind::Speed => format!("make the {said} faster"),
                Kind::Minutes => format!("set {said} to 10 minutes"),
            };
            (setting.name, example)
        })
        .collect();
    all.push((SHADE, "make everything dark".into()));
    all.push(("screen size", "i want the screen bigger".into()));
    all.sort();
    all
}

/// "put the clock in the bottom left corner"
fn clock_corner(words: &[String]) -> Option<String> {
    let has = |word: &str| words.iter().any(|w| w == word);
    let one = |a: &'static str, b: &'static str| match (has(a), has(b)) {
        (true, false) => Some(a),
        (false, true) => Some(b),
        _ => None,
    };
    let known = ["corner", "top", "bottom", "left", "right"];
    let fits = words
        .iter()
        .all(|w| known.contains(&w.as_str()) || w == "clock" || FILLER.contains(&w.as_str()));
    (has("clock") && fits)
        .then(|| {
            Some(format!(
                "{}-{}",
                one("top", "bottom")?,
                one("left", "right")?
            ))
        })
        .flatten()
}

/// "turn off the screen after 10 minutes", in minutes.
fn screen_off_after(words: &[String]) -> Option<u32> {
    let text = words.join(" ");
    // Ubuntu locks when the screen goes off, so these are one wish.
    let ways = [" off", "timeout", "lock", "sleep", "blank"];
    if !text.contains("screen") || !ways.iter().any(|way| text.contains(way)) {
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

/// Minutes the way people say them: "2 hours", "an hour and a half".
pub fn how_long(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, 1) => "1 minute".into(),
        (0, minutes) => t!("preferences.minutes", minutes = minutes),
        (1, 0) => "an hour".into(),
        (1, 30) => "an hour and a half".into(),
        (hours, 0) => t!("preferences.hours", hours = hours),
        (hours, 30) => t!("preferences.and_a_half_hours", hours = hours),
        (1, minutes) => format!("an hour and {minutes} minutes"),
        (hours, minutes) => t!(
            "preferences.hours_and_minutes",
            hours = hours,
            minutes = minutes
        ),
    }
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
                    To::Times(times) => match times.parse::<f64>() {
                        Ok(times) => number() * times,
                        Err(_) => return no(),
                    },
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
                    To::More => sizes
                        .iter()
                        .filter(|s| **s > now)
                        .min()
                        .or(sizes.iter().max()),
                    To::Less => sizes
                        .iter()
                        .filter(|s| **s < now)
                        .max()
                        .or(sizes.iter().min()),
                    To::Usual => sizes.first(),
                    To::Times(times) => match times.parse::<f64>() {
                        Ok(times) => {
                            let wanted = f64::from(now) * times;
                            let far = |s: &&u32| (f64::from(**s) - wanted).abs() as u32;
                            sizes.iter().min_by_key(far)
                        }
                        Err(_) => return no(),
                    },
                    _ => return no(),
                };
                size.copied().unwrap_or(24).to_string()
            }
            (Kind::Steps(steps, usual), to) => {
                let now = steps.iter().position(|(_, value)| *value == now);
                let now = now.unwrap_or(steps.len() / 2);
                match to {
                    To::More => steps[(now + 1).min(steps.len() - 1)].1.to_string(),
                    To::Less => steps[now.saturating_sub(1)].1.to_string(),
                    To::Usual => usual.to_string(),
                    To::Exactly(word) => match steps.iter().find(|(say, _)| say == word) {
                        Some((_, value)) => value.to_string(),
                        None => return no(),
                    },
                    _ => return no(),
                }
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
            Kind::Choice(choices) | Kind::Steps(choices, _) => choices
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
                Ok(seconds) => how_long(seconds / 60),
                Err(_) => value.to_string(),
            },
        }
    }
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
    /// Set one value, unless it already is.
    fn set(&self, what: &str, place: Place, after: String, done: &mut Outcome) {
        let Some(before) = self.read(&place) else {
            return;
        };
        if before.as_deref() == Some(after.as_str()) {
            return;
        }
        // Some take a value and leave everything as it was.
        let took = |()| match self.read(&place) {
            Some(now) if now == before => Err("it stays as it was".to_string()),
            _ => Ok(()),
        };
        match self.write(&place, Some(&after)).and_then(took) {
            Ok(()) => done.set.push(Set {
                what: what.to_string(),
                place,
                before,
                after,
            }),
            Err(why) => done.failed.push(format!("{what}: {why}")),
        }
    }

    /// Give each place the value beside it.
    pub fn set_all(&self, all: &[(String, Place, String)]) -> Outcome {
        let mut done = Outcome::default();
        for (what, place, after) in all {
            if self.read(place).is_none() {
                let why = t!("back_then.is_not_there");
                done.failed.push([what, why].join(": "));
                continue;
            }
            self.set(what, place.clone(), after.clone(), &mut done);
        }
        done
    }

    /// Change one setting from the list.
    pub fn change(&self, ask: &Ask) -> Result<Outcome, String> {
        let setting = SETTINGS
            .iter()
            .find(|s| s.name == ask.setting)
            .ok_or(t!("preferences.i_dont_know_that_setting"))?;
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
            let after = setting.kind.value(&ask.to, &before).map_err(|why| {
                t!(
                    "preferences.i_cant_set_the_to_that",
                    name = setting.name,
                    why = why
                )
            })?;
            self.set(setting.name, place, after.clone(), &mut done);
            now = Some(after);
        }
        let Some(now) = now else {
            return Err(t!(
                "preferences.i_cant_find_a_setting_on",
                name = setting.name
            ));
        };
        if done.set.is_empty() {
            if !done.failed.is_empty() {
                return Err(t!("preferences.the_didnt_change", name = setting.name));
            }
            done.says = if setting.name == "what the time opens" {
                t!("preferences.the_time_opens_that_already").into()
            } else {
                t!(
                    "preferences.the_is_already",
                    name = setting.name,
                    now = setting.kind.in_words(&now)
                )
            };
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
            return Err(t!("preferences.i_cant_find_a_dark_setting").to_string());
        };
        let was_dark = now == "'prefer-dark'";
        if was_dark != dark {
            let value = if dark { "'prefer-dark'" } else { "'default'" };
            self.set("the desktop", scheme, value.to_string(), &mut done);
            if !done.failed.is_empty() {
                return Err(t!("preferences.the_didnt_change", name = SHADE));
            }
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
            t!("preferences.its_already", shade = shade)
        } else if was_dark == dark {
            t!("preferences.the_desktop_was_already", shade = shade)
        } else {
            t!("preferences.done_its", shade = shade)
        };
        for names in [&mut told, &mut follow, &mut own] {
            // Two programs may have the same name.
            let mut seen = Vec::new();
            names.retain(|name| {
                let new = !seen.contains(name);
                seen.push(name.clone());
                new
            });
        }
        if !told.is_empty() {
            says += &t!(
                "preferences.now_the_system_too",
                told = list(&told),
                count = told.len()
            );
        }
        if !own.is_empty() {
            says += &t!(
                "preferences.so_that_one_is_in",
                own = list(&own),
                count = own.len()
            );
        }
        if !follow.is_empty() {
            says += &t!(
                "preferences.along_unless_you_told_otherwise",
                follow = list(&follow),
                count = follow.len()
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
}

fn say(setting: &Setting, value: &str) -> String {
    let value = setting.kind.in_words(value);
    match (setting.name, value.as_str()) {
        ("do not disturb", "on") => t!("preferences.ill_keep_notifications_quiet").into(),
        ("do not disturb", _) => t!("preferences.notifications_are_back").into(),
        ("dock hiding", "on") => t!("preferences.the_dock_hides_now_push_the").into(),
        ("dock hiding", _) => t!("preferences.the_dock_stays_in_sight_now").into(),
        ("app icon size", "96") => t!("preferences.the_app_icons_are_usual").into(),
        ("app icon size", size) => match size.parse::<u32>().unwrap_or(96) < 96 {
            true => t!("preferences.more_apps_on_a_page").into(),
            false => t!("preferences.fewer_apps_on_a_page").into(),
        },
        ("scroll direction", _) => t!("preferences.scrolling_goes_the_other_way_now").into(),
        ("screen timeout", "never") => t!("preferences.the_screen_stays_on_now").into(),
        ("screen timeout", time) => {
            t!("preferences.the_screen_turns_off_after_now", time = time)
        }
        ("clock", _) if value.starts_with("24") => {
            t!("preferences.the_clock_counts_to_24_now").into()
        }
        ("clock", _) => t!("preferences.the_clock_counts_to_12_now").into(),
        ("place of the clock", corner) => {
            t!(
                "preferences.the_clock_is_in_the_corner",
                replace = corner.replace('-', " ")
            )
        }
        ("dock", side) => t!("preferences.the_dock_is_at_the_now", side = side),
        ("what the time opens", what) if what.contains("calendar") => {
            t!("preferences.the_time_opens_the_calendar").into()
        }
        ("what the time opens", _) => t!("preferences.the_time_opens_my_settings").into(),
        ("double click on the time", "on") => t!("preferences.two_clicks_open_the_other").into(),
        ("double click on the time", _) => t!("preferences.two_clicks_are_one_again").into(),
        ("window buttons", side) => t!("preferences.the_window_buttons_are_on_the", side = side),
        ("automatic sleep", "off") => t!("preferences.the_computer_stays_awake_now_also").into(),
        ("automatic sleep", _) => t!("preferences.the_computer_goes_to_sleep_by").into(),
        ("automatic screen lock", "off") => {
            t!("preferences.the_screen_doesnt_lock_by_itself").into()
        }
        ("automatic screen lock", _) => t!("preferences.the_screen_locks_by_itself_again").into(),
        ("power button", "nothing") => t!("preferences.the_power_button_does_nothing_now").into(),
        ("power button", "ask") => t!("preferences.the_power_button_asks_what_to").into(),
        ("power button", "hibernate") => {
            t!("preferences.the_power_button_hibernates_the_computer").into()
        }
        ("power button", _) => t!("preferences.the_power_button_puts_the_computer").into(),
        ("screen rotation", "on") => t!("preferences.the_screen_turns_along_when_you").into(),
        ("screen rotation", _) => t!("preferences.the_screen_stays_the_way_it").into(),
        ("mouse acceleration", "off") => t!("preferences.the_mouse_moves_the_same_distance").into(),
        (
            name @ ("animations"
            | "event sounds"
            | "seconds on the clock"
            | "location services"
            | "sticky keys"
            | "slow keys"
            | "bounce keys"
            | "mouse keys"
            | "drives in the dock"
            | "notifications on the lock screen"),
            value,
        ) => {
            t!("preferences.are_now", name = capital(name), value = value)
        }
        (name, value) => t!("preferences.the_is_now", name = name, value = value),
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
        [rest @ .., last] if names.len() <= 4 => {
            t!("preferences.and", rest = rest.join(", "), last = last)
        }
        _ => t!(
            "preferences.and_more",
            names = names[..3].join(", "),
            count = names.len() - 3
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Option<(String, To)> {
        let words: Vec<String> = text.split(' ').map(str::to_string).collect();
        understand(&words).map(|ask| (ask.setting, ask.to))
    }

    #[test]
    fn twice_as_big_is_twice_as_big() {
        let twice = To::Times("2.00".into());
        let half = To::Times("0.50".into());
        let text = Kind::Percent(0.75, 2.0, 0.25, 1.0);
        assert_eq!(text.value(&twice, "1.0").unwrap(), "2.0");
        assert_eq!(text.value(&twice, "1.5").unwrap(), "2.0");
        assert_eq!(text.value(&half, "2.0").unwrap(), "1.0");
        let sizes = Kind::Sizes(&[24, 32, 48, 64, 96]);
        assert_eq!(sizes.value(&twice, "24").unwrap(), "48");
        assert_eq!(sizes.value(&half, "96").unwrap(), "48");
        // Half an hour is no half of anything here.
        assert_eq!(said("turn off the screen after half an hour"), None);
        assert_eq!(said("lock the screen after an hour and a half"), None);
        assert_eq!(said("double click"), None);
        assert_eq!(said("make it twice as nice"), None);
    }

    #[test]
    fn plain_words_name_a_setting() {
        let exactly = |v: &str| To::Exactly(v.to_string());
        let times = |v: &str| To::Times(v.to_string());
        for (text, setting, to) in [
            ("make the text bigger", "text size", To::More),
            ("make the letters a bit smaller", "text size", To::Less),
            ("set the text size to 150%", "text size", exactly("150")),
            ("the text is too small", "text size", To::More),
            ("make the letters twice as big", "text size", times("2.00")),
            ("double the text size", "text size", times("2.00")),
            (
                "make the text two times larger than now",
                "text size",
                times("2.00"),
            ),
            ("make the font half as big", "text size", times("0.50")),
            ("make the text twice as small", "text size", times("0.50")),
            ("halve the size of the letters", "text size", times("0.50")),
            (
                "make the mouse pointer three times as big as it is now",
                "pointer size",
                times("3.00"),
            ),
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
            ("auto-hide the dock", "dock hiding", To::On),
            (
                "put the clock in the bottom left corner",
                "place of the clock",
                exactly("bottom-left"),
            ),
            ("show the top bar", "top bar", To::On),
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

    /// The page in docs is made from the list above, so it can't be wrong.
    /// After a change: TALKOS_WRITE_DOCS=1 cargo test -p talkos-core settings_page
    #[test]
    fn the_settings_page_in_docs_is_up_to_date() {
        let mut page = String::from(
            "# Settings you can change by asking\n\nMade from the code by a test. TalkOS changes \
             these by itself, and \"undo\" puts them back. For everything else it opens the right \
             page of Ubuntu's own Settings: \"change my time zone\", \"add a printer\".\n\n\
             | Setting | For example |\n| --- | --- |\n",
        );
        for (name, example) in all() {
            page.push_str(&format!("| {name} | {example} |\n"));
        }
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/SETTINGS.md");
        if std::env::var_os("TALKOS_WRITE_DOCS").is_some() {
            std::fs::write(&file, &page).unwrap();
        }
        assert_eq!(std::fs::read_to_string(file).unwrap(), page);
    }

    #[test]
    fn a_change_can_be_put_in_words() {
        let words = |setting: &str, to: To| {
            in_words(&Ask {
                setting: setting.into(),
                to,
            })
        };
        let said = words("text size", To::Less).unwrap();
        assert_eq!(said, "make the text size smaller");
        assert!(words("night light", To::Off).is_some());
        let without: Vec<&str> = SETTINGS
            .iter()
            .filter(|s| matches!(s.kind, Kind::Switch(..)) && words(s.name, To::On).is_none())
            .map(|s| s.name)
            .collect();
        assert!(without.is_empty(), "{without:?}");
    }

    #[test]
    fn every_example_is_understood() {
        for (name, example) in all() {
            if name == SHADE || name == "screen size" {
                continue;
            }
            let words: Vec<String> = example.split_whitespace().map(String::from).collect();
            let ask = understand(&words).unwrap_or_else(|| panic!("{example}"));
            assert_eq!(ask.setting, name, "{example}");
        }
    }
}
