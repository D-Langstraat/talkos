//! Fitting TalkOS into the desktop: the quick key, the minimal look, and
//! taking both away again.

use std::collections::btree_map::{BTreeMap, Entry};
use std::path::{Path, PathBuf};
use std::time::Duration;

use talkos_core::core::desktop::gnome::Gnome;
use talkos_core::core::desktop::Desktop;
use talkos_core::core::exec::plan::quote;
use talkos_core::core::exec::runner::Runner;
use talkos_core::core::paths;
use talkos_core::core::settings::Settings;

/// What the quick key runs.
const HOTKEY_COMMAND: &str = "talkos-overlay";

/// The minimal look, as (schema, key, value).
const LOOK: &[(&str, &str, &str)] = &[
    (
        "org.gnome.desktop.interface",
        "color-scheme",
        "'prefer-dark'",
    ),
    ("org.gnome.desktop.interface", "enable-hot-corners", "false"),
    ("org.gnome.desktop.background", "picture-options", "'none'"),
    ("org.gnome.desktop.background", "primary-color", "'#0e1116'"),
    ("org.gnome.desktop.screensaver", "picture-options", "'none'"),
    (
        "org.gnome.desktop.screensaver",
        "primary-color",
        "'#0e1116'",
    ),
];

/// Shortcuts the quick key may have to be freed from.
const KEYS: &[(&str, &str)] = &[
    ("org.gnome.desktop.wm.keybindings", "switch-input-source"),
    (
        "org.gnome.desktop.wm.keybindings",
        "switch-input-source-backward",
    ),
];

/// Ubuntu's dock and desktop icons. Not everyone has them.
const EXTRAS: &[&str] = &["ubuntu-dock@ubuntu.com", "ding@rastersoft.com"];

/// Our own GNOME extension: a bare screen, a corner clock and the Super key.
const BARE: &str = "desktop@talkos";

/// Settings to put back, so removing TalkOS leaves no trace.
fn before_file() -> PathBuf {
    talkos_core::core::stores::at("desktop-before.json")
}

pub struct Setup<'a> {
    pub runner: &'a dyn Runner,
}

