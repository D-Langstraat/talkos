// ============================================================================
// File: talkos-core/src/core/assistant/said_as.rs
// Module: Said As (commands in everyday words)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says what a command did, in the words people use for it. Most Bash is
// something ordinary: "touch notes.txt" makes a file, "mv" moves one.
//
//   - Only what is certain: an option that is not known here, a pipe or a
//     "$" in the command, and nothing special is said about it.
//   - The rest gets a sentence about how it ended, and never its own text or
//     its output read out.
//   - How it fits: after a command went well, the engine asks did() for one
//     that changes something and found() for one that only looks.
// ============================================================================

use crate::core::exec::lexer::{self, Command};
use crate::core::exec::package_work;
use crate::core::paths;
use crate::t;
use std::path::{Path, PathBuf};

// ============================================================================
// Internal Helpers
// ============================================================================

/// The words of one plain command without `sudo` and its assignments. None
/// for anything with a pipe, a list or something the shell fills in.
fn plain(command: &str) -> Option<Vec<String>> {
    let script = lexer::parse(command).ok()?;
    if script.defines_function || !script.substitutions.is_empty() || script.commands.len() != 1 {
        return None;
    }
    let one: &Command = &script.commands[0];
    if one.piped_into || !one.redirects.is_empty() || one.words.iter().any(|w| w.expands) {
        return None;
    }
    let words = one.words.iter().map(|w| w.text.clone());
    Some(words.skip_while(|w| w == "sudo").collect())
}

/// A command, taken apart for the sentence about it.
struct Said<'a> {
    program: &'a str,
    /// Everything that is no option.
    rest: Vec<&'a str>,
    cwd: &'a Path,
}

impl Said<'_> {
    /// The whole path of a word in the command.
    fn path(&self, said: &str) -> PathBuf {
        self.cwd
            .join(paths::expand_home(said.trim_end_matches('/')))
    }

    /// The same path as people like to see it, with "~" for the home folder.
    fn shown(&self, said: &str) -> String {
        paths::friendly(&self.path(said))
    }

    /// "~/a.txt", "~/a.txt and ~/b.txt", "5 files".
    fn all(&self, these: &[&str]) -> String {
        match these {
            [one] => self.shown(one),
            [one, two] => t!("said_as.two", one = self.shown(one), two = self.shown(two)),
            many => t!("said_as.many", count = many.len()),
        }
    }
}

// ============================================================================
// Public API
// ============================================================================

/// What a command that went well has changed. None when it isn't one of those
/// that everybody has a word for.
///
/// `command` ran in the folder `cwd`.
pub(super) fn did(command: &str, cwd: &Path) -> Option<String> {
    let words = plain(command)?;
    let (program, rest) = words.split_first()?;
    let program = program.rsplit('/').next()?;
    let options: Vec<&str> = rest
        .iter()
        .map(String::as_str)
        .filter(|w| w.starts_with('-') && *w != "--")
        .collect();
    let said = Said {
        program,
        rest: rest
            .iter()
            .map(String::as_str)
            .filter(|w| !w.starts_with('-'))
            .collect(),
        cwd,
    };
    // An option with a value of its own would be taken for a file.
    // `known` has the short options of a program that change nothing about the
    // sentence.
    let only_known = |known: &str| {
        options
            .iter()
            .all(|option| match option.strip_prefix("--") {
                Some(long) => {
                    ["verbose", "parents", "recursive", "force", "interactive"].contains(&long)
                }
                None => option[1..].chars().all(|c| known.contains(c)),
            })
    };
    let all = || said.all(&said.rest);
    if said.rest.is_empty() {
        return None;
    }
    Some(match said.program {
        "touch" if options.is_empty() => t!("said_as.is_there", what = all()),
        "mkdir" if only_known("pv") => match said.rest.len() {
            1 => t!("said_as.made_the_folder", what = all()),
            count => t!("said_as.made_folders", count = count),
        },
        "cp" if only_known("rRavinpu") && said.rest.len() > 1 => {
            let (to, from) = said.rest.split_last()?;
            t!("said_as.copied", what = said.all(from), to = said.shown(to))
        }
        "mv" if only_known("vinfu") && said.rest.len() > 1 => {
            let (to, from) = said.rest.split_last()?;
            t!("said_as.moved", what = said.all(from), to = said.shown(to))
        }
        "rm" if only_known("rRfvId") => t!("said_as.deleted", what = all()),
        "rmdir" if only_known("pv") => t!("said_as.deleted", what = all()),
        "gio" if said.rest.len() > 1 && said.rest[0] == "trash" && options.is_empty() => {
            t!("said_as.in_the_trash", what = said.all(&said.rest[1..]))
        }
        "chmod" if said.rest.len() > 1 => {
            t!("said_as.who_may_use_it", what = said.all(&said.rest[1..]))
        }
        "apt" | "apt-get" | "snap" | "flatpak" | "pip" | "pip3" => {
            let (verb, names) = said.rest.split_first()?;
            let typed: Vec<&str> = rest.iter().map(String::as_str).collect();
            // Installing can also take something away. Then "is installed"
            // would not be all of it.
            if package_work::removes(said.program, &typed) && *verb == "install" {
                return None;
            }
            if !names.iter().all(|name| package_work::is_a_name(name)) {
                return None;
            }
            let names = names.join(", ");
            match (*verb, names.is_empty()) {
                ("install", false) => t!("engine.is_installed", name = names),
                ("remove" | "purge" | "uninstall", false) => {
                    t!("engine.is_off_this_computer", name = names)
                }
                ("update", true) => t!("said_as.looked_for_updates").to_string(),
                ("upgrade" | "refresh" | "full-upgrade", true) => {
                    t!("said_as.is_up_to_date").to_string()
                }
                _ => return None,
            }
        }
        "pkill" | "killall" => t!("said_as.stopped", what = said.rest.last()?),
        "systemctl" if said.rest.len() == 2 => {
            let what = said.rest[1].trim_end_matches(".service");
            match said.rest[0] {
                "start" => t!("said_as.started", what = what),
                "stop" => t!("said_as.stopped", what = what),
                "restart" => t!("said_as.started_again", what = what),
                _ => return None,
            }
        }
        _ => return None,
    })
}

