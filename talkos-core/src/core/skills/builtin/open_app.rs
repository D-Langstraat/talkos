// ============================================================================
// File: talkos-core/src/core/skills/builtin/open_app.rs
// Module: Built-in Skill - system.open_app (Linux/Ubuntu optimized)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Launches applications on Linux/Ubuntu with friendly name mapping.
//
// Features:
//   * Friendly name mapping ("notepad" → "gedit", "calculator" → "gnome-calculator")
//   * Uses xdg-open for desktop integration when appropriate
//   * Direct executable execution for command-line tools
//   * Error handling for missing apps
//
// Supported apps:
//   - notepad → gedit (text editor)
//   - calculator → gnome-calculator
//   - calendar/planner → gnome-calendar
//   - clocks/alarm/stopwatch/timer → gnome-clocks (with specific tabs)
//   - appstore/store → snap-store (Ubuntu App Center)
//   - settings → gnome-control-center (Ubuntu Settings)
//   - wifi/network/bluetooth/displays/sound/power/etc → specific settings panels
//   - browser → firefox or google-chrome (if available)
//   - brave → brave-browser (Chromium-based browser)
//   - terminal → gnome-terminal
//   - files/explorer → nautilus (file manager)
//   - home → home directory
//   - recent → recent files
//   - starred/star → starred files
//   - desktop → desktop folder
//   - documents → documents folder
//   - downloads → downloads folder
//   - music → music folder
//   - pictures → pictures folder
//   - videos/video → videos folder
//   - trash/recycle/garbage → trash folder
//   - cursor/code → cursor (Cursor editor)
//   - vscode → code (VS Code)
//
// Usage:
//   User: "open notepad"
//   → Routes to: system.open_app with args: { "app": "notepad" }
//   → Launches: gedit on Linux
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};
use std::process::Command;

// ----------------------------------------------------------------------------
// AppLaunchInfo
// ----------------------------------------------------------------------------
/// Information about how to launch an application
struct AppLaunchInfo {
    /// Executable name or command
    executable: String,
    /// Whether to use xdg-open (for desktop integration)
    use_xdg: bool,
    /// Optional target for xdg-open (URL, file path, etc.)
    xdg_target: String,
    /// Optional arguments to pass to the executable
    args: Vec<String>,
}

impl AppLaunchInfo {
    fn new(executable: String) -> Self {
        Self {
            executable,
            use_xdg: false,
            xdg_target: String::new(),
            args: Vec::new(),
        }
    }

    fn new_xdg(target: String) -> Self {
        Self {
            executable: String::new(),
            use_xdg: true,
            xdg_target: target,
            args: Vec::new(),
        }
    }

    fn new_with_args(executable: String, args: Vec<String>) -> Self {
        Self {
            executable,
            use_xdg: false,
            xdg_target: String::new(),
            args,
        }
    }
}

// ----------------------------------------------------------------------------
// OpenAppSkill
// ----------------------------------------------------------------------------

pub struct OpenAppSkill;

