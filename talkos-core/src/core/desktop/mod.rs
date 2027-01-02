// ============================================================================
// File: talkos-core/src/core/desktop/mod.rs
// Module: Desktop
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The desktop, seen from TalkOS. Everything that differs between desktops
// sits behind the trait Desktop, which only translates a request into a
// command line.
//
//   - The commands then go through the same runner and journal as any other.
//   - Supporting another desktop means writing one more adapter next to
//     gnome.rs. For all others there is Plain, which knows only what works on
//     any Linux.
//   - The other files read what the desktop has: its apps, keys, settings
//     pages, music players and preferences.
// ============================================================================

pub mod apps;
pub mod combo;
pub mod gnome;
pub mod key_list;
pub mod panels;
pub mod pieces;
pub mod players;
pub mod preferences;
pub mod what_they_do;

use serde::{Deserialize, Serialize};
use std::sync::Arc;

// ============================================================================
// Public API: What Can Be Asked For
// ============================================================================

/// Things the user can switch or adjust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemAction {
    Volume(Level),
    Mute(bool),
    Brightness(Level),
    Wifi(bool),
    Bluetooth(bool),
    DarkMode(bool),
    NightLight(bool),
    DoNotDisturb(bool),
    Screenshot,
    /// Music on, or paused.
    Playing(bool),
    PlayPause,
    NextTrack,
    PreviousTrack,
}

/// How to change something that has a level, such as the volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Up,
    Down,
    /// Percent, 0 to 100.
    Set(u8),
}

/// What can be done with the whole computer or session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    ShutDown,
    Restart,
    /// Restart into the computer's own setup screen (BIOS or UEFI).
    RestartToFirmware,
    Sleep,
    Lock,
    LogOut,
}

impl PowerAction {
    /// Returns true if open work could be lost, so the user is asked first.
    pub fn needs_confirmation(self) -> bool {
        !matches!(self, PowerAction::Sleep | PowerAction::Lock)
    }

    /// Returns what the action does, in words that fit into a sentence.
    pub fn describe(self) -> &'static str {
        match self {
            PowerAction::ShutDown => "shut down the computer",
            PowerAction::Restart => "restart the computer",
            PowerAction::RestartToFirmware => "restart into the BIOS/UEFI setup screen",
            PowerAction::Sleep => "put the computer to sleep",
            PowerAction::Lock => "lock the screen",
            PowerAction::LogOut => "log you out",
        }
    }
}

/// Returns a key the way people say it: "Super+Space" for "<Super>space".
pub fn spoken_key(key: &str) -> String {
    key.replace("<Super>", "Super+")
        .replace("<Control>", "Ctrl+")
        .replace("<Alt>", "Alt+")
        .replace("<Shift>", "Shift+")
        .replace("space", "Space")
}

// ============================================================================
// Integration Points: The Desktop Trait
// ============================================================================

/// Translates requests into command lines for one desktop.
///
/// `Send + Sync` lets several threads share one adapter.
pub trait Desktop: Send + Sync {
    /// Returns the name of the desktop for people.
    fn name(&self) -> &'static str;

    /// Returns the command for `action`, or None when this desktop has no way to
    /// do it.
    fn system_command(&self, action: &SystemAction) -> Option<String>;

    /// Returns the command for `action`, or None when this desktop has no way
    /// to do it.
    fn power_command(&self, action: PowerAction) -> Option<String>;

    /// Returns the command that opens the system settings, at a page such as
    /// "wifi" when it has one. None when there is no such program.
    fn settings_command(&self, page: Option<&str>) -> Option<String>;

    /// Returns true if [`preferences`] knows where this desktop keeps its
    /// settings.
    fn has_preferences(&self) -> bool {
        false
    }

    /// Returns the commands that make `key` run `command` from anywhere, in the
    /// order in which they have to run. Empty when this desktop can't do that.
    fn hotkey_commands(&self, key: &str, command: &str) -> Vec<String>;
}

