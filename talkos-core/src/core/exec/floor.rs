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

use super::harmless;
use super::lexer::{self, Command, Word};
use super::runner::Outcome;
use super::unwrap::{self, Inside, Starts};
use super::where_to;
use crate::core::paths;
use crate::t;
use std::path::{Component, Path, PathBuf};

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
    "bin",
    "boot",
    "cdrom",
    "dev",
    "etc",
    "home",
    "lib",
    "lib32",
    "lib64",
    "libx32",
    "media",
    "mnt",
    "opt",
    "proc",
    "root",
    "run",
    "sbin",
    "snap",
    "srv",
    "sys",
    "timeshift",
    "tmp",
    "usr",
    "var",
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
    /// The folders with TalkOS's memory. Nothing in them goes one by one
    /// either.
    own: Vec<PathBuf>,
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
            own: own.iter().flat_map(|o| [o.clone(), real(o)]).collect(),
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
        if let Some(other) = where_to::without_doubtful(command, cwd, &self.home) {
            let found = self.read(&other, &mut cwd.clone(), depth + 1);
            if found.is_some() {
                return found;
            }
        }
        for inner in &script.substitutions {
            let found = self.read(inner, &mut cwd.clone(), depth + 1);
            if found.is_some() {
                return found;
            }
        }
        (0..script.commands.len())
            .find_map(|at| self.one(&script.commands[..=at], command, cwd, depth))
    }

    /// The last of these commands. What comes before may be piped into it.
    fn one(&self, all: &[Command], whole: &str, cwd: &mut PathBuf, depth: usize) -> Option<Fallen> {
        let (one, before) = all.split_last()?;
        for redirect in one.redirects.iter().filter(|r| !r.append) {
            // Written over, TalkOS's memory is gone as well.
            let found = self.holds(&redirect.target, cwd);
            if let Some(found) = found.filter(|f| f.kind == Kind::Memory) {
                return Some(found);
            }
        }
        let mut words = one.words.clone();
        let mut here = cwd.clone();
        let mut piped = false;
        while let Some(off) = unwrap::off(&words) {
            piped |= off.by == "xargs";
            if let Some(folder) = &off.folder {
                here = self.place(folder, &here);
            }
            match off.inside {
                Inside::Words(inner) => words = inner,
                Inside::Text(line) => return self.read(&line, &mut here, depth + 1),
            }
        }
        let first = words.first()?;
        // `x=mv; $x ~ old`: what it does can't be told, what it does it to can.
        if first.expands {
            return words[1..].iter().find_map(|word| self.any_of(word, &here));
        }
        let name = unwrap::name_of(first).to_string();
        let args = &words[1..];
        if ["cd", "pushd"].contains(&name.as_str()) {
            let to = plain(args, &[]).first().map_or(self.home.clone(), |to| {
                let to = self.place(to, cwd);
                std::fs::canonicalize(&to).unwrap_or(to)
            });
            *cwd = to;
            return None;
        }
        if let Some(started) = unwrap::starts(&words, &one.fed) {
            // What `eval` does to the folder counts for the rest.
            let mut there = here.clone();
            let folder = if ["eval", "source", "."].contains(&name.as_str()) {
                cwd
            } else {
                &mut there
            };
            let line = |line: &Word| self.read(&line.text, folder, depth + 1);
            let found = started.lines.iter().find_map(line);
            let found = found.or_else(|| self.in_code(&started.code, &here));
            let found = found.or_else(|| {
                started.files.iter().find_map(|file| {
                    let text = unwrap::script_at(&self.place(file, &here))?;
                    self.read(&text, folder, depth + 1)
                })
            });
            if found.is_some() {
                return found;
            }
            if name != "find" {
                return self.any_program(&started.programs, whole, &here, depth);
            }
            let found = self.around_the_found(&started, args, whole, &here, depth);
            if found.is_some() {
                return found;
            }
        }
        let gone = match self.gone(&name, args, &here) {
            Goes::All => return self.homes_go(),
            Goes::These(gone) => gone,
            // Something unknown that starts one of them: `chronic rm x`
            Goes::Unknown => {
                let at = args
                    .iter()
                    .position(|w| TAKES.contains(&unwrap::name_of(w)))?;
                match self.gone(unwrap::name_of(&args[at]), &args[at + 1..], &here) {
                    Goes::These(gone) => gone,
                    _ => return None,
                }
            }
        };
        if piped && TAKES.contains(&name.as_str()) {
            let found = self.piped_in(before, &here);
            if found.is_some() {
                return found;
            }
        }
        let known = gone.iter().find_map(|word| self.any_of(word, &here));
        // `mv "$d" old` where `$d` stands for something the line names.
        let unknown = gone
            .iter()
            .any(|w| w.expands && self.filled(&w.text).contains(SOMETHING) && w.text.contains('$'));
        known.or_else(|| self.mentioned(whole, &here).filter(|_| unknown))
    }

    fn any_program(
        &self,
        programs: &[Vec<Word>],
        whole: &str,
        here: &Path,
        depth: usize,
    ) -> Option<Fallen> {
        if depth > 4 {
            return None;
        }
        programs.iter().find_map(|words| {
            let one = Command {
                words: words.clone(),
                ..Command::default()
            };
            self.one(&[one], whole, &mut here.to_path_buf(), depth + 1)
        })
    }

    /// `find a -exec mv ~ b ;` takes the home folder away, whatever it looks
    /// for. With `-execdir` it runs in the folder of what it found.
    fn around_the_found(
        &self,
        started: &Starts,
        args: &[Word],
        whole: &str,
        here: &Path,
        depth: usize,
    ) -> Option<Fallen> {
        let mut from = vec![here.to_path_buf()];
        if started.elsewhere {
            for folder in find_parts(args).0 {
                let folder = real(&self.place(&folder, here));
                from.extend(folder.parent().map(Path::to_path_buf));
                from.push(folder);
            }
        }
        from.iter()
            .find_map(|here| self.any_program(&started.programs, whole, here, depth))
    }

    /// A program in another language that names one of them, and takes things
    /// away somewhere.
    fn in_code(&self, code: &[String], here: &Path) -> Option<Fallen> {
        code.iter()
            .filter(|code| unwrap::may_take_away(code) || unwrap::may_move(code))
            .find_map(|code| self.mentioned(code, here))
    }

    /// What this program would take away.
    fn gone(&self, name: &str, args: &[Word], here: &Path) -> Goes {
        let has = |flags: &[&str]| args.iter().any(|w| flags.contains(&w.text.as_str()));
        let short = |c: char| {
            args.iter()
                .any(|w| w.text.starts_with('-') && !w.text.starts_with("--") && w.text.contains(c))
        };
        let these = |words: Vec<&Word>| Goes::These(words.into_iter().cloned().collect());
        match name {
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
                        files.extend(onto.filter(|to| self.place(to, here).exists()));
                    }
                }
                these(files)
            }
            "rm" | "rmdir" | "unlink" | "shred" | "srm" | "wipe" | "trash" | "trash-put"
            | "gvfs-trash" | "rename" | "prename" | "file-rename" | "truncate" => {
                these(plain(args, &["-n", "-s", "--size"]))
            }
            "dd" => {
                let to = |w: &Word| {
                    let text = w.text.strip_prefix("of=")?.to_string();
                    let expands = w.expands || text.starts_with('~');
                    Some(Word { text, expands })
                };
                Goes::These(args.iter().filter_map(to).collect())
            }
            "gio" => {
                let words = plain(args, &[]);
                let Some((verb, rest)) = words.split_first() else {
                    return Goes::nothing();
                };
                match verb.text.as_str() {
                    "trash" | "remove" => these(rest.to_vec()),
                    "rename" => these(rest.iter().take(1).copied().collect()),
                    "move" => these(rest[..rest.len().saturating_sub(1)].to_vec()),
                    _ => Goes::nothing(),
                }
            }
            "rsync" => {
                let files = plain(args, &["-e", "--exclude", "--include", "-f", "--filter"]);
                let Some((to, from)) = files.split_last() else {
                    return Goes::nothing();
                };
                let deletes = args.iter().any(|w| w.text.starts_with("--del"));
                let mut gone: Vec<&Word> = Vec::new();
                if has(&["--remove-source-files"]) {
                    gone.extend(from);
                }
                gone.extend(deletes.then_some(*to));
                these(gone)
            }
            "tar" if has(&["--remove-files"]) => these(plain(args, &["-f", "--file"])),
            "zip" if short('m') || has(&["--move"]) => {
                these(plain(args, &[]).into_iter().skip(1).collect())
            }
            "find" => {
                let (folders, tests) = find_parts(args);
                match deletes(tests) {
                    true => Goes::These(self.found_in(folders, tests, here)),
                    false => Goes::nothing(),
                }
            }
            "userdel" if short('r') || has(&["--remove"]) => Goes::All,
            "deluser" if has(&["--remove-home", "--remove-all-files"]) => Goes::All,
            "usermod" if short('m') || has(&["--move-home"]) => Goes::All,
            _ if harmless::only_looks(name, args).is_some() => Goes::nothing(),
            _ => Goes::Unknown,
        }
    }

    /// What goes when all that `find` comes up with goes: the folders, or
    /// nothing worth holding on to when it only looks for some names.
    fn found_in(&self, folders: Vec<Word>, tests: &[Word], here: &Path) -> Vec<Word> {
        if !narrow(tests, &self.home) {
            return folders;
        }
        // TalkOS's memory stays, whatever name its files are found by.
        let from = |folder: &Word| Found::of(real(&self.place(folder, here)), tests);
        let found: Vec<Found> = folders.iter().map(from).collect();
        let mut hit: Vec<&PathBuf> = self
            .own
            .iter()
            .filter(|own| found.iter().any(|f| f.gets_to(own)))
            .collect();
        // `find / -maxdepth 1 -name home` looks for a name, and it is that of
        // everybody's files. All of those are folders.
        let folders = !tests
            .windows(2)
            .any(|w| w[0].text == "-type" && !w[1].text.contains('d'));
        let stays = self.stays.iter().map(|one| &one.path);
        hit.extend(stays.filter(|path| folders && found.iter().any(|f| f.comes_by(path))));
        hit.into_iter()
            .map(|path| Word {
                text: path.to_string_lossy().into_owned(),
                expands: false,
            })
            .collect()
    }

    /// `find ~ | xargs rm`, `echo ~ | xargs rm -r`
    fn piped_in(&self, before: &[Command], here: &Path) -> Option<Fallen> {
        let from = before
            .iter()
            .rev()
            .find(|one| !matches!(one.name(), Some("sort" | "uniq" | "cat" | "tee" | "tac")))?;
        let args = from.words.get(1..)?;
        let named: Vec<Word> = match from.name()? {
            "find" => {
                let (folders, tests) = find_parts(args);
                self.found_in(folders, tests, here)
            }
            "echo" | "printf" => args.to_vec(),
            "ls" if args
                .iter()
                .any(|w| w.text.starts_with('-') && w.text.contains('d')) =>
            {
                args.to_vec()
            }
            _ => return None,
        };
        named.iter().find_map(|word| self.any_of(word, here))
    }

    /// `~/{a,b}` is two of them.
    fn any_of(&self, word: &Word, here: &Path) -> Option<Fallen> {
        if !word.expands || !word.text.contains('{') {
            return self.holds(word, here);
        }
        braces(&word.text).into_iter().find_map(|text| {
            let word = Word {
                text,
                expands: true,
            };
            self.holds(&word, here)
        })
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
        // All that is in it: `/home/*`, `~/.*`, `~/.[!.]*`
        let emptied = || {
            let last = word.text.rsplit('/').next().unwrap_or(&word.text);
            let folder = place
                .parent()
                .filter(|_| word.expands && is_everything(last))?;
            let found = whole(folder)?;
            let empties = NOT_EMPTIED.iter().any(|path| Path::new(path) == found.path)
                || matches!(found.kind, Kind::Home | Kind::SomeonesHome)
                || self.own.contains(&found.path);
            empties.then_some(found)
        };
        let within = || {
            let own = self.own.iter().find(|own| reaches_into(&place, own))?;
            Some(Fallen {
                path: own.clone(),
                kind: Kind::Memory,
            })
        };
        whole(&place).or_else(emptied).or_else(within)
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

/// What a program takes away.
enum Goes {
    These(Vec<Word>),
    /// The home folder of an account, without its name.
    All,
    Unknown,
}

impl Goes {
    fn nothing() -> Self {
        Goes::These(Vec::new())
    }
}

/// Programs that take away what they are given.
const TAKES: &[&str] = &[
    "rm",
    "mv",
    "rmdir",
    "unlink",
    "shred",
    "srm",
    "wipe",
    "trash",
    "trash-put",
    "gvfs-trash",
    "truncate",
    "gio",
];

/// `cp a b box`: what stands last is all that changes. With an option that
/// says it another way, or that makes a link, it isn't that plain.
fn only_copies(name: &str, args: &[Word]) -> bool {
    let plain = |text: &str| match text.strip_prefix("--") {
        Some(long) => {
            ["", "recursive", "archive", "verbose", "no-clobber", "force"].contains(&long)
                || long.starts_with("preserve")
                || long.starts_with("no-preserve")
                || long.starts_with("backup")
        }
        None => !text.chars().skip(1).any(|c| !"nrRavpfiub".contains(c)),
    };
    let names = args.iter().filter(|w| !w.text.starts_with('-')).count();
    name == "cp"
        && names > 1
        && args.last().is_some_and(|w| !w.text.starts_with('-'))
        && args
            .iter()
            .all(|w| !w.text.starts_with('-') || plain(&w.text))
}

/// The folders that `find` goes through, and its tests.
pub(super) fn find_parts(args: &[Word]) -> (Vec<Word>, &[Word]) {
    let from = args
        .iter()
        .take_while(|w| ["-L", "-H", "-P"].contains(&w.text.as_str()) || w.text.starts_with("-O"))
        .count();
    let args = &args[from..];
    let folders = args
        .iter()
        .take_while(|w| !w.text.starts_with(['-', '(', '!']))
        .count();
    let (folders, tests) = args.split_at(folders);
    if folders.is_empty() {
        let text = ".".to_string();
        let here = Word {
            text,
            expands: false,
        };
        return (vec![here], tests);
    }
    (folders.to_vec(), tests)
}

/// Whether what it finds goes away.
fn deletes(tests: &[Word]) -> bool {
    tests.iter().enumerate().any(|(i, w)| {
        let runs = ["-exec", "-execdir", "-ok", "-okdir"].contains(&w.text.as_str());
        if !runs {
            return w.text == "-delete";
        }
        let mut words = tests[i + 1..].to_vec();
        while let Some(off) = unwrap::off(&words) {
            match off.inside {
                Inside::Words(inner) => words = inner,
                Inside::Text(line) => return takes_away(&line),
            }
        }
        let name = words.first().map(unwrap::name_of).unwrap_or_default();
        TAKES.contains(&name)
            || unwrap::starts(&words, &[])
                .is_some_and(|s| s.unread || s.lines.iter().any(|line| takes_away(&line.text)))
    })
}

/// Whether these tests pick files by a name that says something, before
/// anything is done with them. Taking some of what is in a folder is ordinary.
/// How old or how big something is says nothing about whose it is, and two
/// limits together can fit everything, so those never count.
fn narrow(tests: &[Word], home: &Path) -> bool {
    let mut branches = tests.split(|w| ["-o", "-or", ","].contains(&w.text.as_str()));
    branches.all(|branch| {
        // What stands behind `-delete` is looked at when it's too late.
        let acts = |w: &Word| {
            w.text == "-delete" || w.text.starts_with("-exec") || w.text.starts_with("-ok")
        };
        let first = branch.iter().take_while(|w| !acts(w));
        let first: Vec<&str> = first.map(|w| w.text.as_str()).collect();
        first.iter().enumerate().any(|(at, word)| {
            let negated = at > 0 && ["!", "-not"].contains(&first[at - 1]);
            let value = first.get(at + 1).copied().unwrap_or("");
            !negated
                && match *word {
                    "-name" | "-iname" | "-lname" | "-ilname" => says_a_name(value),
                    "-path" | "-ipath" | "-wholename" | "-iwholename" => {
                        // The way to the home folder is no name.
                        let known = home.to_string_lossy();
                        let known: Vec<&str> = known.split('/').collect();
                        value
                            .split('/')
                            .filter(|part| !known.contains(part))
                            .any(|part| {
                                !["$HOME", "~", "home"].contains(&part) && says_a_name(part)
                            })
                    }
                    "-empty" => true,
                    _ => false,
                }
        })
    })
}

/// `*.tmp`, `notes*`, `*.o`: enough letters in one piece to mean something.
/// `*a*`, `*.*` and `[a-z]*` fit nearly everything.
fn says_a_name(pattern: &str) -> bool {
    let mut pieces = vec![String::new()];
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '*' | '?' => pieces.push(String::new()),
            '[' => {
                chars.by_ref().take_while(|c| *c != ']').for_each(drop);
                pieces.push(String::new());
            }
            '$' | '`' => return false,
            c => pieces.last_mut().unwrap().push(c),
        }
    }
    let whole = pieces.len() == 1;
    pieces.iter().enumerate().any(|(at, piece)| {
        let letters = piece.chars().filter(|c| c.is_alphanumeric()).count();
        // An ending may be short.
        let ends = at + 1 == pieces.len() && piece.starts_with('.');
        letters >= 3 || letters > 0 && (whole || ends)
    })
}

