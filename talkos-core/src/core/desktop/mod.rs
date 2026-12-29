//! The desktop, seen from TalkOS.
//!
//! Everything that differs between desktops sits behind [`Desktop`], which only
//! translates a request into a command line. The commands then go through the
//! same runner and journal as any other. Supporting another desktop means
//! writing one more adapter next to [`gnome`].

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Up,
    Down,
    /// Percent, 0 to 100.
    Set(u8),
}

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
    /// Whether open work could be lost, so the user is asked first.
    pub fn needs_confirmation(self) -> bool {
        !matches!(self, PowerAction::Sleep | PowerAction::Lock)
    }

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

/// Translates requests into command lines for one desktop.
/// `<Super>space` the way people say it.
pub fn spoken_key(key: &str) -> String {
    key.replace("<Super>", "Super+")
        .replace("<Control>", "Ctrl+")
        .replace("<Alt>", "Alt+")
        .replace("<Shift>", "Shift+")
        .replace("space", "Space")
}

pub trait Desktop: Send + Sync {
    fn name(&self) -> &'static str;

    /// `None` when this desktop has no way to do it.
    fn system_command(&self, action: &SystemAction) -> Option<String>;

    fn power_command(&self, action: PowerAction) -> Option<String>;

    /// Open the system settings, at a page such as "wifi" when it has one.
    fn settings_command(&self, page: Option<&str>) -> Option<String>;

    /// Whether [`preferences`] knows where this desktop keeps its settings.
    fn has_preferences(&self) -> bool {
        false
    }

    /// Commands that make `key` run `command` from anywhere.
    fn hotkey_commands(&self, key: &str, command: &str) -> Vec<String>;
}

/// The adapter for the desktop that is running.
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
    fn name(&self) -> &'static str {
        "this desktop"
    }

    fn system_command(&self, action: &SystemAction) -> Option<String> {
        const SINK: &str = "@DEFAULT_AUDIO_SINK@";
        Some(match action {
            SystemAction::Volume(level) => {
                let level = match level {
                    Level::Up => "10%+".to_string(),
                    Level::Down => "10%-".to_string(),
                    Level::Set(percent) => format!("{}%", percent.min(&100)),
                };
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

    fn settings_command(&self, _page: Option<&str>) -> Option<String> {
        None
    }

    fn hotkey_commands(&self, _key: &str, _command: &str) -> Vec<String> {
        Vec::new()
    }
}

fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

/// Without `-f` the program itself is what `timeout` ends, and a window that
/// just came up is gone again. With it only the one who waits is ended.
///
/// Hand something to the desktop to open, and fail when that fails. Programs
/// that take long to show themselves are given the benefit of the doubt.
pub fn handed_over(command: &str) -> String {
    format!("timeout 8 setsid -f -w {command} >/dev/null 2>&1; s=$?; [ $s = 124 ] || (exit $s)")
}

/// Start a program that stays, and fail when it isn't there or falls over at
/// once. A second is enough to tell.
pub fn begun(command: &str) -> String {
    format!("timeout 1 setsid -f -w {command} >/dev/null 2>&1; s=$?; [ $s = 124 ] || (exit $s)")
}
