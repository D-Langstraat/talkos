// ============================================================================
// File: talkos-core/src/core/desktop/gnome.rs
// Module: GNOME (desktop adapter)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns requests into command lines for GNOME, as shipped with Ubuntu LTS.
// It is the adapter behind the Desktop trait in desktop/mod.rs.
//
//   - It only returns text. Running the commands is up to the caller.
//   - What isn't special to GNOME, like volume or Wi-Fi, is handed on to the
//     adapter for plain Linux.
//   - Settings are changed with gsettings, and running parts of GNOME are
//     asked with gdbus.
// ============================================================================

use super::{begun, Desktop, Level, Plain, PowerAction, SystemAction};
use crate::core::exec::plan::quote;

/// The adapter for GNOME. It holds no data.
pub struct Gnome;

/// Our entry in GNOME's list of custom shortcuts.
const SHORTCUT: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/talkos/";
/// The group of GNOME's settings that holds the list of custom shortcuts.
const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";

/// Settings pages, as (what people say, GNOME's name).
pub const PAGES: &[(&str, &str)] = &[
    ("wifi", "wifi"),
    ("wi-fi", "wifi"),
    ("internet", "wifi"),
    ("network", "network"),
    ("vpn", "network"),
    ("bluetooth", "bluetooth"),
    ("display", "display"),
    ("displays", "display"),
    ("screen", "display"),
    ("monitor", "display"),
    ("resolution", "display"),
    ("sound", "sound"),
    ("audio", "sound"),
    ("microphone", "sound"),
    ("power", "power"),
    ("battery", "power"),
    ("multitasking", "multitasking"),
    ("appearance", "ubuntu"),
    ("theme", "ubuntu"),
    ("background", "background"),
    ("wallpaper", "background"),
    ("notifications", "notifications"),
    ("search", "search"),
    ("online accounts", "online-accounts"),
    ("accounts", "online-accounts"),
    ("sharing", "sharing"),
    ("mouse", "mouse"),
    ("touchpad", "mouse"),
    ("keyboard", "keyboard"),
    ("shortcuts", "keyboard"),
    ("printers", "printers"),
    ("printer", "printers"),
    ("accessibility", "universal-access"),
    ("privacy", "privacy"),
    ("security", "privacy"),
    ("users", "system"),
    ("language", "system"),
    ("about", "system"),
    ("system", "system"),
];

/// Returns GNOME's name for the settings page that people call by a word like
/// "wifi", or None if there is none.
pub fn settings_page(words: &str) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|(said, _)| *said == words)
        .map(|(_, page)| *page)
}

/// Returns the command that sets one of GNOME's settings. The value is quoted
/// for the shell.
fn set(schema: &str, key: &str, value: &str) -> String {
    format!("gsettings set {schema} {key} {}", quote(value))
}

// ============================================================================
// Public API
// ============================================================================

impl Gnome {
    /// Returns the commands that take our shortcut away again and leave the
    /// user's own in place.
    pub fn remove_hotkey_commands(&self) -> Vec<String> {
        vec![
            format!(
                // The entry can stand after another, before another or alone.
                // The three parts for sed are for these three cases, so no
                // comma is left over.
                "list=$(gsettings get {MEDIA_KEYS} custom-keybindings); \
                 list=$(printf %s \"$list\" | sed \"s|, '{SHORTCUT}'||; s|'{SHORTCUT}', ||; s|'{SHORTCUT}'||\"); \
                 gsettings set {MEDIA_KEYS} custom-keybindings \"$list\""
            ),
            format!("gsettings reset-recursively {MEDIA_KEYS}.custom-keybinding:{SHORTCUT}"),
        ]
    }
}

// ============================================================================
// Integration Points: The Desktop Trait
// ============================================================================

