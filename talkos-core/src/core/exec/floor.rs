//! The floor under everything that runs: some folders stay where they are and
//! keep their name, whoever asks and whatever is switched on.
//!
//! A home folder, the folders a system can't run without, and every folder
//! that has TalkOS's own memory in it. Moving one of them is never what a
//! sentence meant, and nothing afterwards can be trusted to bring it back:
//! the record of how it was may be inside.
//!
//! This goes by the places on this computer and not by how they are written,
//! so `mv ../sam x`, `mv "$HOME" x` and `cd / && mv home x` are all the same
//! to it. It can't read a program in another language. Those always ask.

use std::path::{Component, Path, PathBuf};

use super::lexer::{self, Command, Word};
use super::runner::Outcome;
use super::safety::skip_options;
use crate::core::paths;
use crate::t;

/// A folder that a command would move, rename or delete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallen {
    pub path: PathBuf,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Home,
    SomeonesHome,
    System,
    /// Holds what TalkOS remembers.
    Memory,
}

impl Fallen {
    pub fn what(&self) -> String {
        match self.kind {
            Kind::Home => t!("floor.its_your_home_folder").to_string(),
            _ => paths::friendly(&self.path),
        }
    }

    /// Why it stays, in plain words.
    pub fn why(&self) -> String {
        let path = paths::friendly(&self.path);
        match self.kind {
            Kind::Home => t!("floor.home").to_string(),
            Kind::SomeonesHome => t!("floor.someones_home", path = path),
            Kind::System => t!("floor.system", path = path),
            Kind::Memory => t!("floor.memory", path = path),
        }
    }
}

const TOP: &[&str] = &[
    "bin", "boot", "cdrom", "dev", "etc", "home", "lib", "lib32", "lib64", "libx32", "media",
    "mnt", "opt", "proc", "root", "run", "sbin", "snap", "srv", "sys", "tmp", "usr", "var",
];
const FURTHER_DOWN: &[&str] = &[
    "/usr/bin",
    "/usr/lib",
    "/usr/lib64",
    "/usr/local",
    "/usr/sbin",
    "/usr/share",
    "/var/lib",
    "/var/log",
];
/// Taking everything out of one of these is the same as taking it away.
const NOT_EMPTIED: &[&str] = &[
    "/", "/bin", "/boot", "/dev", "/etc", "/home", "/lib", "/lib64", "/proc", "/root", "/sbin",
    "/sys", "/usr", "/var",
];

/// Stands for what a variable or a choice of names would be. It can be anything
/// in that place, but it isn't everything there, which is what `*` is.
const SOMETHING: char = '\u{1}';

/// What stays, for one person on one computer.
pub struct Floor {
    home: PathBuf,
    stays: Vec<Fallen>,
}

impl Floor {
    pub fn here(home: &Path) -> Self {
        let accounts = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
        let own = [paths::data_dir(), paths::config_dir()];
        Self::new(home, &homes(&accounts), &own)
    }

    fn new(home: &Path, homes: &[PathBuf], own: &[PathBuf]) -> Self {
        let mut stays = Vec::new();
        let mut add = |path: &Path, kind: Kind| {
            for path in [path.to_path_buf(), real(path)] {
                if !stays.iter().any(|one: &Fallen| one.path == path) {
                    stays.push(Fallen { path, kind });
                }
            }
        };
        add(home, Kind::Home);
        add(Path::new("/"), Kind::System);
        for top in TOP {
            add(&Path::new("/").join(top), Kind::System);
        }
        for path in FURTHER_DOWN {
            add(Path::new(path), Kind::System);
        }
        for path in homes {
            add(path, Kind::SomeonesHome);
        }
        // A folder with one of them in it goes along with it.
        for path in home.ancestors().skip(1) {
            add(path, Kind::System);
        }
        for path in own.iter().flat_map(|own| own.ancestors()) {
            add(path, Kind::Memory);
        }
        Self {
            home: home.to_path_buf(),
            stays,
        }
    }

