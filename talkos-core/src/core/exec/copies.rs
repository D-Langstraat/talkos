//! Copies of files from just before a job touched them.
//!
//! Whatever TalkOS breaks, the person gets back. So before a command changes,
//! moves or deletes files, those files are copied here, and "undo that" puts
//! them back as they were: the same content, name, rights and date. After the
//! job, only what really changed is kept.
//!
//! No model can reach this folder. A command that Paco came up with and that
//! names it, or anything above it, is refused, and only a person's own words
//! remove a copy. They are as private as the files are: the folder can only be
//! opened by its owner, and "nuke" takes it along.

use crate::t;
use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::floor::Reach;
use super::harmless;
use super::lexer::{self, Script, Word};
use super::safety::{assess, Risk};
use super::situation::free_bytes;
use super::unwrap::{self, Inside};
use crate::core::paths;

const LIST: &str = "list.json";

/// What may be kept, so copies never fill the disk.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The most for one job. Past this, the person is asked first.
    pub job: u64,
    pub files: usize,
    /// The most for all of them. The oldest go first.
    pub all: u64,
    pub age: Duration,
    /// What has to stay free on the disk.
    pub free: u64,
}

const MB: u64 = 1_000_000;

impl Default for Limits {
    fn default() -> Self {
        Self {
            job: 1_000 * MB,
            files: 20_000,
            all: 5_000 * MB,
            age: Duration::from_secs(30 * 24 * 3600),
            free: 1_000 * MB,
        }
    }
}

/// Why there is no copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Without {
    /// More than one job may take, or more than the disk has room for.
    TooBig,
    /// It runs a program that may touch anything.
    Unknown,
    /// It changes files, and only Bash can tell which.
    Unnamed,
    Failed(String),
}

