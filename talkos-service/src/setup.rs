// ============================================================================
// File: talkos-service/src/setup.rs
// Module: Setup (fitting into the desktop)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Fits TalkOS into the desktop and takes it out again: the quick key, the
// service that starts by itself, the line in ~/.bashrc, the GNOME extension
// and the minimal look.
//
//   - Used by the `talkos` program, for setting up, for `--bare on` and
//     `--bare off`, and for `--shell-hook`.
//   - What was there before is written down once, in desktop-before.json, so
//     that removing TalkOS can put it back.
//   - Every command goes through a `Runner`, so a test can look at the commands
//     without running them.
//   - The pieces of the screen themselves are in
//     talkos_core::core::desktop::pieces.
// ============================================================================

use std::collections::btree_map::{BTreeMap, Entry};
use std::path::{Path, PathBuf};
use std::time::Duration;

use talkos_core::core::assistant::windows;

use talkos_core::core::desktop::gnome::Gnome;
use talkos_core::core::desktop::pieces::{self, Wish};
use talkos_core::core::desktop::{spoken_key, Desktop};
use talkos_core::core::exec::plan::quote;
use talkos_core::core::exec::runner::{Outcome, Runner};
use talkos_core::core::paths;
use talkos_core::core::settings::Settings;

/// What the quick key runs.
const HOTKEY_COMMAND: &str = "talkos-overlay";

/// Shortcuts the quick key may have to be freed from.
const KEYS: &[(&str, &str)] = &[
    ("org.gnome.desktop.wm.keybindings", "switch-input-source"),
    (
        "org.gnome.desktop.wm.keybindings",
        "switch-input-source-backward",
    ),
];

/// Our own GNOME extension: windows, the Super key and the pieces of the screen.
const OURS: &str = "desktop@talkos";

/// Returns the path of the file with the settings to put back, so removing
/// TalkOS leaves no trace.
fn before_file() -> PathBuf {
    talkos_core::core::stores::at("desktop-before.json")
}

/// Writes that file. `before` maps "schema key" to the value from before. The
/// error is a text for the person.
fn write_before(before: &BTreeMap<String, String>) -> Result<(), String> {
    paths::create_private_dir(&paths::data_dir()).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(before).map_err(|e| e.to_string())?;
    std::fs::write(before_file(), text).map_err(|e| e.to_string())
}

// ============================================================================
// Public API: Setting Up and Taking Away
// ============================================================================

/// Does the setting up. `runner` is what runs the commands.
pub struct Setup<'a> {
    pub runner: &'a dyn Runner,
}

