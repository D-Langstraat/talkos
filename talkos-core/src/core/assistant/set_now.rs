//! "What's my wallpaper?", "is night light on?", or only "volume": how
//! something is set right now, read from the system at that moment.
//!
//! Nothing here is remembered or guessed. When the system doesn't say, neither
//! does TalkOS.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::preferences;
use crate::core::paths;
use crate::core::undo::Place;
use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Thing {
    /// A name from the list of settings.
    Setting(String),
    Volume,
    Brightness,
    Background,
    ScreenLock,
    DarkOrLight,
    Bluetooth,
}

/// What people say besides the name of the thing.
const AROUND: &[&str] = &[
    "the",
    "my",
    "current",
    "currently",
    "now",
    "right",
    "is",
    "it",
    "setting",
    "settings",
    "set",
    "to",
    "at",
    "on",
    "off",
    "level",
    "what's",
    "whats",
    "what",
    "which",
    "how",
    "show",
    "me",
    "tell",
    "check",
    "please",
    "in",
    "use",
    "using",
    "i",
    "am",
    "enabled",
    "turned",
    "ubuntu",
    "value",
    "status",
    "of",
    "do",
    "have",
    "at?",
    "paco",
    "hey",
    "and",
    "or",
    "long",
    "until",
    "till",
    "before",
    "after",
    "does",
    "high",
    "loud",
    "bright",
    "big",
];

pub(super) fn understand(text: &str) -> Option<Thing> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || ",.?!".contains(c))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 10 {
        return None;
    }
    let said = words.join(" ");
    let asks = [
        "what", "what's", "whats", "which", "is", "how", "check", "am", "tell",
    ]
    .contains(&words[0]);
    // "Turn it on", "what is dark mode" and "show the dock" are other wishes.
    let about = |names: &[&str]| {
        names.iter().any(|name| {
            let rest = match format!(" {said} ").split_once(&format!(" {name} ")) {
                Some((head, tail)) => format!("{head} {tail}"),
                None => return false,
            };
            let rest: Vec<&str> = rest.split_whitespace().collect();
            rest.iter().all(|w| AROUND.contains(w)) && (asks || rest.is_empty())
        })
    };
    if [
        "how loud is it",
        "how loud is my computer",
        "is the sound on",
        "is my sound on",
        "is it muted",
        "am i muted",
    ]
    .contains(&said.as_str())
        || about(&["volume", "sound volume", "the sound level"])
    {
        return Some(Thing::Volume);
    }
    if ["how bright is my screen", "how bright is the screen"].contains(&said.as_str())
        || about(&["brightness", "screen brightness"])
    {
        return Some(Thing::Brightness);
    }
    let picture = [
        "wallpaper",
        "background",
        "desktop background",
        "background picture",
        "desktop picture",
        "wallpaper picture",
        "background color",
    ];
    if about(&picture) || said.starts_with("what picture is my") && said.contains("background") {
        return Some(Thing::Background);
    }
    if about(&[
        "screen lock",
        "lock screen timeout",
        "screen lock time",
        "screen lock timeout",
        "lock timeout",
        "auto lock",
        "automatic screen lock",
        "screen timeout",
    ]) || low.starts_with("when does") && low.contains("screen") && low.contains("lock")
        || low.starts_with("how long") && low.contains("screen lock")
        || low.starts_with("how long") && low.contains("screen") && low.contains("off")
    {
        return Some(Thing::ScreenLock);
    }
    if asks && !said.starts_with("what is") && !said.starts_with("what's") {
        if about(&["dark mode", "light mode", "dark theme", "dark style"]) {
            return Some(Thing::DarkOrLight);
        }
        if about(&["bluetooth"]) && said.starts_with("is") {
            return Some(Thing::Bluetooth);
        }
    }
    // A switch by its name alone turns it on, so that needs a question.
    let words: Vec<String> = words
        .iter()
        .copied()
        .skip_while(|w| AROUND.contains(w))
        .map(str::to_string)
        .collect();
    let mut name = words;
    while name.last().is_some_and(|w| AROUND.contains(&w.as_str())) {
        name.pop();
    }
    let bare = name.join(" ") == said || said == format!("my {}", name.join(" "));
    let switch = preferences::is_a_switch(&name)?;
    let fits = match switch {
        true => ["is ", "are ", "check "]
            .iter()
            .any(|s| said.starts_with(s)),
        false => asks || bare,
    };
    fits.then(|| preferences::named(&name).map(Thing::Setting))?
}