impl OpenAppSkill {
    /// Maps friendly app names to Linux executables
    fn resolve_app_executable(&self, friendly_name: &str) -> Option<AppLaunchInfo> {
        let name_lower = friendly_name.to_lowercase();

        match name_lower.as_str() {
            // Text editors
            "notepad" | "gedit" | "text editor" => Some(AppLaunchInfo::new("gedit".to_string())),
            "nano" => Some(AppLaunchInfo::new("nano".to_string())),
            "vim" | "vim editor" => Some(AppLaunchInfo::new("vim".to_string())),

            // Calculator
            "calculator" | "calc" => Some(AppLaunchInfo::new("gnome-calculator".to_string())),

            // Calendar
            "calendar" | "planner" => Some(AppLaunchInfo::new("gnome-calendar".to_string())),

            // Clocks
            "clocks" | "alarm" | "alarms" | "stopwatch" | "timer" => {
                Some(AppLaunchInfo::new("gnome-clocks".to_string()))
            }

            // App Store
            "appstore" | "app-store" | "store" | "ubuntu-store" => {
                Some(AppLaunchInfo::new("snap-store".to_string()))
            }

            // Settings
            "settings" | "ubuntu settings" => {
                Some(AppLaunchInfo::new("gnome-control-center".to_string()))
            }

            // Settings panels
            "wifi" | "wi-fi" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["wifi".to_string()],
            )),
            "network" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["network".to_string()],
            )),
            "bluetooth" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["bluetooth".to_string()],
            )),
            "displays" | "display" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["display".to_string()],
            )),
            "sound" | "audio" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["sound".to_string()],
            )),
            "power" | "battery" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["power".to_string()],
            )),
            "multitasking" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["multitasking".to_string()],
            )),
            "appearance" | "themes" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["appearance".to_string()],
            )),
            "notifications" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["notifications".to_string()],
            )),
            "search" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["search".to_string()],
            )),
            "online accounts" | "accounts" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["online-accounts".to_string()],
            )),
            "sharing" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["sharing".to_string()],
            )),
            "mouse" | "touchpad" | "mouse & touchpad" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["mouse".to_string()],
            )),
            "keyboard" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["keyboard".to_string()],
            )),
            "color" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["color".to_string()],
            )),
            "printers" | "printer" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["printers".to_string()],
            )),
            "accessibility" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["universal-access".to_string()],
            )),
            "privacy" | "security" | "privacy & security" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["privacy".to_string()],
            )),
            "system" => Some(AppLaunchInfo::new_with_args(
                "gnome-control-center".to_string(),
                vec!["system".to_string()],
            )),

            // File manager
            "explorer" | "files" | "filemanager" => {
                Some(AppLaunchInfo::new("nautilus".to_string()))
            }
            "home" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(home_dir))
            }
            "recent" => Some(AppLaunchInfo::new_with_args(
                "nautilus".to_string(),
                vec!["recent:///".to_string()],
            )),
            "starred" | "star" => Some(AppLaunchInfo::new_with_args(
                "nautilus".to_string(),
                vec!["starred:///".to_string()],
            )),
            "desktop" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Desktop", home_dir)))
            }
            "documents" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Documents", home_dir)))
            }
            "downloads" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Downloads", home_dir)))
            }
            "music" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Music", home_dir)))
            }
            "pictures" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Pictures", home_dir)))
            }
            "videos" | "video" => {
                let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
                Some(AppLaunchInfo::new_xdg(format!("{}/Videos", home_dir)))
            }

            // Trash
            "trash" | "recycle bin" | "recyclebin" | "recycle" | "garbage" => {
                Some(AppLaunchInfo::new_xdg("trash:///".to_string()))
            }

            // Browsers
            "chrome" | "google-chrome" => Some(AppLaunchInfo::new("google-chrome".to_string())),
            "firefox" => Some(AppLaunchInfo::new("firefox".to_string())),
            "brave" | "brave-browser" => Some(AppLaunchInfo::new("brave".to_string())),
            "browser" => Some(AppLaunchInfo::new("firefox".to_string())),

            // Terminal
            "terminal" | "term" => Some(AppLaunchInfo::new("gnome-terminal".to_string())),

            // Code editors
            "cursor" | "code" => Some(AppLaunchInfo::new("cursor".to_string())),
            "vscode" | "vs code" => Some(AppLaunchInfo::new("code".to_string())),

            // Utilities
            "drivers" | "hardware drivers" | "additional drivers" => {
                Some(AppLaunchInfo::new("software-properties-gtk".to_string()))
            }
            "backup" | "backups" | "backup tool" => {
                Some(AppLaunchInfo::new("deja-dup".to_string()))
            }
            "camera" | "webcam" | "cheese" => Some(AppLaunchInfo::new("cheese".to_string())),
            "characters" | "character map" | "symbols" => {
                Some(AppLaunchInfo::new("gnome-characters".to_string()))
            }
            "disks" | "disk utility" | "storage manager" => {
                Some(AppLaunchInfo::new("gnome-disks".to_string()))
            }
            "disk analyzer" | "disk usage" | "storage analyzer" => {
                Some(AppLaunchInfo::new("baobab".to_string()))
            }
            "scanner" | "scan documents" | "document scanner" => {
                Some(AppLaunchInfo::new("simple-scan".to_string()))
            }
            "archive manager" | "file roller" | "zip tool" => {
                Some(AppLaunchInfo::new("file-roller".to_string()))
            }
            "fonts" | "font manager" => Some(AppLaunchInfo::new("gnome-font-viewer".to_string())),
            "help" | "help center" | "documentation" => {
                Some(AppLaunchInfo::new("yelp".to_string()))
            }
            "image viewer" | "photo viewer" => Some(AppLaunchInfo::new("eog".to_string())),
            "logs" | "log viewer" | "system logs" => {
                Some(AppLaunchInfo::new("gnome-logs".to_string()))
            }
            "passwords" | "keyring" | "password manager" => {
                Some(AppLaunchInfo::new("seahorse".to_string()))
            }
            "screenshot" | "screen capture" | "flameshot" => {
                Some(AppLaunchInfo::new("gnome-screenshot".to_string()))
            }
            "monitor" | "system monitor" | "system check" => {
                Some(AppLaunchInfo::new("gnome-system-monitor".to_string()))
            }
            "startup applications" | "startup manager" | "autostart" => {
                Some(AppLaunchInfo::new("gnome-session-properties".to_string()))
            }
            "updates" | "software updater" | "update manager" => {
                Some(AppLaunchInfo::new("update-manager".to_string()))
            }
            "software updates" | "software sources" | "update settings" => {
                Some(AppLaunchInfo::new("software-properties-gtk".to_string()))
            }

            // Media apps
            "music player" | "rhythmbox" | "audio player" => {
                Some(AppLaunchInfo::new("rhythmbox".to_string()))
            }
            "photo manager" | "shotwell" | "gallery" => {
                Some(AppLaunchInfo::new("shotwell".to_string()))
            }
            "video player" | "videos" | "media player" => {
                Some(AppLaunchInfo::new("totem".to_string()))
            }

            // Communication
            "email" | "mail" | "thunderbird" => Some(AppLaunchInfo::new("thunderbird".to_string())),

            // Other browsers (Chromium)
            "chromium" | "chromium browser" => {
                Some(AppLaunchInfo::new("chromium-browser".to_string()))
            }

            // Office apps
            "libreoffice" | "office suite" => Some(AppLaunchInfo::new("libreoffice".to_string())),
            "writer" | "word processor" | "document editor" => {
                Some(AppLaunchInfo::new("libreoffice".to_string()))
            }
            "calc" | "spreadsheet" | "excel" => Some(AppLaunchInfo::new("localc".to_string())),
            "impress" | "presentation" | "slides" => {
                Some(AppLaunchInfo::new("loimpress".to_string()))
            }
            "draw" | "drawing tool" | "diagram editor" => {
                Some(AppLaunchInfo::new("lodraw".to_string()))
            }

            // Gaming
            "steam" | "steam client" | "game launcher" => {
                Some(AppLaunchInfo::new("steam".to_string()))
            }

            // Network
            "remote desktop" | "remmina" | "rdp client" => {
                Some(AppLaunchInfo::new("remmina".to_string()))
            }
            "torrent" | "transmission" | "bittorrent" => {
                Some(AppLaunchInfo::new("transmission-gtk".to_string()))
            }

            // Try as-is (might be a valid command)
            _ => Some(AppLaunchInfo::new(friendly_name.to_string())),
        }
    }

    /// Launches an application on Linux
    fn launch_app(&self, app_info: &AppLaunchInfo) -> Result<(), String> {
        let result = if app_info.use_xdg {
            // Use xdg-open for desktop integration (URLs, files, etc.)
            Command::new("xdg-open").arg(&app_info.xdg_target).spawn()
        } else if !app_info.args.is_empty() {
            // Launch executable with arguments
            Command::new(&app_info.executable)
                .args(&app_info.args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        } else {
            // Launch executable directly
            // Use nohup to detach from terminal and prevent blocking
            Command::new("sh")
                .arg("-c")
                .arg(format!("nohup {} > /dev/null 2>&1 &", app_info.executable))
                .spawn()
        };

        match result {
            Ok(mut child) => {
                // Don't wait for the process - let it run in background
                let _ = child.wait();
                Ok(())
            }
            Err(e) => {
                // Provide helpful error message
                let error_msg = e.to_string();
                if error_msg.contains("No such file") || error_msg.contains("not found") {
                    Err(format!(
                        "Application '{}' not found. Is it installed? Try: sudo apt install {}",
                        app_info.executable, app_info.executable
                    ))
                } else {
                    Err(format!("Failed to launch '{}': {}", app_info.executable, e))
                }
            }
        }
    }
}