// ============================================================================
// Public API: What Was Found
// ============================================================================

/// What a command that only looks has found, to be said and not read. The
/// output itself is on the screen.
///
/// `output` is what the command `command` printed, and `cwd` is where it ran.
pub(super) fn found(command: &str, output: &str, cwd: &Path) -> String {
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    known(command, &lines, cwd).unwrap_or_else(|| match lines.len() {
        0 => t!("said_as.nothing_came_out").to_string(),
        1 => t!("said_as.a_line_came_out").to_string(),
        count => t!("said_as.lines_came_out", count = count),
    })
}

/// The sentence for a command that is known here. `lines` is the output without
/// its empty lines. None for any other, or when the output does not look as
/// expected.
fn known(command: &str, lines: &[&str], cwd: &Path) -> Option<String> {
    let words = plain(command)?;
    let (program, rest) = words.split_first()?;
    let targets: Vec<&str> = rest
        .iter()
        .map(String::as_str)
        .filter(|w| !w.starts_with('-'))
        .collect();
    Some(match (program.as_str(), targets.as_slice()) {
        ("ls", folder) if folder.len() < 2 => {
            let folder = cwd.join(paths::expand_home(folder.first().unwrap_or(&"")));
            if !folder.is_dir() {
                return None;
            }
            let hidden = rest
                .iter()
                .any(|w| w.starts_with('-') && w.contains(['a', 'A']));
            let mut all: Vec<_> = std::fs::read_dir(&folder)
                .ok()?
                .flatten()
                .filter(|e| hidden || !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| (e.metadata().and_then(|m| m.modified()).ok(), e.file_name()))
                .collect();
            // Each entry begins with its time, so sorting puts the newest last.
            all.sort();
            match all.as_slice() {
                [] => t!("said_as.the_folder_is_empty").to_string(),
                [(_, one)] => t!("said_as.one_in_there", name = one.to_string_lossy()),
                [.., (_, newest)] => t!(
                    "said_as.so_many_in_there",
                    count = all.len(),
                    newest = newest.to_string_lossy()
                ),
            }
        }
        ("df", _) if rest.iter().any(|w| w.contains('h')) => {
            // The line for the main disk ends with "/" alone.
            let row = lines.iter().find(|line| line.ends_with(" /"))?;
            let parts: Vec<&str> = row.split_whitespace().collect();
            let [_, size, _, free, used, _] = parts[..] else {
                return None;
            };
            t!(
                "said_as.disk",
                free = in_units(free)?,
                size = in_units(size)?,
                used = used
            )
        }
        ("free", _) if rest.iter().any(|w| w == "-h" || w == "--human") => {
            let row = lines.iter().find(|line| line.starts_with("Mem:"))?;
            let parts: Vec<&str> = row.split_whitespace().collect();
            t!(
                "said_as.memory",
                free = in_units(parts.last()?)?,
                all = in_units(parts.get(1)?)?
            )
        }
        ("ping", [.., host]) => {
            let end = lines.iter().find(|line| line.contains("packet loss"))?;
            let lost = end
                .split(", ")
                .find_map(|part| part.strip_suffix("% packet loss"))?;
            match lost {
                "0" => t!("said_as.it_answers", what = host),
                "100" => t!("said_as.it_doesnt_answer", what = host),
                lost => t!("said_as.some_get_lost", what = host, lost = lost),
            }
        }
        ("cat" | "less" | "more" | "head" | "tail" | "bat", [file]) => {
            let shown = paths::friendly(&cwd.join(paths::expand_home(file)));
            t!("said_as.thats_in_it", what = shown)
        }
        ("pwd", []) => t!("said_as.youre_in", folder = lines.first()?),
        ("grep" | "find" | "locate", _) => match lines.len() {
            0 => t!("said_as.found_none").to_string(),
            1 => t!("said_as.found_one").to_string(),
            count => t!("said_as.found_so_many", count = count),
        },
        ("echo" | "whoami" | "hostname" | "date" | "uptime" | "nproc" | "printf", _) => lines
            .first()
            .filter(|line| line.len() <= 60)?
            .trim()
            .to_string(),
        _ => return None,
    })
}