impl Setup<'_> {
    /// Runs one command and returns what it printed, or an error text with the
    /// command and what it complained about.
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
    ///
    /// One part that fails does not stop the others.
    pub fn install(&self, settings: &Settings, minimal: bool) -> (Vec<String>, Vec<String>) {
        let mut done = Vec::new();
        let mut failed = Vec::new();
        let key = &settings.desktop.hotkey;
        // First the note, then the change. If the old values can not be noted,
        // the key is not touched at all.
        let bound = self.save_before(KEYS.iter().copied()).and_then(|()| {
            Gnome
                .hotkey_commands(key, HOTKEY_COMMAND)
                .iter()
                .try_for_each(|command| self.run(command).map(drop))
        });
        match bound {
            Ok(()) => done.push(format!(
                "a tap of Super, the Windows key, opens TalkOS, and so does {}",
                spoken_key(key)
            )),
            Err(e) => failed.push(e),
        }
        match self.run(
            "systemctl --user daemon-reload && systemctl --user enable talkosd \
             && systemctl --user restart talkosd",
        ) {
            Ok(_) => done.push("TalkOS runs in the background and starts with you".to_string()),
            Err(e) => failed.push(e),
        }
        match add_shell_hook(&paths::home_dir().join(".bashrc")) {
            Ok(()) => done.push(
                "new terminals show TalkOS what runs in them, so nothing needs copying".to_string(),
            ),
            Err(e) => failed.push(format!("~/.bashrc: {e}")),
        }
        // GNOME finds it at the next login. Not everyone runs GNOME.
        if self.extension(OURS, true).is_ok() {
            done.push(if self.extension_runs() {
                "windows do what you say".to_string()
            } else {
                "from your next login, windows do what you say".to_string()
            });
        }
        if minimal {
            match self.minimal_look() {
                Ok(now) => done.push(format!(
                    "the top bar, the dock and the icons are out of sight{}. \"Show everything\" \
                     or talkos --bare off brings them back, and each one comes back alone too: \
                     \"show the dock\"",
                    if now { "" } else { " from your next login" }
                )),
                Err(e) => failed.push(e),
            }
        }
        (done, failed)
    }

    /// Notes the values we are about to change, once, so the originals are
    /// never overwritten by our own.
    ///
    /// `keys` are pairs of a schema and a key of GNOME's settings.
    fn save_before<'k>(
        &self,
        keys: impl Iterator<Item = (&'k str, &'k str)>,
    ) -> Result<(), String> {
        let mut before = pieces::before();
        for (schema, key) in keys {
            let name = format!("{schema} {key}");
            // Only where nothing is noted yet. The second time the value would
            // be ours.
            if let Entry::Vacant(empty) = before.entry(name) {
                let value = self.run(&format!("gsettings get {}", empty.key()))?;
                empty.insert(value);
            }
        }
        write_before(&before)
    }

    /// Runs one command and returns all that came of it, also when it failed.
    fn quietly(&self, command: &str) -> Outcome {
        self.runner
            .run(command, &paths::home_dir(), Duration::from_secs(20))
    }

    /// Hide everything around the windows. Returns whether all of it works
    /// right away: GNOME finds a newly installed extension at the next login.
    pub fn minimal_look(&self) -> Result<bool, String> {
        self.look(&Wish::HideAll)?;
        self.extension(OURS, true)?;
        Ok(self.extension_runs())
    }

    /// The top bar, the dock and the icons in sight. Whatever else the user
    /// chose stays, and so does the key that opens TalkOS.
    pub fn usual_look(&self) -> Result<(), String> {
        self.look(&Wish::ShowAll)
    }

    /// Carries out one wish about the look. Returns the first thing that
    /// failed.
    fn look(&self, wish: &Wish) -> Result<(), String> {
        let done = pieces::change(wish, &|command| self.quietly(command));
        match done.failed.first() {
            Some(why) => Err(why.clone()),
            None => Ok(()),
        }
    }

    /// Whether our extension runs. It answers on the session bus as soon as it
    /// does, so it is asked a few times over about two seconds.
    fn extension_runs(&self) -> bool {
        self.run(&format!(
            "for i in 1 2 3 4 5 6; do {} >/dev/null 2>&1 && exit 0; sleep 0.3; done; exit 1",
            windows::list_command()
        ))
        .is_ok()
    }

    /// Turns the GNOME extension with this name on or off.
    fn extension(&self, name: &str, on: bool) -> Result<(), String> {
        self.run(&pieces::extension_command(name, on)).map(drop)
    }

    /// Put the desktop back the way it was.
    ///
    /// The first step that fails and can not be passed over ends it with an
    /// error text. The note of the values from before is deleted last, so that
    /// it can be tried again.
    pub fn remove(&self) -> Result<(), String> {
        let _ = self.run("systemctl --user disable --now talkosd");
        pieces::put_all_back(&|command| self.quietly(command));
        self.extension(OURS, false)?;
        remove_shell_hook(&paths::home_dir().join(".bashrc")).map_err(|e| e.to_string())?;
        for command in Gnome.remove_hotkey_commands() {
            self.run(&command)?;
        }
        let before = pieces::before();
        // The file can hold more than the keys changed here, and only those
        // are put back here.
        for (name, value) in &before {
            if KEYS.iter().any(|(s, k)| *name == format!("{s} {k}")) {
                self.run(&format!("gsettings set {name} {}", quote(value)))?;
            }
        }
        if before_file().exists() {
            std::fs::remove_file(before_file()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

// ============================================================================
// Internal Helpers: The Line in .bashrc
// ============================================================================

/// One line in ~/.bashrc, marked so that it can be found and taken out again.
const HOOK_LINE: &str =
    "command -v talkos >/dev/null && eval \"$(talkos --shell-hook)\"  # added by TalkOS\n";

/// Adds the line at the end of the file `bashrc`, unless it is there already.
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

/// Takes the line out again. A file without it is not written at all.
fn remove_shell_hook(bashrc: &Path) -> std::io::Result<()> {
    let before = read_or_empty(bashrc)?;
    if before.contains(HOOK_LINE) {
        std::fs::write(bashrc, before.replace(HOOK_LINE, ""))?;
    }
    Ok(())
}

/// Returns the text of a file. A missing file is empty. One that can not be
/// read gives an error, because it must not be overwritten.
fn read_or_empty(path: &Path) -> std::io::Result<String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

// ============================================================================
// Integration Points: The Shell
// ============================================================================

/// Shell code that tells TalkOS about commands that fail in a terminal, so
/// "what went wrong?" works there too. Commands that start with a space stay
/// out of the shell's history and out of this.
const BASH_HOOK: &str = r#"# TalkOS sees what runs in this terminal, on this computer only, so that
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

/// Returns the shell code that the line in .bashrc runs: the hook, and what
/// puts a typed-in line at the first prompt.
pub fn bash_hook() -> String {
    format!(
        "{BASH_HOOK}{}",
        talkos_core::core::exec::whole_screen::TYPED_IN
    )
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use talkos_core::core::exec::runner::DryRunner;

    /// The line is added only once, and taking it out leaves the rest of the
    /// file as it was.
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

    /// Without `minimal` the look of the desktop is not touched. With it only
    /// the dock, the top bar and the icons are, and removing puts it back.
    #[test]
    fn setting_up_touches_only_what_was_asked_for() {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("TALKOS_DATA_DIR", dir.path());
        std::env::set_var("HOME", dir.path());
        let says = |text: &str| Outcome {
            exit_code: Some(0),
            stdout: format!("{text}\n"),
            ..Outcome::default()
        };
        let dock = "gsettings get org.gnome.shell.extensions.dash-to-dock manualhide";
        let runner = DryRunner::default().reply(dock, says("false")).reply(
            "gsettings get org.talkos.desktop hide-top-bar",
            says("false"),
        );
        let setup = Setup { runner: &runner };
        // As it is, Ubuntu keeps its looks.
        let (done, failed) = setup.install(&Settings::default(), false);
        assert_eq!(done.len(), 4);
        assert!(failed.is_empty());
        let ran = runner.commands();
        assert!(!ran.iter().any(|c| c.contains("dash-to-dock")));
        assert!(!ran.iter().any(|c| c.contains("hide-top-bar")));

        let (done, _) = setup.install(&Settings::default(), true);
        assert_eq!(done.len(), 5);
        let ran = runner.commands();
        for set in [
            "gsettings set org.gnome.shell.extensions.dash-to-dock manualhide true",
            "gsettings set org.talkos.desktop hide-top-bar true",
        ] {
            assert!(ran.contains(&set.to_string()), "{set}");
        }
        // Dark or light and the wallpaper are the user's.
        assert!(!ran.iter().any(|c| c.contains("color-scheme")));
        assert!(!ran.iter().any(|c| c.contains("background")));
        setup.remove().unwrap();
        assert!(!before_file().exists());
        assert!(runner
            .commands()
            .contains(&"gsettings reset-recursively org.talkos.desktop".to_string()));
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
        std::fs::write(&rc, format!("HISTCONTROL=ignorespace\n{}", bash_hook())).unwrap();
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
        // In order: one that works, one that fails, one that works, a hidden
        // one (it starts with a space), one that fails, and Enter alone twice.
        // The pause at the end gives the reports in the background time to be
        // written.
        let script = b"true\nfalse\necho fine\n ls /private-thing\nls /nope 'a b'\n\n\nsleep 0.5\n";
        bash.stdin.take().unwrap().write_all(script).unwrap();
        bash.wait().unwrap();
        let logged = std::fs::read_to_string(log).unwrap();
        let mut lines: Vec<&str> = logged.lines().collect();
        lines.sort_unstable();
        assert_eq!(lines, ["1|false", "2|ls /nope 'a b'"]);
    }
}

// END OF FILE
