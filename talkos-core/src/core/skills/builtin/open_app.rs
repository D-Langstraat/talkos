// ============================================================================
// File: talkos-core/src/core/skills/builtin/open_app.rs
// Module: Built-in Skill - system.open_app (v2 - ACTUALLY LAUNCHES APPS)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Launches applications cross-platform with friendly name mapping.
//
// Features:
//   * Cross-platform detection (Windows, Linux, macOS)
//   * Friendly name mapping ("notepad" → "notepad.exe" or "gedit")
//   * Actual process execution via std::process::Command
//   * Error handling for missing apps
//
// Supported apps:
//   - notepad (Windows: notepad.exe, Linux: gedit)
//   - calculator (Windows: calc.exe, Linux: gnome-calculator)
//   - browser (Windows: start chrome, Linux: google-chrome)
//   - terminal (Windows: cmd.exe, Linux: gnome-terminal)
//
// Usage:
//   User: "open notepad"
//   → Routes to: system.open_app with args: { "app": "notepad" }
//   → Launches: notepad.exe on Windows, gedit on Linux
// ============================================================================

use crate::core::skills::skill::{SkillBackend, SkillResult};
use serde_json::{json, Value};
use std::process::Command;

// ----------------------------------------------------------------------------
// OpenAppSkill
// ----------------------------------------------------------------------------

pub struct OpenAppSkill;

impl OpenAppSkill {
    /// Maps friendly app names to OS-specific executables
    fn resolve_app_executable(&self, friendly_name: &str) -> Option<String> {
        let name_lower = friendly_name.to_lowercase();
        
        // Detect OS
        #[cfg(target_os = "windows")]
        {
            match name_lower.as_str() {
                "notepad" => Some("notepad.exe".to_string()),
                "calculator" | "calc" => Some("calc.exe".to_string()),
                "explorer" | "files" => Some("explorer.exe".to_string()),
                "chrome" => Some("chrome.exe".to_string()),
                "firefox" => Some("firefox.exe".to_string()),
                "cmd" | "terminal" => Some("cmd.exe".to_string()),
                "powershell" => Some("powershell.exe".to_string()),
                "vscode" | "code" => Some("code.exe".to_string()),
                // Direct executable names also work
                _ if friendly_name.ends_with(".exe") => Some(friendly_name.to_string()),
                _ => None,
            }
        }
        
        #[cfg(target_os = "linux")]
        {
            match name_lower.as_str() {
                "notepad" | "gedit" => Some("gedit".to_string()),
                "calculator" | "calc" => Some("gnome-calculator".to_string()),
                "explorer" | "files" => Some("nautilus".to_string()),
                "chrome" => Some("google-chrome".to_string()),
                "firefox" => Some("firefox".to_string()),
                "terminal" => Some("gnome-terminal".to_string()),
                "vscode" | "code" => Some("code".to_string()),
                _ => Some(friendly_name.to_string()), // Try as-is on Linux
            }
        }
        
        #[cfg(target_os = "macos")]
        {
            match name_lower.as_str() {
                "notepad" | "textedit" => Some("open -a TextEdit".to_string()),
                "calculator" | "calc" => Some("open -a Calculator".to_string()),
                "finder" | "files" => Some("open -a Finder".to_string()),
                "chrome" => Some("open -a 'Google Chrome'".to_string()),
                "firefox" => Some("open -a Firefox".to_string()),
                "terminal" => Some("open -a Terminal".to_string()),
                "vscode" | "code" => Some("code".to_string()),
                _ => Some(format!("open -a '{}'", friendly_name)),
            }
        }
        
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            None // Unsupported OS
        }
    }
    
    /// Launches an application using OS-specific command
    fn launch_app(&self, executable: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            // On Windows, use cmd /c start to launch in detached mode
            let result = Command::new("cmd")
                .args(&["/c", "start", "", executable])
                .spawn();
            
            match result {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("Failed to launch '{}': {}", executable, e)),
            }
        }
        
        #[cfg(target_os = "linux")]
        {
            // On Linux, spawn the process detached
            let result = Command::new(executable)
                .spawn();
            
            match result {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("Failed to launch '{}': {}", executable, e)),
            }
        }
        
        #[cfg(target_os = "macos")]
        {
            // On macOS, use the 'open' command
            let parts: Vec<&str> = executable.split_whitespace().collect();
            let result = Command::new("sh")
                .arg("-c")
                .arg(parts.join(" "))
                .spawn();
            
            match result {
                Ok(_) => Ok(()),
                Err(e) => Err(format!("Failed to launch '{}': {}", executable, e)),
            }
        }
        
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            Err("Unsupported operating system".to_string())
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
        let executable = match self.resolve_app_executable(app_name) {
            Some(exe) => exe,
            None => {
                return SkillResult::error(
                    format!("Unknown application: '{}'. Try: notepad, calculator, chrome, terminal", app_name)
                );
            }
        };

        // --------------------------------------------------------------------
        // Launch the application
        // --------------------------------------------------------------------
        match self.launch_app(&executable) {
            Ok(()) => {
                SkillResult::ok_with_speech(
                    format!("Launched '{}'", app_name),
                    json!({
                        "app": app_name,
                        "executable": executable,
                        "launched": true,
                        "os": std::env::consts::OS,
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