impl Desktop for Gnome {
    /// Returns the name of this desktop for people.
    fn name(&self) -> &'static str {
        "GNOME"
    }

    /// Returns the command for something that can be switched or adjusted.
    fn system_command(&self, action: &SystemAction) -> Option<String> {
        const POWER: &str = "gdbus call --session --dest org.gnome.SettingsDaemon.Power \
                             --object-path /org/gnome/SettingsDaemon/Power --method";
        const SCREEN: &str = "org.gnome.SettingsDaemon.Power.Screen";
        Some(match action {
            SystemAction::Brightness(Level::Up) => format!("{POWER} {SCREEN}.StepUp"),
            SystemAction::Brightness(Level::Down) => format!("{POWER} {SCREEN}.StepDown"),
            SystemAction::Brightness(Level::Set(percent)) => format!(
                "{POWER} org.freedesktop.DBus.Properties.Set {SCREEN} Brightness '<int32 {}>'",
                // Zero turns some screens off entirely.
                percent.clamp(&5, &100)
            ),
            SystemAction::DarkMode(on) => set(
                "org.gnome.desktop.interface",
                "color-scheme",
                if *on { "prefer-dark" } else { "default" },
            ),
            SystemAction::NightLight(on) => set(
                "org.gnome.settings-daemon.plugins.color",
                "night-light-enabled",
                &on.to_string(),
            ),
            SystemAction::DoNotDisturb(on) => set(
                "org.gnome.desktop.notifications",
                "show-banners",
                // GNOME's setting says whether messages are shown, so it is the
                // other way round.
                &(!on).to_string(),
            ),
            SystemAction::Screenshot => "gdbus call --session \
                 --dest org.freedesktop.portal.Desktop \
                 --object-path /org/freedesktop/portal/desktop \
                 --method org.freedesktop.portal.Screenshot.Screenshot \
                 '' \"{'interactive': <true>}\""
                .to_string(),
            other => return Plain.system_command(other),
        })
    }

    /// Returns the command for shutting down, sleeping, locking and so on.
    fn power_command(&self, action: PowerAction) -> Option<String> {
        match action {
            PowerAction::Lock => Some(
                "gdbus call --session --dest org.gnome.ScreenSaver \
                 --object-path /org/gnome/ScreenSaver \
                 --method org.gnome.ScreenSaver.Lock"
                    .to_string(),
            ),
            PowerAction::LogOut => Some("gnome-session-quit --logout --no-prompt".to_string()),
            other => Plain.power_command(other),
        }
    }

    /// Returns the command that opens the settings, at `page` if GNOME has it
    /// and else at the start.
    fn settings_command(&self, page: Option<&str>) -> Option<String> {
        let page = page.and_then(settings_page).unwrap_or_default();
        Some(begun(format!("gnome-control-center {page}").trim_end()))
    }

    /// Returns true: preferences.rs knows where GNOME keeps its settings.
    fn has_preferences(&self) -> bool {
        true
    }

    /// Returns the commands that make `key` run `command` from anywhere. They
    /// have to run in this order.
    fn hotkey_commands(&self, key: &str, command: &str) -> Vec<String> {
        let ours = |name: &str, value: &str| {
            format!(
                "gsettings set {MEDIA_KEYS}.custom-keybinding:{SHORTCUT} {name} {}",
                quote(value)
            )
        };
        // GNOME grabs a key the moment it is set, and gives up for good if
        // something else has it. So the key is freed first and set last, from
        // empty, which makes GNOME try even when it was set before.
        vec![
            // GNOME uses Super+Space to switch keyboard layouts. Keep that
            // action on its other keys and free the combination if it is ours.
            format!(
                "for name in switch-input-source switch-input-source-backward; do \
                 keys=$(gsettings get org.gnome.desktop.wm.keybindings $name); \
                 case \"$keys\" in *\"{key}\"*) \
                 gsettings set org.gnome.desktop.wm.keybindings $name \
                 \"$(printf %s \"$keys\" | sed \"s/'{key}', //; s/, '{key}'//; s/'{key}'//\")\" ;; \
                 esac; done",
                key = key.trim(),
            ),
            ours("binding", ""),
            ours("name", "TalkOS"),
            ours("command", command),
            // Add our entry to the list without dropping the user's own.
            // Three cases: our entry is there already, the list is empty, or it
            // has other entries. An empty list is written as "@as []" by GNOME.
            format!(
                "list=$(gsettings get {MEDIA_KEYS} custom-keybindings); \
                 case \"$list\" in *{SHORTCUT}*) ;; \
                 '@as []'|'[]') gsettings set {MEDIA_KEYS} custom-keybindings \"['{SHORTCUT}']\" ;; \
                 *) gsettings set {MEDIA_KEYS} custom-keybindings \"${{list%]}}, '{SHORTCUT}']\" ;; esac"
            ),
            ours("binding", key),
        ]
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::lexer;

    /// Checks that our own reader of commands can read every command for the
    /// system.
    #[test]
    fn every_command_is_well_formed() {
        use SystemAction::*;
        let actions = [
            Volume(Level::Up),
            Volume(Level::Set(30)),
            Mute(true),
            Brightness(Level::Set(0)),
            Brightness(Level::Down),
            Wifi(false),
            Bluetooth(true),
            DarkMode(true),
            NightLight(false),
            DoNotDisturb(true),
            Screenshot,
            Playing(true),
            Playing(false),
            PlayPause,
        ];
        for action in actions {
            let command = Gnome.system_command(&action).unwrap();
            assert!(lexer::parse(&command).is_ok(), "{command}");
        }
    }

    /// Bash itself has the last word on whether a command is Bash.
    #[test]
    fn bash_accepts_the_commands_that_bind_the_key() {
        let mut commands = Gnome.hotkey_commands("<Super>space", "talkos-overlay");
        assert!(commands[0].contains("switch-input-source"));
        assert!(commands.last().unwrap().ends_with("binding '<Super>space'"));
        commands.extend(Gnome.remove_hotkey_commands());
        for command in commands {
            let check = std::process::Command::new("bash")
                .args(["-n", "-c", &command])
                .output()
                .unwrap();
            let error = String::from_utf8_lossy(&check.stderr);
            assert!(check.status.success(), "{command}\n{error}");
        }
    }

    /// Checks that the volume stays at 100 percent or less, and the brightness
    /// at 5 or more.
    #[test]
    fn levels_stay_in_range() {
        let volume = Gnome.system_command(&SystemAction::Volume(Level::Set(255)));
        assert!(volume.unwrap().ends_with(" 100%"));
        let brightness = Gnome.system_command(&SystemAction::Brightness(Level::Set(0)));
        assert!(brightness.unwrap().contains("int32 5"));
    }

    /// Checks that "do not disturb" switches messages off and not on.
    #[test]
    fn do_not_disturb_hides_banners() {
        let command = Gnome
            .system_command(&SystemAction::DoNotDisturb(true))
            .unwrap();
        assert!(command.ends_with("show-banners false"));
    }

    /// Checks that an everyday name opens the right page, and that other text
    /// does not get into the command.
    #[test]
    fn settings_open_on_the_page_people_name() {
        let wifi = Gnome.settings_command(Some("wi-fi")).unwrap();
        assert!(wifi.contains("gnome-control-center wifi"));
        let unknown = Gnome.settings_command(Some("$(rm -rf ~)")).unwrap();
        assert!(!unknown.contains("rm"));
    }
}

// END OF FILE