/// `{a,b}` as Bash would write it out. A few at most.
pub(crate) fn braces(text: &str) -> Vec<String> {
    let mut left = vec![text.to_string()];
    let mut done = Vec::new();
    while let Some(text) = left.pop() {
        let inner = text.char_indices().find_map(|(from, c)| {
            if c != '{' || text[..from].ends_with('$') {
                return None;
            }
            let mut depth = 0;
            let mut commas = Vec::new();
            for (at, c) in text[from..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    ',' if depth == 1 => commas.push(from + at),
                    _ => {}
                }
                if depth == 0 {
                    return (!commas.is_empty()).then_some((from, from + at, commas));
                }
            }
            None
        });
        let Some((from, to, commas)) = inner else {
            done.push(text);
            continue;
        };
        let mut start = from + 1;
        for end in commas.into_iter().chain([to]) {
            left.push([&text[..from], &text[start..end], &text[to + 1..]].concat());
            start = end + 1;
        }
        if left.len() + done.len() > 200 {
            break;
        }
    }
    done.extend(left);
    done
}

/// `*`, `.*`, `.[!.]*`, `?*`, `[a-z]*`: near enough all that is in a folder.
fn is_everything(last: &str) -> bool {
    let mut plain = String::new();
    let mut chars = last.chars();
    while let Some(c) = chars.next() {
        if c != '[' {
            plain.push(c);
            continue;
        }
        let group: String = chars.by_ref().take_while(|c| *c != ']').collect();
        if !group.starts_with(['!', '^']) && !group.contains('-') {
            return false;
        }
        plain.push('?');
    }
    plain.contains('*') && plain.chars().all(|c| "*?.".contains(c))
}

