// ============================================================================
// File: talkos-core/src/core/exec/door.rs
// Module: The Door (last check before a command starts)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The door that every command goes through, right before it starts.
//
//   - Whatever was judged, asked and agreed to before, this is the last look:
//     does the command take something away that must stay? floor.rs knows
//     what that is.
//   - It can't be left out. What starts Bash here and what opens a terminal
//     with a command in it take a `Checked`, and only this file makes one.
// ============================================================================

use super::floor::{self, Fallen};
use std::path::Path;

/// A command that may start.
///
/// The field is private, so no other file can build one of these. Whoever has
/// one knows that `check` was asked.
#[derive(Debug)]
pub struct Checked<'a> {
    command: &'a str,
}

impl<'a> Checked<'a> {
    /// Returns the command line itself.
    pub fn command(&self) -> &'a str {
        self.command
    }
}

/// Takes the last look at `command`, which will start in the folder `cwd`.
/// Returns it as `Checked`, or what it would take away.
///
/// `agreed` is for someone who typed it, was told which folder goes, and said
/// yes. Then nothing is refused.
pub fn check<'a>(
    command: &'a str,
    cwd: &Path,
    home: &Path,
    agreed: bool,
) -> Result<Checked<'a>, Fallen> {
    match floor::under(command, cwd, home).filter(|_| !agreed) {
        Some(fallen) => {
            log::warn!("refused: it takes {} away", fallen.path.display());
            Err(fallen)
        }
        None => Ok(Checked { command }),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    /// Adds every Rust file below `folder` to `into`.
    fn sources(folder: PathBuf, into: &mut Vec<PathBuf>) {
        for one in std::fs::read_dir(folder).unwrap().flatten() {
            match one.path() {
                path if path.is_dir() => sources(path, into),
                path if path.extension().is_some_and(|e| e == "rs") => into.push(path),
                _ => {}
            }
        }
    }

    /// Whoever adds a way to start a shell has to come by here and say why it
    /// needs no door. Nothing that a person or a model wrote may be in it.
    #[test]
    fn nothing_starts_a_shell_around_the_door() {
        const KNOWN: &[(&str, &str)] = &[
            ("exec/runner.rs", "takes a Checked"),
            ("exec/only_looking/mod.rs", "takes a Checked"),
            (
                "exec/keeper.rs",
                "holds the rights, and its lines come from the runner",
            ),
            ("exec/syntax.rs", "bash -n runs nothing"),
            ("exec/situation.rs", "a fixed line that looks at the system"),
            ("exec/witness.rs", "in its tests"),
            ("exec/lexer.rs", "in its tests"),
            ("exec/their_shell.rs", "in its tests"),
            ("exec/copies.rs", "in its tests"),
            ("exec/written_over.rs", "in its tests"),
            ("desktop/gnome.rs", "fixed lines for the desktop"),
            ("assistant/sends.rs", "in its tests"),
            ("assistant/speech.rs", "plays a sound of its own"),
            ("talkos-service/src/setup.rs", "in its tests"),
            ("talkos-service/src/who.rs", "in its tests"),
            (
                "talkos-service/src/terminal.rs",
                "a terminal that they type in",
            ),
            ("talkos-overlay/src/main.rs", "fixed lines that look"),
            (
                "talkos-overlay/src/drawn.rs",
                "its line went through the door in launch.rs",
            ),
            ("talkos-overlay/src/toggle.rs", "a fixed line"),
        ];
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut all = Vec::new();
        for part in ["talkos-core", "talkos-service", "talkos-overlay"] {
            sources(here.parent().unwrap().join(part).join("src"), &mut all);
        }
        let mut found = BTreeSet::new();
        for path in all {
            let code = std::fs::read_to_string(&path).unwrap();
            // The two halves are put together here, so that this file does not
            // contain the text that it looks for.
            let starts = ["\"bash\"", "\"sh\"", "\"/bin/sh\"", "\"/bin/bash\""]
                .iter()
                .any(|shell| code.contains(&["Command::new(", shell].concat()));
            if starts {
                found.insert(path.to_string_lossy().into_owned());
            }
        }
        let unknown: Vec<_> = found
            .iter()
            .filter(|path| !KNOWN.iter().any(|(known, _)| path.ends_with(known)))
            .collect();
        assert!(unknown.is_empty(), "around the door: {unknown:?}");
        for (known, _) in KNOWN {
            assert!(
                found.iter().any(|path| path.ends_with(known)),
                "{known} is gone"
            );
        }
    }
}

// END OF FILE