impl Assistant {
    pub(super) fn how_it_is(&self, thing: &Thing) -> Reply {
        let get = |schema: &str, key: &str| {
            let read = self.look_up(&format!("gsettings get {schema} {key}"));
            let value = read.stdout.trim().trim_matches('\'').to_string();
            (read.success() && !value.is_empty()).then_some(value)
        };
        let page = |reply: Reply, name: &str| {
            reply.choice(
                t!("set_now.open_its_settings"),
                format!("open {name} settings"),
            )
        };
        match thing {
            Thing::Volume => {
                let read = self.look_up("wpctl get-volume @DEFAULT_AUDIO_SINK@");
                let share = read
                    .stdout
                    .split_whitespace()
                    .find_map(|word| word.parse::<f64>().ok());
                let Some(share) = share.filter(|_| read.success()) else {
                    return Reply::sorry(t!("set_now.i_cant_find_any_speakers_on"));
                };
                let percent = (share * 100.0).round();
                match read.stdout.contains("MUTED") {
                    true => Reply::say(t!("set_now.the_sound_is_off_it_would", percent = percent))
                        .choice(t!("set_now.turn_it_on"), "unmute"),
                    false => Reply::say(t!("set_now.the_volume_is_at", percent = percent))
                        .choice_if(percent < 100.0, t!("set_now.louder"), "louder")
                        .choice_if(percent > 0.0, t!("set_now.quieter"), "quieter")
                        .choice_if(percent > 0.0, t!("set_now.sound_off"), "mute"),
                }
            }
            Thing::Brightness => {
                let read = self.look_up(
                    "gdbus call --session --dest org.gnome.SettingsDaemon.Power --object-path \
                     /org/gnome/SettingsDaemon/Power --method \
                     org.freedesktop.DBus.Properties.Get \
                     org.gnome.SettingsDaemon.Power.Screen Brightness",
                );
                let digits: String = read
                    .stdout
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '-')
                    .collect();
                match digits.parse::<i32>() {
                    Ok(percent) if read.success() && percent >= 0 => {
                        Reply::say(t!("set_now.the_screen_is_at_brightness", percent = percent))
                            .choice_if(
                                percent < 100,
                                t!("set_now.brighter"),
                                "make the screen brighter",
                            )
                            .choice_if(percent > 0, t!("set_now.dimmer"), "dim the screen")
                    }
                    _ => Reply::sorry(t!("set_now.this_screen_doesnt_tell_me_how")),
                }
            }
            Thing::Background => {
                const SCHEMA: &str = "org.gnome.desktop.background";
                let plain = get(SCHEMA, "picture-options").as_deref() == Some("none");
                let dark = get("org.gnome.desktop.interface", "color-scheme")
                    .is_some_and(|scheme| scheme == "prefer-dark");
                let key = if dark {
                    "picture-uri-dark"
                } else {
                    "picture-uri"
                };
                let reply = if plain {
                    match get(SCHEMA, "primary-color") {
                        Some(color) => Reply::say(match super::everyday::name_of_color(&color) {
                            Some(name) => t!("set_now.your_background_is_plain", name = name),
                            None => t!("set_now.your_background_is_one_plain_color", color = color),
                        }),
                        None => {
                            return Reply::sorry(t!("set_now.i_cant_read_your_background_here"))
                        }
                    }
                } else {
                    match get(SCHEMA, key) {
                        Some(uri) => {
                            let file = from_address(uri.trim_start_matches("file://"));
                            let shown = paths::friendly(std::path::Path::new(&file));
                            Reply::say(t!("set_now.your_background_is_the_picture", shown = shown))
                        }
                        None => {
                            return Reply::sorry(t!("set_now.i_cant_read_your_background_here"))
                        }
                    }
                };
                page(reply, "background")
            }
            Thing::ScreenLock => {
                let seconds = |value: Option<String>| {
                    value.and_then(|v| v.trim_start_matches("uint32 ").parse::<u32>().ok())
                };
                let Some(idle) = seconds(get("org.gnome.desktop.session", "idle-delay")) else {
                    return Reply::sorry(t!("set_now.i_cant_read_the_screen_lock"));
                };
                const LOCK: &str = "org.gnome.desktop.screensaver";
                let locks = get(LOCK, "lock-enabled").as_deref() == Some("true");
                let wait = seconds(get(LOCK, "lock-delay")).unwrap_or(0);
                let after = preferences::how_long(idle / 60);
                let text = match (idle, locks, wait / 60) {
                    (0, _, _) => t!("set_now.the_screen_stays_on_so_it").to_string(),
                    (_, false, _) => {
                        t!("set_now.the_screen_goes_off_after_without", after = after)
                    }
                    (_, true, 0) => {
                        t!("set_now.the_screen_goes_off_after_without_2", after = after)
                    }
                    (_, true, wait) => t!(
                        "set_now.the_screen_goes_off_after_without_3",
                        after = after,
                        wait = preferences::how_long(wait)
                    ),
                };
                let reply = Reply::say(text);
                match idle {
                    0 => reply.choice(
                        t!("set_now.after_10_minutes"),
                        "set the screen lock to 10 minutes",
                    ),
                    _ => reply
                        .choice(t!("set_now.2_hours"), "set the screen lock to 2 hours")
                        .choice(t!("set_now.never"), "keep the screen on"),
                }
            }
            Thing::DarkOrLight => match get("org.gnome.desktop.interface", "color-scheme") {
                Some(scheme) if scheme == "prefer-dark" => {
                    Reply::say(t!("set_now.everything_is_dark_now"))
                        .choice(t!("set_now.light"), "make everything light")
                }
                Some(_) => Reply::say(t!("set_now.everything_is_light_now"))
                    .choice(t!("set_now.dark"), "make everything dark"),
                None => Reply::sorry(t!("set_now.i_cant_read_that_setting_here")),
            },
            Thing::Bluetooth => {
                let read = self.look_up("bluetoothctl show");
                match (read.success(), read.stdout.contains("Powered: yes")) {
                    (true, true) => Reply::say(t!("set_now.bluetooth_is_on"))
                        .choice(t!("set_now.turn_it_off"), "turn off bluetooth"),
                    (true, false) => Reply::say(t!("set_now.bluetooth_is_off"))
                        .choice(t!("set_now.turn_it_on"), "turn on bluetooth"),
                    _ => Reply::sorry(t!("set_now.i_cant_find_bluetooth_on_this")),
                }
            }
            Thing::Setting(name) => {
                let read = |place: &Place| self.hand().read(place).flatten();
                match preferences::now(name, read) {
                    Some((says, other)) => {
                        let reply = Reply::say(says);
                        match other {
                            Some((label, say)) => reply.choice(label, say),
                            None => reply,
                        }
                    }
                    None => Reply::sorry(t!("set_now.i_cant_find_a_setting_on", name = name)),
                }
            }
        }
    }
}