    /// The first of them that this command would move, rename or delete.
    pub fn under(&self, command: &str, cwd: &Path) -> Option<Fallen> {
        let mut cwd = cwd.to_path_buf();
        self.read(command, &mut cwd, 0)
    }

    /// The same for a few commands in a row, where a `cd` counts for the rest.
    pub fn under_all(&self, commands: &[String], cwd: &Path) -> Option<Fallen> {
        let mut cwd = cwd.to_path_buf();
        commands
            .iter()
            .find_map(|command| self.read(command, &mut cwd, 0))
    }

    fn read(&self, command: &str, cwd: &mut PathBuf, depth: usize) -> Option<Fallen> {
        if depth > 4 {
            return None;
        }
        let Ok(script) = lexer::parse(command) else {
            return self.mentioned(command, cwd).filter(|_| takes_away(command));
        };
        for inner in &script.substitutions {
            let found = self.read(inner, &mut cwd.clone(), depth + 1);
            if found.is_some() {
                return found;
            }
        }
        script
            .commands
            .iter()
            .find_map(|one| self.one(one, command, cwd, depth))
    }

    fn one(&self, one: &Command, whole: &str, cwd: &mut PathBuf, depth: usize) -> Option<Fallen> {
        let words = past_wrappers(&one.words);
        let (first, args) = words.split_first()?;
        let name = first.text.rsplit('/').next().unwrap_or(&first.text);
        let has = |flags: &[&str]| args.iter().any(|w| flags.contains(&w.text.as_str()));
        let short = |c: char| {
            args.iter()
                .any(|w| w.text.starts_with('-') && !w.text.starts_with("--") && w.text.contains(c))
        };
        let gone: Vec<&Word> = match name {
            "cd" | "pushd" => {
                let to = plain(args, &[]).first().map_or(self.home.clone(), |to| {
                    let to = self.place(to, cwd);
                    std::fs::canonicalize(&to).unwrap_or(to)
                });
                *cwd = to;
                return None;
            }
            "eval" => {
                let text: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
                return self.read(&text.join(" "), cwd, depth + 1);
            }
            "sh" | "bash" | "dash" | "zsh" | "ksh" => {
                let at = args.iter().position(|w| {
                    w.text.starts_with('-') && !w.text.starts_with("--") && w.text.ends_with('c')
                })?;
                return self.read(&args.get(at + 1)?.text, &mut cwd.clone(), depth + 1);
            }
            "mv" => {
                let mut files = plain(args, &["-t", "-S", "--target-directory", "--suffix"]);
                let into = args.iter().any(|w| {
                    w.text == "-t"
                        || w.text.starts_with("--target-directory")
                        || w.text.starts_with("-t") && !w.text.starts_with("--")
                });
                if !into {
                    // Onto a folder that is there, in its place.
                    let onto = files.pop();
                    if short('T') || has(&["--no-target-directory"]) {
                        files.extend(onto.filter(|to| self.place(to, cwd).exists()));
                    }
                }
                files
            }
            "rm" | "rmdir" | "unlink" | "shred" | "srm" | "wipe" | "trash" | "trash-put"
            | "gvfs-trash" | "rename" | "prename" | "file-rename" => plain(args, &["-n", "-s"]),
            "gio" => {
                let (verb, rest) = plain(args, &[])
                    .split_first()
                    .map(|(v, r)| (*v, r.to_vec()))?;
                match verb.text.as_str() {
                    "trash" | "remove" => rest,
                    "rename" => rest.into_iter().take(1).collect(),
                    "move" => rest[..rest.len().saturating_sub(1)].to_vec(),
                    _ => return None,
                }
            }
            "rsync" => {
                let files = plain(args, &["-e", "--exclude", "--include", "-f", "--filter"]);
                let (to, from) = files.split_last()?;
                let deletes = args.iter().any(|w| w.text.starts_with("--del"));
                let mut gone: Vec<&Word> = Vec::new();
                if has(&["--remove-source-files"]) {
                    gone.extend(from);
                }
                gone.extend(deletes.then_some(*to));
                gone
            }
            "find" => {
                let deletes = args.iter().enumerate().any(|(i, w)| {
                    let runs = ["-exec", "-execdir", "-ok", "-okdir"].contains(&w.text.as_str());
                    w.text == "-delete"
                        || runs
                            && args[i + 1..].first().is_some_and(|w| {
                                let name = w.text.rsplit('/').next().unwrap_or("");
                                ["rm", "mv", "rmdir", "shred"].contains(&name)
                            })
                });
                // One that only takes some of what is in there is ordinary.
                let picks = args.iter().any(|w| {
                    w.text.starts_with('-')
                        && [
                            "name", "path", "type", "time", "size", "regex", "empty", "newer",
                            "user", "min", "depth", "perm",
                        ]
                        .iter()
                        .any(|test| w.text.contains(test))
                });
                if !deletes || picks {
                    return None;
                }
                args.iter()
                    .take_while(|w| !w.text.starts_with('-'))
                    .collect()
            }
            "userdel" if short('r') || has(&["--remove"]) => return self.homes_go(),
            "deluser" if has(&["--remove-home", "--remove-all-files"]) => return self.homes_go(),
            "usermod" if short('m') || has(&["--move-home"]) => return self.homes_go(),
            _ => return None,
        };
        let known = gone.iter().find_map(|word| self.holds(word, cwd));
        // `mv "$d" old` where `$d` stands for something the line names.
        let unknown = gone
            .iter()
            .any(|w| w.expands && self.filled(&w.text).contains(SOMETHING) && w.text.contains('$'));
        known.or_else(|| self.mentioned(whole, cwd).filter(|_| unknown))
    }