/// What a command will touch, read from its text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Targets {
    pub paths: Vec<PathBuf>,
    /// The text names all of it. In a loop, or with a variable, it doesn't,
    /// and then `paths` holds the folders it works in.
    pub sure: bool,
    /// It works in the home folder itself, or above it.
    pub wide: bool,
    /// It is about files at all.
    pub files: bool,
    /// It changes files, and doesn't name them.
    unnamed: bool,
    /// What it takes away from its place.
    moved: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Kind {
    Folder,
    /// The number of the copy.
    File(usize),
    Link(PathBuf),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Item {
    place: PathBuf,
    kind: Kind,
    mode: u32,
    size: u64,
    changed: (i64, i64),
    /// When anything about it changed. A command can set the other date.
    touched: (i64, i64),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct List {
    items: Vec<Item>,
    /// The folders around them. Only their dates go back.
    around: Vec<(PathBuf, (i64, i64))>,
    /// From a private chat, so it goes when that ends.
    private: bool,
    /// How the changed files looked right after the job.
    after: Vec<(PathBuf, u64, (i64, i64))>,
}

/// What came back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Back {
    pub files: usize,
    /// Changed again since the job. That newer version was put beside it.
    pub beside: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Copies {
    root: PathBuf,
    limits: Limits,
}

impl Copies {
    pub fn at(root: PathBuf) -> Self {
        Self::with(root, Limits::default())
    }

    pub fn with(root: PathBuf, limits: Limits) -> Self {
        Self { root, limits }
    }

    /// Copy what is about to be touched. Returns the name of the copy, or
    /// `None` when there is nothing there yet to lose.
    pub fn keep(&self, targets: &Targets, private: bool) -> Result<Option<String>, Without> {
        let items = self.look_at(targets)?;
        if items.is_empty() {
            return Ok(None);
        }
        self.make_room(items.iter().map(Item::weight).sum());
        let failed = |e: std::io::Error| Without::Failed(e.to_string());
        let name = self.new_name();
        let folder = self.root.join(&name);
        paths::create_private_dir(&self.root).map_err(failed)?;
        paths::create_private_dir(&folder).map_err(failed)?;
        let made = self.fill(&folder, items, private);
        if let Err(e) = made {
            let _ = remove(&folder);
            return Err(failed(e));
        }
        lock(&folder);
        Ok(Some(name))
    }

    /// Whether there is something to keep a copy of, without making it.
    pub fn would_keep(&self, targets: &Targets) -> Result<bool, Without> {
        // What nobody can name can't be promised back.
        if !targets.sure {
            return Err(match targets.unnamed {
                true => Without::Unnamed,
                false => Without::Unknown,
            });
        }
        self.look_at(targets).map(|items| !items.is_empty())
    }

    fn look_at(&self, targets: &Targets) -> Result<Vec<Item>, Without> {
        let why = match (targets.sure, targets.unnamed) {
            (true, _) => Without::TooBig,
            (false, true) => Without::Unnamed,
            (false, false) => Without::Unknown,
        };
        if targets.wide {
            return Err(why);
        }
        let items = self.look(&targets.paths).ok_or(why)?;
        let bytes: u64 = items.iter().map(Item::weight).sum();
        match free_at(&self.root).is_some_and(|free| free < bytes + self.limits.free) {
            true => Err(Without::TooBig),
            false => Ok(items),
        }
    }

    /// Whether a command would reach the copies, or a folder that holds them.
    pub fn are_touched_by(&self, reach: &Reach) -> bool {
        let real = self.root.canonicalize();
        let there = |root: &Path| reach.touches(root);
        // With a variable in it, the text is all there is to go by.
        let named = reach.unread.as_deref().is_some_and(|text| {
            let mut parts = self.root.iter().rev().map(|part| part.to_string_lossy());
            let (own, above) = (parts.next(), parts.next());
            [own, above]
                .iter()
                .flatten()
                .any(|part| part.len() > 3 && text.contains(&["/", part].concat()))
        });
        named || there(&self.root) || real.is_ok_and(|real| there(&real))
    }

    /// Let go of what is too old. Also what a private chat left behind when
    /// the computer went off.
    pub fn tidy(&self) {
        self.make_room(0);
        self.forget_private();
    }

    fn fill(&self, folder: &Path, items: Vec<Item>, private: bool) -> std::io::Result<()> {
        for item in &items {
            if let Kind::File(number) = item.kind {
                let to = folder.join(number.to_string());
                fs::copy(&item.place, &to)?;
                fs::set_permissions(&to, Permissions::from_mode(0o400))?;
            }
        }
        let mut around: Vec<_> = items
            .iter()
            .filter_map(|item| {
                let folder = item.place.parent()?;
                let about = folder.metadata().ok()?;
                Some((folder.to_path_buf(), (about.mtime(), about.mtime_nsec())))
            })
            .collect();
        around.dedup();
        write_list(
            folder,
            &List {
                items,
                around,
                private,
                after: Vec::new(),
            },
        )
    }

    /// Everything under these paths, or `None` when that is too much.
    fn look(&self, targets: &[PathBuf]) -> Option<Vec<Item>> {
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        let mut bytes = 0;
        let mut left: Vec<PathBuf> = targets.iter().rev().cloned().collect();
        while let Some(path) = left.pop() {
            if !seen.insert(path.clone()) || path.starts_with(&self.root) {
                continue;
            }
            let Ok(about) = path.symlink_metadata() else {
                continue;
            };
            let kind = if about.is_dir() {
                let inside = fs::read_dir(&path).into_iter().flatten().flatten();
                left.extend(inside.map(|entry| entry.path()));
                Kind::Folder
            } else if about.is_symlink() {
                Kind::Link(fs::read_link(&path).ok()?)
            } else if about.is_file() {
                Kind::File(items.len())
            } else {
                // A pipe or a socket holds nothing.
                continue;
            };
            let item = Item {
                place: path,
                kind,
                mode: about.mode() & 0o7777,
                size: about.len(),
                changed: (about.mtime(), about.mtime_nsec()),
                touched: (about.ctime(), about.ctime_nsec()),
            };
            bytes += item.weight();
            items.push(item);
            if bytes > self.limits.job || items.len() > self.limits.files {
                return None;
            }
        }
        Some(items)
    }

    /// After the job: keep the copies of what changed or went, and let the
    /// rest go. `moved` is what only got another name or place, which goes
    /// back by moving. Returns whether anything is left to put back.
    pub fn settle(&self, name: &str, moved: &[(PathBuf, PathBuf)]) -> bool {
        let folder = self.root.join(name);
        let Some(mut list) = read_list(&folder) else {
            return false;
        };
        let went_along = |place: &Path| {
            moved.iter().find_map(|(old, new)| {
                let inside = place.strip_prefix(old).ok()?;
                Some(match inside.as_os_str().is_empty() {
                    true => new.clone(),
                    false => new.join(inside),
                })
            })
        };
        let mut let_go = Vec::new();
        list.items.retain(|item| {
            let same =
                |place: &Path| item.is_as_it_was(place) && item.holds_the_same(place, &folder);
            let fine = same(&item.place) || went_along(&item.place).is_some_and(|new| same(&new));
            if let (true, Kind::File(number)) = (fine, &item.kind) {
                let_go.push(*number);
            }
            !fine
        });
        if list.items.is_empty() {
            let _ = remove(&folder);
            return false;
        }
        for item in &list.items {
            if let Ok(now) = item.place.symlink_metadata() {
                let changed = (now.mtime(), now.mtime_nsec());
                list.after.push((item.place.clone(), now.len(), changed));
            }
        }
        unlock(&folder);
        if write_list(&folder, &list).is_ok() {
            for number in let_go {
                let _ = fs::remove_file(folder.join(number.to_string()));
            }
        }
        lock(&folder);
        true
    }

    /// Put every file back as it was. Nothing that is there now is lost: what
    /// changed since the job is kept beside it.
    pub fn put_back(&self, name: &str) -> Result<Back, String> {
        let folder = self.root.join(name);
        let list = read_list(&folder).ok_or("that copy is gone, because it was too old")?;
        let mut back = Back::default();
        // A folder comes before what is in it.
        let mut items: Vec<&Item> = list.items.iter().collect();
        items.sort_by_key(|item| item.place.components().count());
        for item in &items {
            if item.is_as_it_was(&item.place) && item.holds_the_same(&item.place, &folder) {
                continue;
            }
            if let Ok(now) = item.place.symlink_metadata() {
                let as_left = list.after.iter().any(|(place, size, changed)| {
                    *place == item.place
                        && *size == now.len()
                        && *changed == (now.mtime(), now.mtime_nsec())
                });
                if item.kind == Kind::Folder && now.is_dir() {
                    let _ = fs::set_permissions(&item.place, Permissions::from_mode(item.mode));
                    continue;
                }
                if !as_left {
                    let beside = beside(&item.place);
                    fs::rename(&item.place, &beside).map_err(|e| e.to_string())?;
                    back.beside.push(beside);
                }
            }
            item.restore(&folder).map_err(|e| {
                t!(
                    "copies.didnt_come_back",
                    place = paths::friendly(&item.place),
                    e = e
                )
            })?;
            back.files += usize::from(item.kind != Kind::Folder);
        }
        // Last, because putting a file in a folder changes its date.
        for item in items.iter().rev().filter(|i| i.kind == Kind::Folder) {
            let _ = fs::set_permissions(&item.place, Permissions::from_mode(item.mode));
            set_date(&item.place, item.changed);
        }
        if back.beside.is_empty() {
            for (place, changed) in &list.around {
                set_date(place, *changed);
            }
        }
        let _ = remove(&folder);
        Ok(back)
    }

    pub fn has(&self, name: &str) -> bool {
        self.root.join(name).join(LIST).exists()
    }

    /// How many files a copy would bring back.
    pub fn files_in(&self, name: &str) -> usize {
        read_list(&self.root.join(name)).map_or(0, |list| {
            let files = list.items.iter().filter(|i| i.kind != Kind::Folder);
            files.count()
        })
    }

    /// Copies from a private chat go with it.
    pub fn forget_private(&self) {
        for (name, _) in self.all() {
            let folder = self.root.join(name);
            if read_list(&folder).is_none_or(|list| list.private) {
                let _ = remove(&folder);
            }
        }
    }

    /// Whether this is the folder of copies, something in it, or a folder that
    /// holds it. Nothing that Paco comes up with may touch those.
    /// Whether every one of these is in this copy.
    pub fn hold(&self, name: &str, places: &[PathBuf]) -> bool {
        read_list(&self.root.join(name)).is_some_and(|list| {
            places
                .iter()
                .all(|place| list.items.iter().any(|item| item.place == *place))
        })
    }

    /// Each copy with its size, the oldest first.
    fn all(&self) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let size = fs::read_dir(entry.path())
                    .ok()?
                    .flatten()
                    .filter(|file| file.file_name() != LIST)
                    .filter_map(|file| Some(file.metadata().ok()?.len()))
                    .sum();
                Some((entry.file_name().into_string().ok()?, size))
            })
            .collect();
        all.sort();
        all
    }

    /// Let the oldest go: past their age, or to make room for this much.
    fn make_room(&self, bytes: u64) {
        let all = self.all();
        let mut total: u64 = all.iter().map(|(_, size)| size).sum();
        let oldest = now_ms().saturating_sub(self.limits.age.as_millis());
        for (name, size) in all {
            let made: u128 = name
                .split('-')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            if made >= oldest && total + bytes <= self.limits.all {
                break;
            }
            if remove(&self.root.join(&name)).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }

    fn new_name(&self) -> String {
        let now = now_ms();
        (0..)
            .map(|n| format!("{now:014}-{n}"))
            .find(|name| !self.root.join(name).exists())
            .unwrap_or_default()
    }
}