/// The path in an address, with its spaces back.
fn from_address(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_or_a_question_asks_how_it_is() {
        let setting = |name: &str| Some(Thing::Setting(name.into()));
        for (said, thing) in [
            ("volume", Some(Thing::Volume)),
            ("what's my volume at?", Some(Thing::Volume)),
            ("how loud is it", Some(Thing::Volume)),
            ("wallpaper", Some(Thing::Background)),
            ("which wallpaper is set?", Some(Thing::Background)),
            ("what is my background", Some(Thing::Background)),
            ("screen lock", Some(Thing::ScreenLock)),
            ("when does my screen lock?", Some(Thing::ScreenLock)),
            ("brightness", Some(Thing::Brightness)),
            ("is dark mode on?", Some(Thing::DarkOrLight)),
            ("is bluetooth on", Some(Thing::Bluetooth)),
            ("text size", setting("text size")),
            ("what's my text size", setting("text size")),
            ("is night light on?", setting("night light")),
            // These want something else.
            ("night light", None),
            ("what is dark mode", None),
            ("change my wallpaper", None),
            ("turn up the volume", None),
            ("open sound settings", None),
            ("show the dock", None),
            ("what is a wallpaper engine", None),
            ("the volume of a cone", None),
            ("show me my pictures", None),
        ] {
            assert_eq!(understand(said), thing, "{said}");
        }
    }

    #[test]
    fn addresses_turn_into_paths() {
        assert_eq!(from_address("/home/me/My%20cat.png"), "/home/me/My cat.png");
        assert_eq!(from_address("/a/100%.png"), "/a/100%.png");
    }
}