/// Whether this place is inside the other, as far as its stars can tell.
pub(super) fn reaches_into(place: &Path, folder: &Path) -> bool {
    let deep = folder.components().count();
    if place.components().count() <= deep {
        return false;
    }
    let above: PathBuf = place.components().take(deep).collect();
    fits(&above, folder)
}

/// Every place that some commands could change, by their names, with quotes,
/// wrappers, folders and stars worked out.
#[derive(Debug, Default)]
pub struct Reach {
    /// Named by a command that does more than look. The place itself may
    /// change, or what is in it.
    pub named: Vec<PathBuf>,
    /// Taken away with all that is in them.
    pub gone: Vec<PathBuf>,
    /// What `find` goes through and does something with.
    pub found: Vec<Found>,
    /// The programs, without their folders.
    pub programs: Vec<String>,
    /// A part of it can't be read or depends on a variable, so there may be
    /// more. The whole text as Bash sees it, without its quotes.
    pub unread: Option<String>,
}

/// `find ~ -maxdepth 2 -name '*.log' -delete`
#[derive(Debug)]
pub struct Found {
    from: PathBuf,
    /// Any of these, or everything where there is none.
    names: Vec<String>,
    deep: usize,
}

impl Found {
    fn of(from: PathBuf, tests: &[Word]) -> Self {
        let value_of = |wanted: &[&str]| -> Vec<String> {
            let pairs = tests.windows(2);
            pairs
                .filter(|pair| wanted.contains(&pair[0].text.as_str()))
                .map(|pair| pair[1].text.to_lowercase())
                .collect()
        };
        let names = value_of(&["-name", "-iname"]);
        // "Not this name", or this name or something else: it may be anything.
        let nameless = |one: &[Word]| {
            let name = |w: &Word| ["-name", "-iname"].contains(&w.text.as_str());
            !one.iter().any(name)
        };
        let either = |w: &Word| ["-o", "-or"].contains(&w.text.as_str());
        let odd = tests
            .iter()
            .any(|w| ["!", "-not", ","].contains(&w.text.as_str()))
            || tests.iter().any(either) && tests.split(either).any(nameless);
        let deep = value_of(&["-maxdepth"]);
        Self {
            from,
            names: if odd { Vec::new() } else { names },
            deep: deep.first().and_then(|n| n.parse().ok()).unwrap_or(99),
        }
    }

