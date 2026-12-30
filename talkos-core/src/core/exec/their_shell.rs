//! What somebody set up for their own terminal counts here too: the short
//! names they gave to commands, and the folders where their programs are.
//!
//! Their start file is asked once, the way every terminal reads it, and again
//! when it changed. That happens beside everything else, so nobody waits for
//! a start file that takes long. A short name is put in full before anything
//! looks at the line, so what is judged is what runs.

use super::lexer;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

/// The files that a terminal reads when it starts.
const START_FILES: &[&str] = &[".bashrc", ".bash_aliases", ".profile", ".bash_profile"];
const BETWEEN: &str = "\u{1}where\u{1}";

type Stamps = Vec<Option<SystemTime>>;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Theirs {
    aliases: BTreeMap<String, String>,
    folders: Vec<PathBuf>,
}

#[derive(Default)]
struct Known {
    stamps: Stamps,
    reads: bool,
    theirs: Arc<Theirs>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

thread_local! {
    /// A line that they typed runs with their folders in their order.
    static TYPED: Cell<bool> = const { Cell::new(false) };
}

fn stamps(home: &Path) -> Stamps {
    START_FILES
        .iter()
        .map(|name| home.join(name).metadata().and_then(|m| m.modified()).ok())
        .collect()
}

/// What is known by now. When a start file is new, it is read beside this, and
/// the next one who asks gets that.
pub fn theirs() -> Arc<Theirs> {
    if cfg!(test) {
        return Arc::default();
    }
    let home = crate::core::paths::home_dir();
    let now = stamps(&home);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(Known::default);
    if known.stamps != now && !known.reads {
        known.reads = true;
        std::thread::spawn(move || {
            let read = read(&home).unwrap_or_default();
            let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
            *known = Some(Known {
                stamps: now,
                reads: false,
                theirs: Arc::new(read),
            });
        });
    }
    Arc::clone(&known.theirs)
}

fn read(home: &Path) -> Option<Theirs> {
    let ask = ["alias -p; printf '%s%s' '", BETWEEN, "' \"$PATH\""].concat();
    let said = Command::new("timeout")
        .args(["5", "bash", "-ic", &ask])
        .current_dir(home)
        .env("TERM", "dumb")
        .env_remove(crate::core::keys::IN_THE_ENVIRONMENT)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    let (aliases, path) = said.rsplit_once(BETWEEN)?;
    Some(Theirs {
        aliases: aliases.lines().filter_map(an_alias).collect(),
        folders: std::env::split_paths(path.trim())
            .filter(|folder| folder.is_absolute())
            .collect(),
    })
}

/// `alias ll='ls -alF'`, as Bash writes it down.
fn an_alias(line: &str) -> Option<(String, String)> {
    let (name, value) = line.strip_prefix("alias ")?.split_once('=')?;
    let script = lexer::parse(&["x ", value].concat()).ok()?;
    let [_, word] = script.commands.first()?.words.as_slice() else {
        return None;
    };
    let is_name =
        !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || "'\"$/".contains(c));
    (is_name && !word.text.trim().is_empty()).then(|| (name.to_string(), word.text.clone()))
}

impl Theirs {
    pub fn short_names(&self) -> BTreeSet<&str> {
        self.aliases.keys().map(String::as_str).collect()
    }

    /// The line with each short name of theirs in full. `None` when there is
    /// none in it.
    pub fn in_full(&self, line: &str) -> Option<String> {
        if self.aliases.is_empty() {
            return None;
        }
        let mut now = line.to_string();
        let mut used: BTreeSet<String> = BTreeSet::new();
        // One can stand for another, and none for itself again.
        while used.len() < 8 {
            let script = lexer::parse(&now).ok()?;
            let next = script.commands.iter().find_map(|command| {
                let name = &command.words.first()?.text;
                let value = self.aliases.get(name).filter(|_| !used.contains(name))?;
                let from = byte_at(&now, command.starts);
                let rest = now.get(from..)?;
                let after = rest.strip_prefix(name.as_str())?;
                // In quotes or behind a sign it isn't one, for Bash neither.
                let ends = after
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || ";|&)".contains(c));
                ends.then(|| {
                    (
                        from..from + name.len(),
                        name.clone(),
                        value.trim_end().to_string(),
                    )
                })
            });
            let Some((place, name, value)) = next else {
                break;
            };
            now.replace_range(place, &value);
            used.insert(name);
        }
        (now != line).then_some(now)
    }
}

