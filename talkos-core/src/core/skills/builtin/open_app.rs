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
//   - browser → firefox or google-chrome (if available)
//   - terminal → gnome-terminal
//   - files/explorer → nautilus (file manager)
//   - vscode/code → code (VS Code)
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
}

impl AppLaunchInfo {
    fn new(executable: String) -> Self {
        Self {
            executable,
            use_xdg: false,
            xdg_target: String::new(),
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
            "notepad" | "gedit" => Some(AppLaunchInfo::new("gedit".to_string())),
            "nano" => Some(AppLaunchInfo::new("nano".to_string())),
            "vim" => Some(AppLaunchInfo::new("vim".to_string())),
            
            // Calculator
            "calculator" | "calc" => Some(AppLaunchInfo::new("gnome-calculator".to_string())),
            
            // File manager
            "explorer" | "files" | "filemanager" => Some(AppLaunchInfo::new("nautilus".to_string())),
            
            // Browsers
            "chrome" | "google-chrome" => Some(AppLaunchInfo::new("google-chrome".to_string())),
            "firefox" => Some(AppLaunchInfo::new("firefox".to_string())),
            "browser" => Some(AppLaunchInfo::new("firefox".to_string())),
            
            // Terminal
            "terminal" | "term" => Some(AppLaunchInfo::new("gnome-terminal".to_string())),
            
            // Code editors
            "vscode" | "code" => Some(AppLaunchInfo::new("code".to_string())),
            
            // Try as-is (might be a valid command)
            _ => Some(AppLaunchInfo::new(friendly_name.to_string())),
        }
    }
    
    /// Launches an application on Linux
    fn launch_app(&self, app_info: &AppLaunchInfo) -> Result<(), String> {
        let result = if app_info.use_xdg {
            // Use xdg-open for desktop integration (URLs, files, etc.)
            Command::new("xdg-open")
                .arg(&app_info.xdg_target)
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
                        app_info.executable,
                        app_info.executable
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
                    "Missing or invalid argument: \"app\" must be a non-empty string"
                );
            }
        };

        // --------------------------------------------------------------------
        // Resolve friendly name to executable
        // --------------------------------------------------------------------
        let app_info = match self.resolve_app_executable(app_name) {
            Some(info) => info,
            None => {
                return SkillResult::error(
                    format!("Unknown application: '{}'. Try: notepad, calculator, firefox, terminal", app_name)
                );
            }
        };

        // --------------------------------------------------------------------
        // Launch the application
        // --------------------------------------------------------------------
        match self.launch_app(&app_info) {
            Ok(()) => {
                SkillResult::ok_with_speech(
                    format!("Launched '{}'", app_name),
                    json!({
                        "app": app_name,
                        "executable": app_info.executable,
                        "launched": true,
                        "os": "linux",
                    }),
                    format!("Opened {}", app_name)
                )
            }
            Err(err_msg) => {
                SkillResult::error(err_msg)
            }
        }
    }
}

// ============================================================================
// END OF FILE
// ============================================================================