    /// Whether this folder, or one that it lies in, is what it looks for.
    fn comes_by(&self, folder: &Path) -> bool {
        // Where it starts is looked at too.
        let at = self.from.components().count().saturating_sub(1);
        folder.starts_with(&self.from)
            && folder
                .components()
                .skip(at)
                .take(self.deep + 1)
                .any(|part| {
                    let name = part.as_os_str().to_string_lossy().to_lowercase();
                    self.names.is_empty() || self.names.iter().any(|n| wild(n, &name))
                })
    }

    /// Whether it comes by this folder, or by something in it.
    fn gets_to(&self, folder: &Path) -> bool {
        let fits_one = |name: &str| {
            self.names.is_empty() || self.names.iter().any(|n| wild(n, &name.to_lowercase()))
        };
        if folder.starts_with(&self.from) {
            let below: Vec<_> = folder
                .components()
                .skip(self.from.components().count())
                .collect();
            let on_the_way = below.iter().take(self.deep);
            return on_the_way
                .into_iter()
                .any(|part| fits_one(&part.as_os_str().to_string_lossy()))
                || self.deep > below.len()
                    && holds_a_name(folder, self.deep - below.len(), &mut 5000, &fits_one);
        }
        self.from.starts_with(folder)
    }
}

/// Whether anything in there has such a name. Too much to look at counts.
fn holds_a_name(
    folder: &Path,
    deep: usize,
    left: &mut usize,
    fits_one: &dyn Fn(&str) -> bool,
) -> bool {
    let Ok(all) = std::fs::read_dir(folder) else {
        return false;
    };
    for one in all.flatten() {
        *left = left.saturating_sub(1);
        let inside = one.file_type().is_ok_and(|kind| kind.is_dir());
        if *left == 0
            || fits_one(&one.file_name().to_string_lossy())
            || inside && deep > 1 && holds_a_name(&one.path(), deep - 1, left, fits_one)
        {
            return true;
        }
    }
    false
}