impl SkillBackend for OpenAppSkill {
    fn id(&self) -> &'static str {
        "system.open_app"
    }

    fn execute(&self, args: Value) -> SkillResult {
        // --------------------------------------------------------------------
        // Validate arguments
        // --------------------------------------------------------------------
        let app_name_opt = args.get("app").and_then(|v| v.as_str());

        let app_name = match app_name_opt {
            Some(v) if !v.trim().is_empty() => v.trim(),
            _ => {
                return SkillResult::error(
                    "Missing or invalid argument: \"app\" must be a non-empty string",
                );
            }
        };

        // --------------------------------------------------------------------
        // Resolve friendly name to executable
        // --------------------------------------------------------------------
        let app_info = match self.resolve_app_executable(app_name) {
            Some(info) => info,
            None => {
                return SkillResult::error(format!(
                    "Unknown application: '{}'. Try: notepad, calculator, firefox, terminal",
                    app_name
                ));
            }
        };

        // --------------------------------------------------------------------
        // Launch the application
        // --------------------------------------------------------------------
        match self.launch_app(&app_info) {
            Ok(()) => SkillResult::ok_with_speech(
                format!("Launched '{}'", app_name),
                json!({
                    "app": app_name,
                    "executable": app_info.executable,
                    "launched": true,
                    "os": "linux",
                }),
                format!("Opened {}", app_name),
            ),
            Err(err_msg) => SkillResult::error(err_msg),
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