impl Item {
    fn weight(&self) -> u64 {
        match self.kind {
            Kind::File(_) => self.size,
            _ => 0,
        }
    }

    fn is_as_it_was(&self, place: &Path) -> bool {
        let Ok(now) = place.symlink_metadata() else {
            return false;
        };
        if now.mode() & 0o7777 != self.mode {
            return false;
        }
        match &self.kind {
            Kind::Folder => now.is_dir(),
            Kind::Link(to) => fs::read_link(place).is_ok_and(|t| t == *to),
            Kind::File(_) => {
                now.is_file()
                    && now.len() == self.size
                    && (now.mtime(), now.mtime_nsec()) == self.changed
            }
        }
    }

    /// Something about a file can change and leave its size and its date.
    fn holds_the_same(&self, place: &Path, folder: &Path) -> bool {
        let Kind::File(number) = self.kind else {
            return true;
        };
        let untouched = place
            .symlink_metadata()
            .is_ok_and(|now| (now.ctime(), now.ctime_nsec()) == self.touched);
        untouched
            || fs::read(place)
                .ok()
                .zip(fs::read(folder.join(number.to_string())).ok())
                .is_some_and(|(now, was)| now == was)
    }

    fn restore(&self, folder: &Path) -> std::io::Result<()> {
        if let Some(parent) = self.place.parent() {
            fs::create_dir_all(parent)?;
        }
        match &self.kind {
            Kind::Folder => {
                if self.place.symlink_metadata().is_ok() {
                    fs::remove_file(&self.place)?;
                }
                fs::create_dir_all(&self.place)?;
                // Open until everything is in it.
                fs::set_permissions(&self.place, Permissions::from_mode(self.mode | 0o700))
            }
            Kind::Link(to) => {
                if self.place.symlink_metadata().is_ok() {
                    fs::remove_file(&self.place)?;
                }
                symlink(to, &self.place)
            }
            Kind::File(number) => {
                // Whole or not at all: beside it first, then in its place.
                let new = beside(&self.place);
                fs::copy(folder.join(number.to_string()), &new)?;
                fs::set_permissions(&new, Permissions::from_mode(self.mode | 0o200))?;
                set_date(&new, self.changed);
                fs::set_permissions(&new, Permissions::from_mode(self.mode))?;
                fs::rename(&new, &self.place)
            }
        }
    }
}