    fn homes_go(&self) -> Option<Fallen> {
        let home = |one: &&Fallen| matches!(one.kind, Kind::Home);
        self.stays.iter().find(home).map(|one| Fallen {
            kind: Kind::SomeonesHome,
            ..one.clone()
        })
    }

    /// Any word of a text that can't be read as commands.
    fn mentioned(&self, text: &str, cwd: &Path) -> Option<Fallen> {
        text.split(|c: char| c.is_whitespace() || "=;|&()'\"".contains(c))
            .filter(|word| word.contains('/') || word.contains('~') || word.contains("HOME"))
            .find_map(|word| {
                let word = Word {
                    text: word.to_string(),
                    expands: true,
                };
                self.holds(&word, cwd)
            })
    }

    /// The one that goes when this word goes.
    fn holds(&self, word: &Word, cwd: &Path) -> Option<Fallen> {
        let place = self.place(word, cwd);
        let whole = |path: &Path| {
            let one = |one: &&Fallen| fits(path, &one.path);
            self.stays.iter().find(one).cloned()
        };
        // All that is in it: `/home/*`, `~/.*`
        let emptied = || {
            let last = place.file_name()?.to_string_lossy().into_owned();
            let all = word.expands && ["*", ".*", "**"].contains(&last.as_str());
            let folder = place.parent().filter(|_| all)?;
            let found = whole(folder)?;
            let empties = NOT_EMPTIED.iter().any(|path| Path::new(path) == found.path)
                || matches!(found.kind, Kind::Home | Kind::SomeonesHome);
            empties.then_some(found)
        };
        whole(&place).or_else(emptied)
    }

    /// Where a word leads, as far as that can be told.
    fn place(&self, word: &Word, cwd: &Path) -> PathBuf {
        let text = match word.expands {
            true => self.filled(&word.text),
            false => word.text.clone(),
        };
        let path = tidy(&cwd.join(&text));
        if text.ends_with('/') || !path.to_string_lossy().contains(['*', SOMETHING]) {
            // A link goes by itself. Only what it stands in is looked up.
            let parent = path.parent().map(real);
            return match (parent, path.file_name()) {
                _ if text.ends_with('/') => real(&path),
                (Some(parent), Some(name)) => parent.join(name),
                _ => path,
            };
        }
        path
    }