fn byte_at(text: &str, letters: usize) -> usize {
    text.char_indices()
        .nth(letters)
        .map_or(text.len(), |(at, _)| at)
}

/// Run something that they typed.
pub fn as_typed<T>(typed: bool, work: impl FnOnce() -> T) -> T {
    let before = TYPED.replace(typed);
    let done = work();
    TYPED.set(before);
    done
}

/// Where programs are looked for: in the folders of this computer and in
/// theirs. For a line that they typed, in the order of their terminal.
pub fn path() -> OsString {
    let ours = std::env::var_os("PATH").unwrap_or_default();
    let theirs = theirs();
    if theirs.folders.is_empty() {
        return ours;
    }
    let ours: Vec<PathBuf> = std::env::split_paths(&ours).collect();
    let (first, then) = match TYPED.get() {
        true => (&theirs.folders, &ours),
        false => (&ours, &theirs.folders),
    };
    let mut all: Vec<&PathBuf> = Vec::new();
    for folder in first.iter().chain(then) {
        if !all.contains(&folder) {
            all.push(folder);
        }
    }
    std::env::join_paths(all).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_up(aliases: &str) -> Theirs {
        Theirs {
            aliases: aliases.lines().filter_map(an_alias).collect(),
            folders: Vec::new(),
        }
    }

    #[test]
    fn a_short_name_is_what_it_stands_for() {
        let theirs = set_up(
            "alias ll='ls -alF'\nalias ls='ls --color=auto'\nalias gs='git status'\n\
             alias say='echo '\\''hi'\\'''\nalias wipe='rm -rf'",
        );
        for (typed, runs) in [
            ("ll", Some("ls --color=auto -alF")),
            ("ll /tmp | head", Some("ls --color=auto -alF /tmp | head")),
            ("cd x && gs", Some("cd x && git status")),
            ("say", Some("echo 'hi'")),
            ("wipe ~/old", Some("rm -rf ~/old")),
            ("echo ll", None),
            ("\\ll", None),
            ("'ll'", None),
            ("llama", None),
            ("ls", Some("ls --color=auto")),
        ] {
            assert_eq!(theirs.in_full(typed).as_deref(), runs, "{typed}");
        }
        assert_eq!(set_up("").in_full("ll"), None);
    }

    #[test]
    fn a_start_file_is_read_like_a_terminal_does() {
        let home = tempfile::tempdir().unwrap();
        std::fs::write(
            home.path().join("start"),
            "alias up='uptime'\nexport PATH=\"$PATH:/opt/mine/bin\"\necho hello\n",
        )
        .unwrap();
        // Bash takes HOME from where it runs, which a test must not change.
        let ask = [
            ". ./start; alias -p; printf '%s%s' '",
            BETWEEN,
            "' \"$PATH\"",
        ]
        .concat();
        let said = Command::new("bash")
            .args(["-c", &ask])
            .current_dir(home.path())
            .output()
            .unwrap();
        let said = String::from_utf8(said.stdout).unwrap();
        let (aliases, path) = said.rsplit_once(BETWEEN).unwrap();
        let there: Vec<_> = aliases.lines().filter_map(an_alias).collect();
        assert_eq!(there, [("up".to_string(), "uptime".to_string())]);
        assert!(path.ends_with("/opt/mine/bin"));
    }
}