impl Setup<'_> {
    fn run(&self, command: &str) -> Result<String, String> {
        let outcome = self
            .runner
            .run(command, &paths::home_dir(), Duration::from_secs(20));
        if outcome.success() {
            Ok(outcome.stdout.trim().to_string())
        } else {
            Err(format!("{command}: {}", outcome.stderr.trim()))
        }
    }

    /// Bind the quick key, and with `minimal` clear the screen as well.
    /// Returns what was done and what could not be.
    pub fn install(&self, settings: &Settings, minimal: bool) -> (Vec<String>, Vec<String>) {
        let mut done = Vec::new();
        let mut failed = Vec::new();
        let key = &settings.desktop.hotkey;
        let bound = self.save_before(KEYS.iter().copied()).and_then(|()| {
            Gnome
                .hotkey_commands(key, HOTKEY_COMMAND)
                .iter()
                .try_for_each(|command| self.run(command).map(drop))
        });
        match bound {
            Ok(()) => done.push(format!("{} opens TalkOS", spoken_key(key))),
            Err(e) => failed.push(e),
        }
        match self.run("systemctl --user daemon-reload && systemctl --user enable --now talkosd") {
            Ok(_) => done.push("TalkOS runs in the background and starts with you".to_string()),
            Err(e) => failed.push(e),
        }
        match add_shell_hook(&paths::home_dir().join(".bashrc")) {
            Ok(()) => done.push(
                "new terminals show TalkOS what runs in them, so nothing needs copying".to_string(),
            ),
            Err(e) => failed.push(format!("~/.bashrc: {e}")),
        }
        if minimal {
            match self.minimal_look() {
                Ok(true) => done.push("a bare screen, and the Super key opens TalkOS".to_string()),
                Ok(false) => done.push(
                    "a bare screen, and from your next login the Super key opens TalkOS"
                        .to_string(),
                ),
                Err(e) => failed.push(e),
            }
        }
        (done, failed)
    }

    /// Note the values we are about to change, once, so the originals are
    /// never overwritten by our own.
    fn save_before<'k>(
        &self,
        keys: impl Iterator<Item = (&'k str, &'k str)>,
    ) -> Result<(), String> {
        let file = before_file();
        let mut before: BTreeMap<String, String> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for (schema, key) in keys {
            let name = format!("{schema} {key}");
            if let Entry::Vacant(empty) = before.entry(name) {
                let value = self.run(&format!("gsettings get {}", empty.key()))?;
                empty.insert(value);
            }
        }
        paths::create_private_dir(&paths::data_dir()).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&before).map_err(|e| e.to_string())?;
        std::fs::write(&file, text).map_err(|e| e.to_string())
    }

    /// Clear the screen. Returns whether all of it works right away: GNOME
    /// finds a newly installed extension at the next login.
    pub fn minimal_look(&self) -> Result<bool, String> {
        self.save_before(LOOK.iter().map(|(schema, key, _)| (*schema, *key)))?;
        for (schema, key, value) in LOOK {
            self.run(&format!("gsettings set {schema} {key} {}", quote(value)))?;
        }
        for extra in EXTRAS {
            // Missing on a plain GNOME, which is fine.
            let _ = self.run(&format!("gnome-extensions disable {extra}"));
        }
        if self.run(&format!("gnome-extensions enable {BARE}")).is_ok() {
            return Ok(true);
        }
        self.run(&format!(
            "list=$(gsettings get org.gnome.shell enabled-extensions); \
             case \"$list\" in *{BARE}*) ;; \
             '@as []'|'[]') gsettings set org.gnome.shell enabled-extensions \"['{BARE}']\" ;; \
             *) gsettings set org.gnome.shell enabled-extensions \"${{list%]}}, '{BARE}']\" ;; esac"
        ))?;
        Ok(false)
    }

    /// The desktop as it was before the bare screen. The quick key stays.
    pub fn usual_look(&self) -> Result<(), String> {
        let _ = self.run(&format!("gnome-extensions disable {BARE}"));
        let before: BTreeMap<String, String> = std::fs::read_to_string(before_file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        for (schema, key, _) in LOOK {
            if let Some(value) = before.get(&format!("{schema} {key}")) {
                self.run(&format!("gsettings set {schema} {key} {}", quote(value)))?;
            }
        }
        for extra in EXTRAS {
            let _ = self.run(&format!("gnome-extensions enable {extra}"));
        }
        Ok(())
    }

    /// Put the desktop back the way it was.
    pub fn remove(&self) -> Result<(), String> {
        let _ = self.run("systemctl --user disable --now talkosd");
        let _ = self.run(&format!("gnome-extensions disable {BARE}"));
        remove_shell_hook(&paths::home_dir().join(".bashrc")).map_err(|e| e.to_string())?;
        for command in Gnome.remove_hotkey_commands() {
            self.run(&command)?;
        }
        if let Ok(text) = std::fs::read_to_string(before_file()) {
            let before: BTreeMap<String, String> =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            for (name, value) in before {
                self.run(&format!("gsettings set {name} {}", quote(&value)))?;
            }
            for extra in EXTRAS {
                let _ = self.run(&format!("gnome-extensions enable {extra}"));
            }
            std::fs::remove_file(before_file()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// One line in ~/.bashrc, marked so that it can be found and taken out again.
const HOOK_LINE: &str =
    "command -v talkos >/dev/null && eval \"$(talkos --shell-hook)\"  # added by TalkOS\n";

fn add_shell_hook(bashrc: &Path) -> std::io::Result<()> {
    let before = read_or_empty(bashrc)?;
    if before.contains(HOOK_LINE) {
        return Ok(());
    }
    let gap = if before.is_empty() || before.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    std::fs::write(bashrc, format!("{before}{gap}{HOOK_LINE}"))
}

fn remove_shell_hook(bashrc: &Path) -> std::io::Result<()> {
    let before = read_or_empty(bashrc)?;
    if before.contains(HOOK_LINE) {
        std::fs::write(bashrc, before.replace(HOOK_LINE, ""))?;
    }
    Ok(())
}

/// A missing file is empty; one that can't be read must not be overwritten.
fn read_or_empty(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// `<Super>space` the way people say it.
pub fn spoken_key(key: &str) -> String {
    key.replace("<Super>", "Super+")
        .replace("<Control>", "Ctrl+")
        .replace("<Alt>", "Alt+")
        .replace("<Shift>", "Shift+")
        .replace("space", "Space")
}

/// Shell code that tells TalkOS about commands that fail in a terminal, so
/// "what went wrong?" works there too. Commands that start with a space stay
/// out of the shell's history and out of this.
pub const BASH_HOOK: &str = r#"# TalkOS sees what runs in this terminal, on this computer only, so that
# "what went wrong?" needs no copying. A command that starts with a space stays
# private, and "stop watching my terminal" turns all of it off.
if [ -z "$TALKOS_FEED" ] && [ -t 0 ] && [ -t 1 ] && command -v talkos >/dev/null; then
    talkos --terminal
    __talkos_code=$?
    # 97: it didn't start, so this stays an ordinary shell.
    [ "$__talkos_code" -eq 97 ] || exit "$__talkos_code"
fi
if [ -n "$TALKOS_FEED" ]; then
    # Programs don't need to know the word that marks commands.
    __talkos_feed=$TALKOS_FEED
    unset TALKOS_FEED
    PS0="\e]7717;$__talkos_feed;C\a$PS0"
fi
__talkos_failed() {
    local status=$? line number
    local code=$status
    line=$(HISTTIMEFORMAT='' history 1)
    number=${line%%[^ 0-9]*}
    if [ -n "$__talkos_feed" ]; then
        # Ctrl+C is a decision, not a failure.
        [ "$code" -ne 130 ] || code=0
        # No new line in the history: hidden with a space, or just Enter.
        [ -n "$__talkos_last" ] && [ "$number" != "$__talkos_last" ] || line=$number
        line=${line#"$number"}
        printf '\e]7717;%s;D\x1f%s\x1f%s\x1f%s\a' \
            "$__talkos_feed" "$code" "$PWD" "${line//[$'\a\e\x1f']/}"
    elif [ -n "$number" ] && [ "$code" -ne 0 ] && [ "$code" -ne 130 ] && [ -n "$__talkos_last" ] && [ "$number" != "$__talkos_last" ]; then
        line=${line#"$number"}
        (talkos --failed "$code" "$PWD" "$line" >/dev/null 2>&1 &)
    fi
    __talkos_last=${number:-0}
    return "$status"
}
case "$PROMPT_COMMAND" in
    *__talkos_failed*) ;;
    *) PROMPT_COMMAND="__talkos_failed${PROMPT_COMMAND:+; $PROMPT_COMMAND}" ;;
esac
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use talkos_core::core::exec::runner::{DryRunner, Outcome};

    #[test]
    fn keys_read_naturally() {
        assert_eq!(spoken_key("<Super>space"), "Super+Space");
        assert_eq!(spoken_key("<Control><Alt>t"), "Ctrl+Alt+t");
    }

    #[test]
    fn the_shell_hook_goes_in_once_and_comes_out_clean() {
        let dir = tempfile::tempdir().unwrap();
        let rc = dir.path().join(".bashrc");
        std::fs::write(&rc, "alias ll='ls -l'").unwrap();
        add_shell_hook(&rc).unwrap();
        add_shell_hook(&rc).unwrap();
        let text = std::fs::read_to_string(&rc).unwrap();
        assert_eq!(text.matches("added by TalkOS").count(), 1);
        remove_shell_hook(&rc).unwrap();
        assert_eq!(std::fs::read_to_string(&rc).unwrap(), "alias ll='ls -l'\n");
    }

    #[test]
    fn the_look_is_saved_once_and_put_back() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TALKOS_DATA_DIR", dir.path());
        std::env::set_var("HOME", dir.path());
        let runner = DryRunner::default().reply(
            "gsettings get org.gnome.desktop.interface color-scheme",
            Outcome {
                exit_code: Some(0),
                stdout: "'default'\n".into(),
                ..Outcome::default()
            },
        );
        let setup = Setup { runner: &runner };
        let (done, failed) = setup.install(&Settings::default(), true);
        assert_eq!(done.len(), 4);
        assert!(failed.is_empty());
        setup.install(&Settings::default(), true);
        setup.remove().unwrap();
        let ran = runner.commands();
        let reads = ran
            .iter()
            .filter(|c| c.ends_with("get org.gnome.desktop.interface color-scheme"));
        assert_eq!(reads.count(), 1);
        assert!(ran.contains(
            &"gsettings set org.gnome.desktop.interface color-scheme ''\\''default'\\'''"
                .to_string()
        ));
        assert!(!before_file().exists());
    }

    /// The hook runs in a real interactive Bash with a stand-in for `talkos`.
    #[test]
    fn the_shell_hook_reports_failures_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let command = "talkos";
        let stand_in = dir.path().join(command);
        std::fs::write(
            &stand_in,
            format!("#!/bin/sh\necho \"$2|$4\" >> {}\n", log.display()),
        )
        .unwrap();
        Command::new("chmod")
            .arg("+x")
            .arg(&stand_in)
            .status()
            .unwrap();
        let rc = dir.path().join("rc");
        std::fs::write(&rc, format!("HISTCONTROL=ignorespace\n{BASH_HOOK}")).unwrap();
        let path = format!(
            "{}:{}",
            dir.path().display(),
            std::env::var("PATH").unwrap()
        );
        let mut bash = Command::new("bash")
            .args(["--noprofile", "--rcfile"])
            .arg(&rc)
            .arg("-i")
            .env("PATH", path)
            .env("HISTFILE", dir.path().join("history"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        use std::io::Write;
        let script = b"true\nfalse\necho fine\n ls /private-thing\nls /nope 'a b'\n\n\nsleep 0.5\n";
        bash.stdin.take().unwrap().write_all(script).unwrap();
        bash.wait().unwrap();
        let logged = std::fs::read_to_string(log).unwrap();
        let mut lines: Vec<&str> = logged.lines().collect();
        lines.sort_unstable();
        assert_eq!(lines, ["1|false", "2|ls /nope 'a b'"]);
    }
}