impl Reach {
    pub fn of(commands: &[String], cwd: &Path, home: &Path) -> Self {
        let floor = Floor {
            home: home.to_path_buf(),
            stays: Vec::new(),
            own: Vec::new(),
        };
        let mut found = Reach::default();
        let mut here = cwd.to_path_buf();
        for command in commands {
            floor.collect(command, &mut here, 0, &mut found);
        }
        found
    }

    /// Whether it changes this folder, something in it, or a folder it is in.
    pub fn touches(&self, folder: &Path) -> bool {
        let same = |path: &Path| fits(path, folder) || reaches_into(path, folder);
        let holds = |path: &Path| {
            let deep = path.components().count();
            let above: PathBuf = folder.components().take(deep).collect();
            let all = path.file_name().is_some_and(|last| {
                let last = last.to_string_lossy();
                !last.contains(SOMETHING) && is_everything(&last)
            });
            fits(path, &above)
                || all && path.parent().is_some_and(|in_it| folder.starts_with(in_it))
        };
        self.named.iter().chain(&self.gone).any(|path| same(path))
            || self.gone.iter().any(|path| holds(path))
            || self.found.iter().any(|found| found.gets_to(folder))
    }
}

impl Floor {
    fn collect(&self, command: &str, cwd: &mut PathBuf, depth: usize, into: &mut Reach) {
        let text = || command.replace(['\'', '"', '\\'], "");
        let script = match lexer::parse(command) {
            Ok(script) if depth < 6 => script,
            _ => {
                into.unread.get_or_insert_default().push_str(&text());
                return;
            }
        };
        for inner in &script.substitutions {
            self.collect(inner, &mut cwd.clone(), depth + 1, into);
        }
        if let Some(other) = where_to::without_doubtful(command, cwd, &self.home) {
            self.collect(&other, &mut cwd.clone(), depth + 1, into);
        }
        for (at, one) in script.commands.iter().enumerate() {
            let mut words = one.words.clone();
            let mut here = cwd.clone();
            let (mut piped, mut line) = (false, None);
            while let Some(off) = unwrap::off(&words) {
                piped |= off.by == "xargs";
                into.programs.push(off.by.clone());
                if let Some(folder) = &off.folder {
                    here = self.place(folder, &here);
                }
                match off.inside {
                    Inside::Words(inner) => words = inner,
                    Inside::Text(text) => {
                        line = Some(text);
                        break;
                    }
                }
            }
            for redirect in &one.redirects {
                into.named.push(self.place(&redirect.target, &here));
            }
            let Some(first) = words.first().filter(|_| line.is_none()) else {
                if let Some(line) = line {
                    self.collect(&line, &mut here, depth + 1, into);
                }
                continue;
            };
            let name = unwrap::name_of(first).to_string();
            let args = &words[1..];
            if ["cd", "pushd"].contains(&name.as_str()) {
                *cwd = plain(args, &[])
                    .first()
                    .map_or(self.home.clone(), |to| real(&self.place(to, cwd)));
                continue;
            }
            into.programs.push(name.clone());
            if let Some(started) = unwrap::starts(&words, &one.fed) {
                let mut there = here.clone();
                let own = ["eval", "source", "."].contains(&name.as_str());
                let folder = if own { &mut *cwd } else { &mut there };
                for line in &started.lines {
                    self.collect(&line.text, folder, depth + 1, into);
                }
                for words in &started.programs {
                    let words: Vec<String> = words.iter().map(unwrap::as_written).collect();
                    self.collect(&words.join(" "), &mut here.clone(), depth + 1, into);
                }
                for code in &started.code {
                    into.unread.get_or_insert_default().push_str(code);
                }
                for file in &started.files {
                    match unwrap::script_at(&self.place(file, &here)) {
                        Some(text) => self.collect(&text, folder, depth + 1, into),
                        None => into.unread.get_or_insert_default().push_str(&text()),
                    }
                }
                if started.unread || started.handed_over {
                    into.unread.get_or_insert_default().push_str(&text());
                }
                if name != "find" && started.code.is_empty() && !started.unread {
                    continue;
                }
            }
            if first.text.contains('/') {
                into.named.push(self.place(first, &here));
            }
            let looks = harmless::only_looks(&name, args) == Some(true)
                && !args
                    .iter()
                    .any(|w| w.text.starts_with("-exec") || w.text.starts_with("-ok"));
            if looks && !piped {
                continue;
            }
            if words
                .iter()
                .any(|w| w.expands && w.text.contains(['$', '`']))
            {
                into.unread.get_or_insert_default().push_str(&text());
            }
            if name == "find" {
                let (folders, tests) = find_parts(args);
                for folder in &folders {
                    let from = real(&self.place(folder, &here));
                    into.found.push(Found::of(from, tests));
                }
            }
            into.named
                .push(here.join(PathBuf::from(SOMETHING.to_string())));
            // Copying only reads what it copies.
            let args = match only_copies(&name, args) {
                true => &args[args.len() - 1..],
                false => args,
            };
            for word in args {
                // `of=x`, `--target-directory=x`, `-tx`
                let value = word.text.split_once('=').map(|(_, value)| value);
                let glued = word
                    .text
                    .strip_prefix('-')
                    .filter(|t| t.len() > 1 && !t.starts_with('-'))
                    .map(|t| &t[1..]);
                for text in [Some(word.text.as_str()), value, glued]
                    .into_iter()
                    .flatten()
                {
                    for text in braces(text) {
                        let word = Word {
                            expands: word.expands || text.starts_with('~'),
                            text,
                        };
                        into.named.push(self.place(&word, &here));
                    }
                }
            }
            let mut gone = match self.gone(&name, args, &here) {
                Goes::These(gone) => gone,
                _ => Vec::new(),
            };
            if ["chmod", "chown", "chgrp"].contains(&name.as_str()) {
                gone.extend(args.iter().filter(|w| !w.text.starts_with('-')).cloned());
            }
            if piped {
                let before = &script.commands[..at];
                gone.extend(
                    before
                        .iter()
                        .flat_map(|one| one.words.iter().skip(1).cloned()),
                );
            }
            for word in &gone {
                for text in braces(&word.text) {
                    let expands = word.expands;
                    into.gone.push(self.place(&Word { text, expands }, &here));
                }
            }
        }
    }
}