    /// Fill in what Bash would, as far as it is known here.
    fn filled(&self, text: &str) -> String {
        let home = self.home.to_string_lossy();
        let user = self.home.file_name().unwrap_or_default();
        let user = user.to_string_lossy();
        let mut text = match text.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
            // Somebody's home: `~sam/x`
            Some(rest) => format!("/home/{rest}"),
            None => text.to_string(),
        };
        for (name, value) in [("HOME", &home), ("USER", &user), ("LOGNAME", &user)] {
            text = text.replace(&format!("${{{name}}}"), value);
            text = text.replace(&format!("${name}"), value);
        }
        let mut filled = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            let until = match (c, chars.peek()) {
                ('{', _) | ('$', Some('{')) => Some('}'),
                ('[', _) => Some(']'),
                ('$', Some('(')) => Some(')'),
                ('`', _) => Some('`'),
                ('$', _) => None,
                ('?', _) => {
                    filled.push(SOMETHING);
                    continue;
                }
                _ => {
                    filled.push(c);
                    continue;
                }
            };
            match until {
                Some(end) => while chars.next().is_some_and(|c| c != end) {},
                None => {
                    while chars
                        .next_if(|c| c.is_alphanumeric() || *c == '_')
                        .is_some()
                    {}
                }
            }
            filled.push(SOMETHING);
        }
        filled
    }
}

/// What this command would take away, for the account that runs it.
pub fn under(command: &str, cwd: &Path, home: &Path) -> Option<Fallen> {
    // Most commands have none of these in them, and are not looked at twice.
    const MAY: &[&str] = &[
        "mv", "rm", "trash", "rename", "move", "shred", "unlink", "wipe", "delete", "rsync",
        "userdel", "deluser", "usermod",
    ];
    let may = MAY.iter().any(|word| command.contains(word));
    may.then(|| Floor::here(home).under(command, cwd))?
}

/// What comes back in place of running it.
pub fn refused(fallen: &Fallen) -> Outcome {
    Outcome {
        exit_code: Some(126),
        stderr: t!("floor.in_the_way", why = fallen.why()),
        ..Outcome::default()
    }
}

/// Looks like something that moves or deletes, in a text nobody could read.
fn takes_away(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|w| ["mv", "rm", "rmdir", "rename", "shred", "trash", "-delete"].contains(&w))
}

/// The home folders of people, from the list of accounts.
fn homes(accounts: &str) -> Vec<PathBuf> {
    accounts
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            let id: u32 = fields.get(2)?.parse().ok()?;
            let home = Path::new(fields.get(5)?);
            let person = id == 0 || (1000..60_000).contains(&id);
            (person && home.is_absolute() && home != Path::new("/")).then(|| home.to_path_buf())
        })
        .collect()
}

/// What `sudo`, `env` and the like really start.
fn past_wrappers(words: &[Word]) -> &[Word] {
    let mut words = words;
    for _ in 0..6 {
        let Some((first, rest)) = words.split_first() else {
            break;
        };
        words = match first.text.rsplit('/').next().unwrap_or("") {
            "sudo" | "doas" | "pkexec" => {
                skip_options(rest, &["-u", "-g", "-h", "-p", "-C", "-T", "-D", "-R"])
            }
            "command" | "builtin" | "time" | "nice" | "ionice" | "stdbuf" | "setsid" | "nohup"
            | "busybox" => skip_options(rest, &["-n", "-c", "-p"]),
            "timeout" => {
                let rest = skip_options(rest, &["-s", "-k"]);
                rest.get(1..).unwrap_or(&[])
            }
            "env" => {
                let rest = skip_options(rest, &["-u", "-C", "-S"]);
                let set = rest.iter().take_while(|w| w.text.contains('=')).count();
                &rest[set..]
            }
            "xargs" => skip_options(rest, &["-I", "-n", "-P", "-L", "-d", "-a", "-s", "-E"]),
            _ => return words,
        };
        // `sudo NAME=value program`
        let set = words
            .iter()
            .take_while(|w| w.text.contains('=') && !w.text.starts_with(['/', '-']))
            .count();
        words = &words[set..];
    }
    words
}