// ============================================================================
// Internal Helpers: Sizes
// ============================================================================

/// "13G" and "7.6Gi" the way people say them.
///
/// None when there is no number or no unit that is known.
fn in_units(size: &str) -> Option<String> {
    let at = size.find(|c: char| c.is_ascii_alphabetic())?;
    let (number, unit) = size.split_at(at);
    number.parse::<f64>().ok()?;
    let unit = match unit.chars().next()? {
        'K' => "KB",
        'M' => "MB",
        'G' => "GB",
        'T' => "TB",
        _ => return None,
    };
    Some([number, unit].join(" "))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves the sentences for common commands, and that nothing is said about
    /// what is not certain.
    #[test]
    fn everyday_commands_in_everyday_words() {
        let home = paths::home_dir();
        for (command, says) in [
            (
                "touch Desktop/notes.txt",
                "~/Desktop/notes.txt is there now.",
            ),
            ("mkdir -p Trips", "Made the folder ~/Trips."),
            ("mv a.txt Documents/", "Moved ~/a.txt to ~/Documents."),
            ("cp -v a.txt b.txt", "Copied ~/a.txt to ~/b.txt."),
            ("rm a.txt b.txt", "Deleted ~/a.txt and ~/b.txt."),
            ("rm a b c", "Deleted 3 files."),
            ("sudo apt install -y vlc", "vlc is installed."),
            (
                "sudo apt update",
                "Looked for updates. Installing them is another step.",
            ),
            ("sudo systemctl restart cups", "cups was started again."),
        ] {
            assert_eq!(did(command, &home).as_deref(), Some(says), "{command}");
        }
        // Nothing is said about what isn't certain.
        for command in [
            "touch -d yesterday a.txt",
            "mv -t Documents a.txt",
            "rm $files",
            "mkdir a && rm b",
            "apt install vlc-",
            "make",
            "./run.sh",
            "echo a > b.txt",
        ] {
            assert_eq!(did(command, &home), None, "{command}");
        }
    }

    /// Proves what is told about the output of commands that only look.
    #[test]
    fn output_is_told_and_not_read() {
        let home = Path::new("/nowhere");
        let df = "Filesystem      Size  Used Avail Use% Mounted on\n/dev/sda2        49G   13G   34G  28% /\n";
        assert_eq!(
            found("df -h", df, home),
            "34 GB of 49 GB are free. 28% is used."
        );
        let ping = "3 packets transmitted, 3 received, 0% packet loss, time 2003ms";
        assert_eq!(
            found("ping -c 3 example.org", ping, home),
            "example.org answers."
        );
        assert_eq!(found("date", "Sat Dec 26\n", home), "Sat Dec 26");
        assert_eq!(
            found("lsblk -f", "a\nb\nc\n", home),
            "That worked. 3 lines came out, and they're on your screen."
        );
        assert_eq!(
            found("true", "", home),
            "That worked, and it had nothing to say."
        );
    }
}

// END OF FILE