/// A free name next to a file: "notes (newer).txt".
fn beside(place: &Path) -> PathBuf {
    let stem = place.file_stem().unwrap_or_default().to_string_lossy();
    let ending = place
        .extension()
        .map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    (1..)
        .map(|n| match n {
            1 => t!("copies.newer", stem = stem, ending = ending),
            n => t!("copies.newer_2", stem = stem, number = n, ending = ending),
        })
        .map(|name| place.with_file_name(name))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| place.to_path_buf())
}

fn set_date(place: &Path, (seconds, nanos): (i64, i64)) {
    let when = Duration::new(
        u64::try_from(seconds).unwrap_or(0),
        u32::try_from(nanos).unwrap_or(0),
    );
    if let Ok(file) = fs::File::open(place) {
        let _ = file.set_modified(UNIX_EPOCH + when);
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis())
}

fn free_at(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|f| f.exists())?;
    free_bytes(there)
}

fn read_list(folder: &Path) -> Option<List> {
    let text = fs::read_to_string(folder.join(LIST)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_list(folder: &Path, list: &List) -> std::io::Result<()> {
    let text = serde_json::to_string(list).map_err(std::io::Error::other)?;
    let new = folder.join("list.new");
    fs::write(&new, text)?;
    fs::set_permissions(&new, Permissions::from_mode(0o600))?;
    fs::rename(new, folder.join(LIST))
}

/// Closed to writing, so that a stray `rm -rf` can't take a copy along.
fn lock(folder: &Path) {
    let _ = fs::set_permissions(folder, Permissions::from_mode(0o500));
}

fn unlock(folder: &Path) {
    let _ = fs::set_permissions(folder, Permissions::from_mode(0o700));
}

fn remove(folder: &Path) -> std::io::Result<()> {
    unlock(folder);
    fs::remove_dir_all(folder)
}

/// What a command touches: each path it names, with its stars filled in.
pub fn targets(commands: &[String], cwd: &Path, home: &Path) -> Targets {
    let mut found = Targets {
        sure: true,
        ..Targets::default()
    };
    let mut here = cwd.to_path_buf();
    for command in commands {
        match lexer::parse(command) {
            Ok(script) => read_into(&script, &mut here, &mut found),
            Err(_) => found.sure = false,
        }
    }
    if !found.sure {
        // It works somewhere in here, so all of it counts. Not the whole home
        // folder: other programs write in there all the time.
        found.wide = home.starts_with(&here);
        found.paths.push(here.clone());
    }
    found.paths = found
        .paths
        .iter()
        .filter_map(|p| {
            let folder = p.parent()?.canonicalize().ok()?;
            Some(
                p.file_name()
                    .map_or(folder.clone(), |name| folder.join(name)),
            )
        })
        .collect();
    found.paths.sort();
    found.paths.dedup();
    // What is inside another one is copied with it.
    let all = found.paths.clone();
    found
        .paths
        .retain(|p| !all.iter().any(|other| other != p && p.starts_with(other)));
    found
}

/// Programs that change something, but not the files someone has.
const NOT_FILES: &[&str] = &[
    "apt",
    "apt-get",
    "bluetoothctl",
    "dconf",
    "dpkg",
    "flatpak",
    "gsettings",
    "halt",
    "hostnamectl",
    "kill",
    "killall",
    "localectl",
    "loginctl",
    "mkdir",
    "nmcli",
    "notify-send",
    "ollama",
    "pactl",
    "passwd",
    "pkill",
    "poweroff",
    "reboot",
    "service",
    "shutdown",
    "snap",
    "systemctl",
    "timedatectl",
    "wpctl",
    "xdg-open",
    // Whoever says this wants it gone.
    "shred",
];

fn read_into(script: &Script, here: &mut PathBuf, found: &mut Targets) {
    found.sure &= !script.defines_function;
    for inner in &script.substitutions {
        match lexer::parse(inner) {
            Ok(script) => read_into(&script, &mut here.clone(), found),
            Err(_) => found.sure = false,
        }
    }
    for command in &script.commands {
        for redirect in &command.redirects {
            if !redirect.target.text.starts_with("/dev/") {
                found.name(&redirect.target, here);
            }
        }
        one_into(&command.words, here, found);
    }
}

fn one_into(words: &[Word], here: &mut PathBuf, found: &mut Targets) {
    let Some(first) = words.first() else {
        return;
    };
    if let Some(off) = unwrap::off(words) {
        // What is handed over by a pipe has no name here.
        if off.by == "xargs" && !only_looks(words) {
            return found.cant_tell();
        }
        let mut there = here.clone();
        if let Some(folder) = &off.folder {
            match filled(folder, here).as_deref() {
                Some([only]) => there = only.clone(),
                _ => return found.cant_tell(),
            }
        }
        return match off.inside {
            Inside::Words(inner) => one_into(&inner, &mut there, found),
            Inside::Text(line) => match lexer::parse(&line) {
                Ok(script) => read_into(&script, &mut there, found),
                Err(_) => found.cant_tell(),
            },
        };
    }
    let args = &words[1..];
    let name = unwrap::name_of(first);
    let plain = || args.iter().filter(|w| !w.text.starts_with('-'));
    match name {
        _ if first.expands => found.sure = false,
        "cd" => match plain().next() {
            Some(to) => match filled(to, here).as_deref() {
                Some([only]) => *here = only.clone(),
                _ => found.sure = false,
            },
            None => found.sure = false,
        },
        shell if unwrap::SHELLS.contains(&shell) => {
            match unwrap::line_for_a_shell(args).map(|line| lexer::parse(&line.text)) {
                Some(Ok(script)) => read_into(&script, &mut here.clone(), found),
                _ => found.sure = false,
            }
        }
        "rm" | "rmdir" | "unlink" | "truncate" | "tee" | "touch" | "chmod" | "chown" | "chgrp" => {
            plain().for_each(|word| found.name(word, here))
        }
        // Its script is no file, so it isn't there to be copied.
        "sed" => {
            if args
                .iter()
                .any(|w| w.text.starts_with("-i") || w.text.starts_with("--in-place"))
            {
                plain().skip(1).for_each(|word| found.name(word, here));
            } else if !only_looks(words) {
                found.cant_tell();
            }
        }
        "dd" => {
            for word in args {
                if let Some(to) = word.text.strip_prefix("of=") {
                    let expands = word.expands;
                    let text = to.to_string();
                    found.name(&Word { text, expands }, here);
                }
            }
        }
        "mv" | "cp" | "ln" | "install" => match with_target(args) {
            Some((from, to)) => {
                if name == "mv" {
                    let from = from.iter().filter_map(|word| filled(word, here)).flatten();
                    found.moved.extend(from);
                }
                found.lands(&from, &to, here)
            }
            None => found.cant_tell(),
        },
        "gio" => match args.first().map(|w| w.text.as_str()) {
            // To the trash, where it stays as it is.
            Some("trash") => {
                let from = plain().skip(1).filter_map(|word| filled(word, here));
                found.moved.extend(from.flatten());
            }
            Some("remove") => plain().skip(1).for_each(|word| found.name(word, here)),
            Some("copy" | "move" | "save" | "rename") => found.cant_tell(),
            _ => {}
        },
        "find" if !only_looks(words) => {
            let writes = args
                .iter()
                .any(|w| w.text.starts_with("-fprint") || w.text == "-fls");
            let folders: Vec<&Word> = args
                .iter()
                .take_while(|w| !w.text.starts_with(['-', '(', '!']))
                .collect();
            folders.iter().for_each(|word| found.name(word, here));
            if folders.is_empty() {
                found.paths.push(here.clone());
            }
            if writes || starts_the_unknown(args) {
                found.cant_tell();
            }
        }
        _ if NOT_FILES.contains(&name) || only_looks(words) => {}
        _ => {
            let text: Vec<String> = words.iter().map(unwrap::as_written).collect();
            let rating = assess(&text.join(" "));
            // `ping` goes on for ever, and changes nothing.
            if rating.risk <= Risk::Build || harmless::only_looks(name, args) == Some(true) {
                return;
            }
            // Unpacking, syncing and the like write over files whose names
            // stand nowhere. A program nobody knows works somewhere in here.
            match rating.unsure && !rating.is_destructive() {
                true => found.sure = false,
                false => found.cant_tell(),
            }
        }
    }
}

fn only_looks(words: &[Word]) -> bool {
    let text: Vec<String> = words.iter().map(unwrap::as_written).collect();
    assess(&text.join(" ")).risk <= Risk::ReadOnly
}

/// `find . -exec python3 x.py {}`
fn starts_the_unknown(args: &[Word]) -> bool {
    args.iter().enumerate().any(|(at, word)| {
        if !["-exec", "-execdir", "-ok", "-okdir"].contains(&word.text.as_str()) {
            return false;
        }
        let inner: Vec<String> = args[at + 1..]
            .iter()
            .take_while(|w| w.text != ";" && w.text != "+")
            .map(unwrap::as_written)
            .collect();
        let rating = assess(&inner.join(" "));
        rating.unsure || rating.sudo || rating.leaves
    })
}

/// What goes, and where to. `-t box a b` says it the other way round.
fn with_target(args: &[Word]) -> Option<(Vec<Word>, Word)> {
    let (mut files, mut to) = (Vec::new(), None);
    let mut only_files = false;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let text = word.text.as_str();
        if only_files || !text.starts_with('-') || text == "-" {
            files.push(word.clone());
            continue;
        }
        let glued = |value: &str| Word {
            text: value.to_string(),
            expands: word.expands || value.starts_with('~'),
        };
        match text {
            "--" => only_files = true,
            "--target-directory" => to = Some(words.next()?.clone()),
            _ if text.starts_with("--target-directory=") => {
                to = Some(glued(&text["--target-directory=".len()..]))
            }
            "--suffix" | "-S" => {
                words.next()?;
            }
            long if long.starts_with("--") => {
                // `--targ x`
                if long.starts_with("--t") {
                    return None;
                }
            }
            short => {
                if let Some(at) = short.find('t') {
                    to = Some(match &short[at + 1..] {
                        "" => words.next()?.clone(),
                        value => glued(value),
                    });
                }
            }
        }
    }
    let to = match to {
        Some(to) => to,
        None => files.pop()?,
    };
    Some((files, to))
}

impl Targets {
    /// What changes, goes or moves.
    pub fn all(&self) -> Vec<PathBuf> {
        self.paths.iter().chain(&self.moved).cloned().collect()
    }

    fn name(&mut self, word: &Word, here: &Path) {
        self.files = true;
        match filled(word, here) {
            Some(paths) => self.paths.extend(paths),
            None => self.cant_tell(),
        }
    }

    fn cant_tell(&mut self) {
        self.sure = false;
        self.unnamed = true;
    }

    /// Copying and moving only lose what was at the other end.
    fn lands(&mut self, from: &[Word], to: &Word, here: &Path) {
        self.files = true;
        let to = match filled(to, here).as_deref() {
            Some([only]) => only.clone(),
            _ => return self.cant_tell(),
        };
        if !to.is_dir() {
            self.paths.push(to);
            return;
        }
        for word in from {
            // `box/.` is what is in the box, and lands right there.
            let text = word.text.as_str();
            if text == "." || text.ends_with("/.") || text == ".." || text.ends_with("/..") {
                let inside = filled(word, here).and_then(|paths| {
                    let all = fs::read_dir(paths.first()?).ok()?;
                    all.map(|one| Some(to.join(one.ok()?.file_name())))
                        .collect()
                });
                match inside {
                    Some(inside) => self.paths.extend::<Vec<PathBuf>>(inside),
                    None => self.cant_tell(),
                }
                continue;
            }
            match filled(word, here) {
                Some(paths) => self
                    .paths
                    .extend(paths.iter().filter_map(|p| Some(to.join(p.file_name()?)))),
                None => self.cant_tell(),
            }
        }
    }
}

/// The paths a word stands for, or `None` when only Bash can tell.
fn filled(word: &Word, here: &Path) -> Option<Vec<PathBuf>> {
    let at = here.join(paths::expand_home(&word.text));
    if !word.expands
        || !at
            .to_string_lossy()
            .contains(['*', '?', '[', '{', '$', '`'])
    {
        return Some(vec![at]);
    }
    let folder = at.parent()?;
    if folder
        .to_string_lossy()
        .contains(['*', '?', '[', '{', '$', '`'])
    {
        return None;
    }
    // Nothing that fits means that nothing is touched.
    match at
        .file_name()?
        .to_str()?
        .contains(['?', '[', '{', '$', '`'])
    {
        true => None,
        false => Some(starred(&at).unwrap_or_default()),
    }
}

/// The files that `*.txt` stands for.
pub(crate) fn starred(at: &Path) -> Option<Vec<PathBuf>> {
    let form = at.file_name()?.to_str()?;
    if form.contains(['?', '[', '{', '$']) || !form.contains('*') {
        return None;
    }
    let parts: Vec<&str> = form.split('*').collect();
    let fits = |name: &str| {
        let (first, rest) = (parts[0], &parts[1..]);
        let Some(mut left) = name.strip_prefix(first) else {
            return false;
        };
        let (last, between) = rest.split_last().unwrap_or((&"", &[]));
        for part in between {
            match left.find(part) {
                Some(found) => left = &left[found + part.len()..],
                None => return false,
            }
        }
        left.ends_with(last)
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(at.parent()?)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| fits(name) && (!name.starts_with('.') || form.starts_with('.')))
        .map(|name| at.with_file_name(name))
        .collect();
    found.sort();
    (!found.is_empty()).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::exec::witness::Witness;
    use std::process::Command;

    struct Place {
        dir: tempfile::TempDir,
        home: PathBuf,
        copies: Copies,
    }

    impl Place {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().canonicalize().unwrap().join("home");
            let place = Self {
                copies: Copies::at(home.join(".data/copies")),
                home,
                dir,
            };
            fs::create_dir_all(place.home.join("shop/plans/old")).unwrap();
            for (name, text) in [
                ("shop/prices.csv", "wool,4\n"),
                ("shop/plans/spring.txt", "paint the door"),
                ("shop/plans/old/winter.txt", "fix the roof"),
            ] {
                fs::write(place.home.join(name), text).unwrap();
            }
            place.sh(
                "chmod 640 shop/prices.csv; touch -d 2020-02-02 shop/plans/spring.txt; \
                      ln -s plans/spring.txt shop/now; chmod 750 shop/plans",
            );
            place
        }

        fn sh(&self, command: &str) {
            let mut bash = Command::new("bash");
            bash.args(["-c", command]).current_dir(&self.home);
            assert!(bash.status().unwrap().success(), "{command}");
        }

        /// Everything about every file in the shop.
        fn looks(&self) -> String {
            let command = "find shop \\( -type l -printf '%p %y %l\\n' -o -printf '%p %y %m %T@\\n' \\) | sort; \
                           find shop -type f | sort | xargs cat";
            let mut bash = Command::new("bash");
            let out = bash.args(["-c", command]).current_dir(&self.home).output();
            String::from_utf8(out.unwrap().stdout).unwrap()
        }

        fn keep(&self, command: &str) -> Result<Option<String>, Without> {
            let targets = targets(&[command.to_string()], &self.home, &self.home);
            self.copies.keep(&targets, false)
        }
    }

    /// A job goes wrong in many ways, and everything is exactly as it was.
    #[test]
    fn whatever_was_wrecked_comes_back_exactly() {
        for command in [
            "rm -rf shop",
            "rm shop/prices.csv shop/now",
            "echo wrong > shop/prices.csv",
            "echo more >> shop/plans/spring.txt",
            "sed -i 's/wool/tin/' shop/prices.csv",
            "chmod 000 shop/prices.csv",
            "cp shop/prices.csv shop/plans/spring.txt",
            "truncate -s 0 shop/*.csv",
            "find shop -name '*.txt' -delete",
            "cd shop && rm -r plans",
            "cd shop && for f in *.csv; do echo x > \"$f\"; done",
            // The same size and the same date.
            "cd shop && echo tine,4 > a && touch -r prices.csv a && cat a > prices.csv && \
             touch -r a prices.csv && rm a",
        ] {
            let place = Place::new();
            let before = place.looks();
            let name = place.keep(command).unwrap().expect(command);
            place.sh(command);
            assert_ne!(place.looks(), before, "{command}");
            assert!(place.copies.settle(&name, &[]), "{command}");
            place.copies.put_back(&name).unwrap();
            assert_eq!(place.looks(), before, "{command}");
            assert!(!place.copies.has(&name));
        }
    }

    #[test]
    fn only_what_changed_is_kept() {
        let place = Place::new();
        let name = place.keep("sed -i s/door/gate/ shop/plans/spring.txt shop/prices.csv");
        let name = name.unwrap().unwrap();
        place.sh("sed -i s/door/gate/ shop/plans/spring.txt");
        assert!(place.copies.settle(&name, &[]));
        assert_eq!(place.copies.files_in(&name), 1);
        // Nothing at all changed.
        let name = place.keep("rm shop/prices.csv").unwrap().unwrap();
        assert!(!place.copies.settle(&name, &[]));
        assert!(!place.copies.has(&name));
    }

    /// Work that was done after the job is never thrown away.
    #[test]
    fn what_was_written_since_is_put_beside_it() {
        let place = Place::new();
        let command = "echo wrong > shop/prices.csv";
        let name = place.keep(command).unwrap().unwrap();
        place.sh(command);
        place.copies.settle(&name, &[]);
        place.sh("echo 'my own new list' > shop/prices.csv");
        let back = place.copies.put_back(&name).unwrap();
        let newer = place.home.join("shop/prices (newer).csv");
        assert_eq!(back.beside, std::slice::from_ref(&newer));
        assert_eq!(fs::read_to_string(newer).unwrap(), "my own new list\n");
        let was = fs::read_to_string(place.home.join("shop/prices.csv"));
        assert_eq!(was.unwrap(), "wool,4\n");
    }

    #[test]
    fn says_when_it_is_too_much_or_not_to_be_known() {
        let mut place = Place::new();
        place.copies.limits.job = 10;
        assert_eq!(place.keep("rm -r shop"), Err(Without::TooBig));
        assert_eq!(place.keep("python3 tidy.py"), Err(Without::Unknown));
        assert_eq!(place.keep("cd shop && make clean"), Err(Without::Unknown));
        // Nothing there to lose, or nothing of theirs.
        for command in [
            "mkdir new",
            "echo hi > new.txt",
            "cp shop/now a.txt",
            "pkill vlc",
        ] {
            assert_eq!(place.keep(command), Ok(None), "{command}");
        }
    }

    #[test]
    fn old_ones_make_room_and_private_ones_go() {
        let mut place = Place::new();
        place.copies.limits.all = 20;
        let first = place.keep("rm -r shop").unwrap().unwrap();
        std::thread::sleep(Duration::from_millis(3));
        let second = place.keep("rm -r shop").unwrap().unwrap();
        assert!(!place.copies.has(&first) && place.copies.has(&second));
        let targets = targets(&["rm -r shop".into()], &place.home, &place.home);
        place.copies.limits.all = 1_000_000;
        let private = place.copies.keep(&targets, true).unwrap().unwrap();
        place.copies.forget_private();
        assert!(!place.copies.has(&private) && place.copies.has(&second));
        drop(place.dir);
    }

    #[test]
    fn nothing_reaches_the_copies() {
        let place = Place::new();
        let name = place.keep("rm -r shop").unwrap().unwrap();
        let of = |path: &str| {
            let command = format!("rm -r {}", place.home.join(path).display());
            let reach = Reach::of(&[command], &place.home, &place.home);
            place.copies.are_touched_by(&reach)
        };
        assert!(of(".data") && of(".data/copies") && of(&format!(".data/copies/{name}/0")));
        assert!(of("shop/../.data"));
        assert!(!of("shop") && !of(".data/other"));
        let about = place.home.join(".data/copies").metadata().unwrap();
        assert_eq!(about.mode() & 0o777, 0o700);
    }

    /// Every way to lay one file over another, run for real in a folder of its
    /// own: what is promised back comes back, and "nothing to lose" is true.
    #[test]
    fn a_promise_to_bring_it_back_is_kept() {
        let (mut broken, mut unsure) = (Vec::new(), Vec::new());
        let all = include_str!("../../../tests/overwrites.tsv");
        for line in all.lines().filter(|line| !line.starts_with('#')) {
            let place = Place::new();
            place.sh("cd shop && mkdir box && echo tin,9 > box/prices.csv && \
                 tar -cf box/old.tar -C box prices.csv && echo m > box/more && \
                 gzip -k box/more && echo fresh > box/more && \
                 printf -- '--- a\n+++ b\n@@ -1 +1 @@\n-wool,4\n+silk,4\n' > box/fix.patch");
            // Of what was there: where it is, and what is in it.
            let old = |place: &Place| {
                let shop = place.home.join("shop");
                [
                    "prices.csv",
                    "plans/spring.txt",
                    "plans/old/winter.txt",
                    "box/prices.csv",
                    "box/old.tar",
                    "box/more",
                    "box/more.gz",
                    "box/fix.patch",
                ]
                .map(|name| {
                    let mode = fs::symlink_metadata(shop.join(name)).map(|m| m.mode());
                    (name, fs::read(shop.join(name)).ok(), mode.ok())
                })
            };
            let before = old(&place);
            let command = format!("cd shop && {line}");
            let targets = targets(std::slice::from_ref(&command), &place.home, &place.home);
            let promise = place.copies.would_keep(&targets);
            let witness = Witness::of(&command, &place.home, &place.home, &targets.all());
            let kept = place.copies.keep(&targets, false).ok().flatten();
            // The pretend administrator is nobody else.
            let run = format!("sudo() {{ \"$@\"; }}; {command}");
            let mut bash = Command::new("bash");
            bash.args(["-c", &run]).current_dir(&place.home);
            let _ = bash.output().unwrap();
            let same = old(&place) == before;
            match promise {
                Err(_) => unsure.push(line),
                Ok(false) if same => {}
                Ok(false) => broken.push(format!("nothing to lose? {line}")),
                Ok(true) => {
                    let Some(name) = kept else {
                        broken.push(format!("no copy: {line}"));
                        continue;
                    };
                    let traces = witness.and_then(|w| w.after());
                    let moved = traces.as_ref().map_or(Vec::new(), |t| t.moved.clone());
                    let settled = place.copies.settle(&name, &moved);
                    for back in traces.iter().flat_map(|t| t.moves_back()) {
                        place.sh(&back.replace("gio trash --", "rm -r --"));
                    }
                    if settled {
                        let _ = place.copies.put_back(&name);
                    }
                    if old(&place) != before {
                        broken.push(format!(
                            "not all came back: {line} {:?} {settled} {traces:?}",
                            targets.paths
                        ));
                    }
                }
            }
        }
        println!("{} that can't be told: {unsure:#?}", unsure.len());
        assert!(broken.is_empty(), "{}: {broken:#?}", broken.len());
    }
}