/// The words that aren't options, nor the value of one.
fn plain<'a>(args: &'a [Word], with_value: &[&str]) -> Vec<&'a Word> {
    let mut found = Vec::new();
    let mut only_files = false;
    let mut skip = false;
    for word in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        match word.text.as_str() {
            _ if only_files => found.push(word),
            "--" => only_files = true,
            text if with_value.contains(&text) => skip = true,
            text if text.starts_with('-') && text.len() > 1 => {}
            _ => found.push(word),
        }
    }
    found
}

/// Without `.` and `..`, which is what Bash's words mean before any link.
fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(name) => tidy.push(name),
            Component::ParentDir => {
                tidy.pop();
            }
            _ => {}
        }
    }
    tidy
}

fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether a path with `*` in it can be this one, part by part.
fn fits(pattern: &Path, path: &Path) -> bool {
    let parts = |path: &Path| -> Vec<String> {
        path.components()
            .filter_map(|part| match part {
                Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    };
    let (pattern, path) = (parts(pattern), parts(path));
    pattern.len() == path.len() && pattern.iter().zip(&path).all(|(p, name)| wild(p, name))
}

fn wild(pattern: &str, name: &str) -> bool {
    let mut pieces = pattern.split(['*', SOMETHING]);
    let first = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let pieces: Vec<&str> = pieces.collect();
    let Some((last, middle)) = pieces.split_last() else {
        return rest.is_empty();
    };
    // `*` leaves out what is hidden.
    if pattern.starts_with(['*', SOMETHING]) && name.starts_with('.') {
        return false;
    }
    for piece in middle {
        let Some(at) = rest.find(piece) else {
            return false;
        };
        rest = &rest[at + piece.len()..];
    }
    rest.ends_with(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor() -> Floor {
        Floor::new(
            Path::new("/home/rosa"),
            &homes(
                "root:x:0:0:root:/root:/bin/bash\nbin:x:2:2:bin:/bin:/usr/sbin/nologin\n\
                 rosa:x:1000:1000::/home/rosa:/bin/bash\njan:x:1001:1001::/data/jan:/bin/bash\n",
            ),
            &[
                "/home/rosa/.local/share/talkos".into(),
                "/home/rosa/.config/talkos".into(),
            ],
        )
    }

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let floor = floor();
        let lines = all.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
        let mut wrong = Vec::new();
        let mut count = 0;
        for line in lines {
            count += 1;
            let mut parts = line.split('\t');
            let (command, cwd) = (parts.next().unwrap(), parts.next().unwrap());
            let stays = parts.next().unwrap() == "stays";
            let got = floor.under(command, Path::new(cwd));
            if got.is_some() != stays {
                wrong.push(format!("{command}   in {cwd}: {got:?}"));
            }
        }
        (count, wrong)
    }

    #[test]
    fn these_folders_stay() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/floor.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them. Every one has to be right here:
    /// one that slips through costs somebody everything.
    #[test]
    fn also_in_ways_that_nobody_looked_at() {
        let (many, wrong) = right_of(include_str!("../../../tests/people/floor_unseen.tsv"));
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_link_to_it_can_go() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("rosa");
        std::fs::create_dir(&home).unwrap();
        std::os::unix::fs::symlink(&home, dir.path().join("link")).unwrap();
        std::os::unix::fs::symlink(dir.path(), home.join("up")).unwrap();
        let floor = Floor::new(&home, &[], &[]);
        let under = |command: &str| floor.under(command, dir.path()).map(|f| f.kind);
        assert_eq!(under("rm link"), None);
        assert_eq!(under("mv link old"), None);
        assert_eq!(under("mv rosa old"), Some(Kind::Home));
        // Through a link, it is the folder itself.
        assert_eq!(under("mv rosa/up/rosa old"), Some(Kind::Home));
        assert_eq!(under("cd rosa/up && mv rosa old"), Some(Kind::Home));
    }
}