/// Returns the adapter for the desktop that is running. Ubuntu calls its own
/// "ubuntu:GNOME", so the name only has to be in there somewhere.
pub fn detect() -> Arc<dyn Desktop> {
    let current = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if current.to_uppercase().contains("GNOME") {
        Arc::new(gnome::Gnome)
    } else {
        Arc::new(Plain)
    }
}

/// Any other Linux desktop: only what works without desktop-specific services.
pub struct Plain;

impl Desktop for Plain {
    /// Returns words that fit for any desktop.
    fn name(&self) -> &'static str {
        "this desktop"
    }

    /// Returns the command for sound, network and music. None for the rest,
    /// which depends on the desktop.
    fn system_command(&self, action: &SystemAction) -> Option<String> {
        const SINK: &str = "@DEFAULT_AUDIO_SINK@";
        Some(match action {
            SystemAction::Volume(level) => {
                let level = match level {
                    Level::Up => "10%+".to_string(),
                    Level::Down => "10%-".to_string(),
                    Level::Set(percent) => format!("{}%", percent.min(&100)),
                };
                // "-l 1.0" is the limit: "10%+" never goes above 100 percent.
                format!("wpctl set-volume -l 1.0 {SINK} {level}")
            }
            SystemAction::Mute(on) => format!("wpctl set-mute {SINK} {}", u8::from(*on)),
            SystemAction::Wifi(on) => format!("nmcli radio wifi {}", on_off(*on)),
            SystemAction::Bluetooth(on) => format!("bluetoothctl power {}", on_off(*on)),
            SystemAction::Playing(true) => "playerctl play".to_string(),
            SystemAction::Playing(false) => "playerctl pause".to_string(),
            SystemAction::PlayPause => "playerctl play-pause".to_string(),
            SystemAction::NextTrack => "playerctl next".to_string(),
            SystemAction::PreviousTrack => "playerctl previous".to_string(),
            _ => return None,
        })
    }

    /// Returns the command for the system's own service manager. None for
    /// locking and logging out, which only the desktop can do.
    fn power_command(&self, action: PowerAction) -> Option<String> {
        let command = match action {
            PowerAction::ShutDown => "systemctl poweroff",
            PowerAction::Restart => "systemctl reboot",
            PowerAction::RestartToFirmware => "systemctl reboot --firmware-setup",
            PowerAction::Sleep => "systemctl suspend",
            PowerAction::Lock | PowerAction::LogOut => return None,
        };
        Some(command.to_string())
    }

    /// Returns None, because each desktop has a settings program of its own.
    fn settings_command(&self, _page: Option<&str>) -> Option<String> {
        None
    }

    /// Returns nothing, because each desktop keeps its shortcuts in its own
    /// way.
    fn hotkey_commands(&self, _key: &str, _command: &str) -> Vec<String> {
        Vec::new()
    }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns "on" or "off", as nmcli and bluetoothctl want it.
fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// Returns `command` in a form that hands something to the desktop to open,
/// and fails when that fails.
///
/// Programs that take long to show themselves are given the benefit of the
/// doubt: `timeout` ends the waiting after 8 seconds and then says 124, which
/// counts as success. `setsid -f` puts the program into a process of its own.
/// Without it, `timeout` would end the program itself, and a window that just
/// came up would be gone again. With it only the one who waits is ended.
pub fn handed_over(command: &str) -> String {
    format!("timeout 8 setsid -f -w {command} >/dev/null 2>&1; s=$?; [ $s = 124 ] || (exit $s)")
}

/// Returns `command` in a form that starts a program that stays, and fails
/// when it isn't there or falls over at once. A second is enough to tell. The
/// parts are the same as in `handed_over`.
pub fn begun(command: &str) -> String {
    format!("timeout 1 setsid -f -w {command} >/dev/null 2>&1; s=$?; [ $s = 124 ] || (exit $s)")
}

// END OF FILE