/// What this command would take away, for the account that runs it.
pub fn under(command: &str, cwd: &Path, home: &Path) -> Option<Fallen> {
    // Most commands have none of these in them, and are not looked at twice.
    const MAY: &[&str] = &[
        "mv", "rm", "trash", "rename", "move", "shred", "unlink", "wipe", "delete", "rsync",
        "userdel", "deluser", "usermod", "truncate", "of=", "zip", ">", "replace",
    ];
    // As Bash reads it: `m'v'` is `mv`.
    let read = command.replace(['\'', '"', '\\'], "");
    // `x=m; ${x}v` is `mv` too, and nobody can tell by looking.
    let may =
        MAY.iter().any(|word| read.contains(word)) || read.contains(['$', '`', '{', '?', '*']);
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
        .any(|w| {
            [
                "mv", "rm", "rmdir", "rename", "shred", "trash", "-delete", "unlink", "truncate",
            ]
            .contains(&w)
        })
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

/// The places there really are for a path with stars in it.
pub fn that_are_there(path: &Path) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::from("/")];
    for part in path.components() {
        let Component::Normal(name) = part else {
            continue;
        };
        let name = name.to_string_lossy();
        found = match name.contains(['*', SOMETHING]) {
            false => found.into_iter().map(|at| at.join(&*name)).collect(),
            true => found
                .iter()
                .filter_map(|at| std::fs::read_dir(at).ok())
                .flat_map(|all| all.flatten())
                .filter(|one| wild(&name, &one.file_name().to_string_lossy()))
                .map(|one| one.path())
                .take(500)
                .collect(),
        };
    }
    found
}

pub fn wild(pattern: &str, name: &str) -> bool {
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

    /// Setting up the shell is no reason to skip what stands beside it.
    #[test]
    fn what_stands_beside_the_settings_of_a_shell_is_read() {
        let home = Path::new("/home/rosa");
        for line in [
            "eval \"rm -rf ~ $(ssh-agent -s)\"",
            "eval rm -rf ~ '#' $(ssh-agent -s)",
            "eval \"$(ssh-agent -s)\" \"rm -rf ~\"",
            "eval \"`ssh-agent -s`; rm -rf ~\"",
        ] {
            assert!(floor().under(line, home).is_some(), "{line}");
        }
        let plain = "eval \"$(ssh-agent -s)\"";
        assert!(floor().under(plain, home).is_none());
    }

    #[test]
    fn a_program_that_moves_it_is_seen() {
        for code in ["os.rename('/home', '/b')", "os.replace('/home', '/b')"] {
            let line = format!("python3 -c \"import os; {code}\"");
            assert!(
                under(&line, Path::new("/"), Path::new("/home/rosa")).is_some(),
                "{line}"
            );
        }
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
