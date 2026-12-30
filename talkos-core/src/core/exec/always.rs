//! "Yes, and don't ask again": what the user allowed once and for all.
//!
//! A yes covers what was shown and no more. A few things are allowed by their
//! kind, because the kind says all of it to anyone: installing programs, or
//! changing the text size. A program that can do anything, such as
//! `gsettings`, `systemctl` or `docker`, is no kind. Its command is only ever
//! allowed as exactly the same text, and so is everything that isn't on the
//! list here. Losing data is only allowed when the user typed it: a model that
//! comes up with the same words still has to ask.

use super::consent::Author;
use super::lexer;
use super::package_work;
use super::safety;
use crate::core::desktop::{preferences, PowerAction};
use crate::core::keep;
use crate::t;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// The kinds that say what they cover, and the key of the words for them.
const KINDS: &[(&str, &str)] = &[
    ("sudo apt install", "always.installing"),
    ("sudo apt-get install", "always.installing"),
    ("sudo apt update", "always.looking_for_updates"),
    ("sudo apt-get update", "always.looking_for_updates"),
    ("sudo apt upgrade", "always.updating"),
    ("sudo apt-get upgrade", "always.updating"),
    ("sudo snap refresh", "always.updating"),
    ("flatpak update", "always.updating"),
    ("sudo /usr/lib/talkos/snapshot make", "always.snapshots"),
    ("sudo snap install", "always.installing"),
    ("snap install", "always.installing"),
    ("flatpak install", "always.installing"),
    ("cp", "always.copying"),
    ("mv", "always.moving"),
    ("mkdir", "always.making_folders"),
    ("touch", "always.making_files"),
    ("gio trash", "always.trashing"),
    ("git add", "always.git_add"),
    ("git commit", "always.git_commit"),
];

/// All that a "don't ask again" could be about.
pub fn every_kind() -> Vec<Allowed> {
    let kinds = KINDS
        .iter()
        .map(|(kind, _)| Allowed::Kind((*kind).to_string()));
    kinds.collect()
}

/// What "Yes, always" to an update stands for, whatever there is to update.
pub fn updates() -> BTreeSet<Allowed> {
    const UPDATES: &[&str] = &[
        "always.looking_for_updates",
        "always.updating",
        "always.snapshots",
    ];
    let kinds = KINDS.iter().filter(|(_, about)| UPDATES.contains(about));
    kinds
        .map(|(kind, _)| Allowed::Kind((*kind).to_string()))
        .collect()
}

/// Work on files. It counts only for files the user sees: what starts with a
/// dot can start programs or hold passwords.
const ON_FILES: &[&str] = &["cp", "mv", "mkdir", "touch", "gio trash"];

/// Options that change nothing about what the kind says.
const PLAIN_OPTIONS: &[&str] = &[
    "-y",
    "--yes",
    "-q",
    "-qq",
    "--quiet",
    "-v",
    "--verbose",
    "-n",
    "--no-clobber",
    "-r",
    "-R",
    "-a",
    "-p",
    "--parents",
    "--no-install-recommends",
    "-m",
    "-i",
    "--",
];

/// The same for programs that come and get newer.
const PACKAGE_OPTIONS: &[&str] = &[
    "-y",
    "--yes",
    "-q",
    "-qq",
    "--quiet",
    "-v",
    "--verbose",
    "--no-install-recommends",
    "--noninteractive",
];

/// How the desktop looks and feels. What locks the screen, starts programs or
/// goes through the network is not in here, and stays word for word.
const LOOKS: &[&str] = &[
    "org.gnome.desktop.interface",
    "org.gnome.desktop.background",
    "org.gnome.desktop.sound",
    "org.gnome.desktop.wm.preferences",
    "org.gnome.desktop.peripherals.mouse",
    "org.gnome.desktop.peripherals.touchpad",
    "org.gnome.mutter",
    "org.gnome.shell.extensions.dash-to-dock",
    "org.gnome.shell.extensions.ding",
    "org.gnome.settings-daemon.plugins.color",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allowed {
    Kind(String),
    Exactly(String),
    /// Logging out, a restart or shutting down, each with a yes of its own.
    Going(String),
}

/// The ways for the computer to go away that can stop asking, and the key of
/// the words for them.
const GOING: &[(PowerAction, &str, &str)] = &[
    (PowerAction::LogOut, "log out", "always.logging_out"),
    (PowerAction::Restart, "restart", "always.restarting"),
    (PowerAction::ShutDown, "shut down", "always.shutting_down"),
];

/// Its place on the list. `None` for what always asks.
pub fn going(action: PowerAction) -> Option<Allowed> {
    let found = GOING.iter().find(|(one, _, _)| *one == action);
    found.map(|(_, name, _)| Allowed::Going((*name).to_string()))
}

impl Allowed {
    /// What it covers, for someone who never typed a command: "I won't ask
    /// again before installing programs."
    pub fn in_words(&self) -> String {
        match self {
            Allowed::Kind(kind) => words_for(kind)
                .unwrap_or_else(|| t!("always.commands_with", program = program_of(kind))),
            Allowed::Exactly(_) => t!("always.this_exact_command").to_string(),
            Allowed::Going(name) => {
                let found = GOING.iter().find(|(_, one, _)| one == name);
                found.map_or(name.clone(), |(_, _, key)| {
                    crate::core::lang::text(key).to_string()
                })
            }
        }
    }

    /// The same for a list, where "this" says nothing.
    pub fn in_a_list(&self) -> String {
        match self {
            Allowed::Kind(kind) => t!("always.with", words = self.in_words(), kind = kind),
            Allowed::Exactly(command) => t!("always.only", command = command),
            Allowed::Going(_) => self.in_words(),
        }
    }
}

fn words_for(kind: &str) -> Option<String> {
    if let Some((_, key)) = KINDS.iter().find(|(name, _)| *name == kind) {
        return Some(crate::core::lang::text(key).to_string());
    }
    let mut words = kind.strip_prefix("gsettings set ")?.split(' ');
    let (schema, key) = (words.next()?, words.next()?);
    let name = LOOKS
        .contains(&schema)
        .then(|| preferences::name_of(schema, key))??;
    Some(t!("always.setting", name = name))
}

fn program_of(kind: &str) -> &str {
    let kind = kind.strip_prefix("sudo ").unwrap_or(kind);
    kind.split(' ').next().unwrap_or(kind)
}

/// Where a command is about to run.
#[derive(Debug, Clone, Copy)]
pub struct Spot<'a> {
    pub folder: &'a Path,
    pub home: &'a Path,
    /// Nothing gets lost: there will be a copy of what is written over. Without
    /// that, a kind of work on files covers nothing.
    pub kept: bool,
}

/// What "don't ask again" would mean for these commands, run in this folder.
/// `None` when they always ask.
pub fn meaning(commands: &[String], author: Author, place: &Spot) -> Option<BTreeSet<Allowed>> {
    let folder = place.folder;
    let mut all = BTreeSet::new();
    let mut folder = folder.to_path_buf();
    for command in commands {
        // Each command runs where the ones before it went.
        if let Some(to) = goes_to(command) {
            folder = folder.join(to?);
            continue;
        }
        let rating = safety::assess(command);
        if rating.is_forbidden() || rating.is_destructive() && !may_be_lost(&rating, author) {
            return None;
        }
        if !rating.needs_confirmation() {
            continue;
        }
        // A program that nobody knows could do anything. This one is known.
        let unsure = rating.unsure && !is_one_before_updates(command);
        let kinds = (!rating.is_destructive() && !rating.leaves && !unsure)
            .then(|| kinds(command, &folder, place.home))
            .flatten()
            .filter(|kinds| {
                let on_files = kinds.iter().any(|k| ON_FILES.contains(&k.as_str()));
                !on_files || place.kept && in_plain_sight(&folder, &folder, place.home)
            });
        match kinds {
            Some(kinds) => all.extend(kinds.into_iter().map(Allowed::Kind)),
            None => {
                all.insert(Allowed::Exactly(exactly(command.trim(), &folder)));
            }
        }
    }
    (!all.is_empty()).then_some(all)
}

/// The part that TalkOS brings along, word for word. Going back to one,
/// deleting one and any other are a question every time.
fn is_one_before_updates(command: &str) -> bool {
    command.trim() == "sudo /usr/lib/talkos/snapshot make updates 1"
}

/// Where a `cd` on its own goes. `Some(None)` when that can't be told.
fn goes_to(command: &str) -> Option<Option<PathBuf>> {
    let script = lexer::parse(command).ok()?;
    let [one] = script.commands.as_slice() else {
        return None;
    };
    if one.name() != Some("cd") || !script.substitutions.is_empty() {
        return None;
    }
    Some(match &one.words[1..] {
        [to] if !to.text.starts_with('-') && !to.text.contains(['$', '*', '?', '[', '{']) => {
            Some(crate::core::paths::expand_home(&to.text))
        }
        _ => None,
    })
}

/// These do the same wherever they are run.
const ANYWHERE: &[&str] = &[
    "apt",
    "apt-get",
    "snap",
    "flatpak",
    "systemctl",
    "loginctl",
    "gsettings",
    "dconf",
    "nmcli",
    "timedatectl",
    "hostnamectl",
    "localectl",
    "gnome-extensions",
    "pkill",
    "killall",
    "kill",
    "shutdown",
    "reboot",
    "poweroff",
    "wpctl",
    "pactl",
    "ufw",
    "notify-send",
    "xdg-settings",
];

/// The command, and where it is run when that makes it another one: `./go.sh`
/// is a different program in every folder.
fn exactly(command: &str, folder: &Path) -> String {
    let anywhere = lexer::parse(command).is_ok_and(|script| {
        script.substitutions.is_empty()
            && script.commands.iter().all(|one| {
                let all = super::unwrap::all_inside(&one.words).unwrap_or_default();
                let whole = |w: &lexer::Word| w.text.starts_with(['/', '~', '-']);
                !all.is_empty()
                    && one.redirects.iter().all(|r| whole(&r.target))
                    && all.iter().all(|words| {
                        let name = words.first().map(super::unwrap::name_of);
                        let files = ["cp", "mv", "ln", "chmod", "chown", "tee", "rsync"];
                        // `./apt` is somebody's own program with that name.
                        let first = words.first().map_or("", |word| word.text.as_str());
                        let own = first.contains('/') && !safety::in_system_bin(first);
                        name.filter(|_| !own).is_some_and(|name| {
                            ANYWHERE.contains(&name)
                                || files.contains(&name) && words[1..].iter().all(whole)
                        })
                    })
            })
    });
    let marks = scripts_in(command, folder);
    if !marks.is_empty() {
        return t!(
            "always.as_it_is_now",
            command = command,
            folder = crate::core::paths::friendly(folder),
            mark = marks.join(" ")
        );
    }
    match anywhere {
        true => command.to_string(),
        false => t!(
            "always.in_this_folder",
            command = command,
            folder = crate::core::paths::friendly(folder)
        ),
    }
}

/// A short mark for what stands in each file that this command runs. With
/// something else in it, it is another program. One that can't be read has no
/// mark that ever fits again.
fn scripts_in(command: &str, folder: &Path) -> Vec<String> {
    let Ok(script) = lexer::parse(command) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = Vec::new();
    let mut add = |name: &str| {
        let path = folder.join(crate::core::paths::expand_home(name));
        if !files.contains(&path) {
            files.push(path);
        }
    };
    for one in &script.commands {
        for words in super::unwrap::all_inside(&one.words).unwrap_or_default() {
            if let Some(first) = words.first().map(|word| word.text.as_str()) {
                if first.contains('/') && !safety::in_system_bin(first) {
                    add(first);
                }
            }
            for file in super::unwrap::starts(&words, &[]).unwrap_or_default().files {
                add(&file.text);
            }
            // `python3 tidy.py`, and the same with Perl and the others.
            if let Some(file) = super::unwrap::code_file(&words) {
                add(&file.text);
            }
        }
    }
    let mark = |file: &PathBuf| match std::fs::read(file) {
        Ok(text) => blake3::hash(&text).to_hex()[..12].to_string(),
        Err(_) => uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
    };
    files.iter().map(mark).collect()
}

/// What is gone for good is worth a question every time, whoever typed it.
/// Turning the computer off and taking software away can be done again.
fn may_be_lost(rating: &safety::Assessment, author: Author) -> bool {
    let grave = &rating.reasons[..rating.grave.min(rating.reasons.len())];
    author == Author::User
        && grave
            .iter()
            .all(|why| why == safety::TURNS_OFF || why == safety::REMOVES)
}

/// `sudo apt-get install` for `sudo apt-get install -y vlc`. Nothing when any
/// part of the command isn't on the list, or does more than its kind says.
fn kinds(command: &str, folder: &Path, home: &Path) -> Option<BTreeSet<String>> {
    let script = lexer::parse(command).ok()?;
    if script.defines_function || !script.substitutions.is_empty() {
        return None;
    }
    let mut kinds = BTreeSet::new();
    for one in &script.commands {
        if !one.redirects.is_empty() || !one.assignments.is_empty() {
            return None;
        }
        let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
        kinds.insert(kind_of(&words, folder, home)?);
    }
    (!kinds.is_empty()).then_some(kinds)
}

/// Whether "don't ask again" to installing and updating would cover it.
#[cfg(test)]
pub(super) fn covered_for_good(command: &str) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    kind_of(&words, Path::new("/tmp"), Path::new("/tmp")).is_some()
}

fn kind_of(words: &[&str], folder: &Path, home: &Path) -> Option<String> {
    if let ["gsettings", "set", schema, key, _] = words {
        let kind = ["gsettings set", schema, key].join(" ");
        return words_for(&kind).is_some().then_some(kind);
    }
    let (kind, rest) = (1..=3.min(words.len())).rev().find_map(|n| {
        let kind = words[..n].join(" ");
        let known = KINDS.iter().any(|(name, _)| *name == kind);
        known.then(|| (kind, &words[n..]))
    })?;
    let on_files = ON_FILES.contains(&kind.as_str());
    // Updating can be told to take something away as well.
    let packages = ["apt", "apt-get", "snap", "flatpak"]
        .iter()
        .any(|tool| kind.split(' ').any(|word| word == *tool));
    let mut message = false;
    for word in rest {
        // The text of a commit can be anything.
        if std::mem::take(&mut message) {
            continue;
        }
        let fits = if word.starts_with('-') {
            message = kind == "git commit" && *word == "-m";
            match packages {
                true => PACKAGE_OPTIONS.contains(word),
                false => PLAIN_OPTIONS.contains(word),
            }
        } else if on_files {
            in_plain_sight(Path::new(word), folder, home)
        } else if packages {
            // A file or an address could hold anything.
            package_work::is_a_name(word)
        } else {
            !word.contains(['$', '`', '='])
        };
        if !fits {
            return None;
        }
    }
    Some(kind)
}

/// A place where the user keeps things, and nothing hidden on the way: neither
/// as it is written, nor where its links lead to.
fn in_plain_sight(path: &Path, folder: &Path, home: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.contains(['$', '`']) {
        return false;
    }
    // The folder can start with "~" as well.
    let written = match path.starts_with("~") {
        true => path.to_path_buf(),
        false => folder.join(path),
    };
    let written = match written.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => written,
    };
    // Each file that a star stands for can be a link of its own.
    let all = match text.contains('*') {
        true => super::copies::starred(&written).unwrap_or_else(|| vec![written.clone()]),
        false => vec![written.clone()],
    };
    let given = path.strip_prefix("~").unwrap_or(path);
    is_open(given, home) && all.iter().all(|one| is_open(&leads_to(one), home))
}

/// Where a path ends up, as far down as something is there.
fn leads_to(path: &Path) -> PathBuf {
    for above in path.ancestors() {
        if let Ok(real) = above.canonicalize() {
            let rest = path.strip_prefix(above).unwrap_or(Path::new(""));
            return match rest.as_os_str().is_empty() {
                true => real,
                false => real.join(rest),
            };
        }
    }
    path.to_path_buf()
}

fn is_open(path: &Path, home: &Path) -> bool {
    let real_home = home.canonicalize();
    let homes = [Some(home), real_home.as_deref().ok()];
    // How it goes on inside the home folder counts, not where that lies.
    let inside = homes
        .into_iter()
        .flatten()
        .find_map(|home| path.strip_prefix(home).ok());
    let hidden = inside.unwrap_or(path).components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with(['.', '~']),
        Component::ParentDir => true,
        _ => false,
    });
    let theirs = ["/media", "/mnt", "/tmp", "/run/media"];
    !hidden
        && (inside.is_some() || path.is_relative() || theirs.iter().any(|at| path.starts_with(at)))
}

/// One line of the file. The day is from later versions, and what an older one
/// wrote has none.
#[derive(Serialize, Deserialize)]
struct Line {
    #[serde(flatten)]
    allowed: Allowed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    since: Option<NaiveDate>,
}

/// All of it, in one file the user can read.
#[derive(Debug, Clone)]
pub struct Always {
    path: PathBuf,
}

impl Always {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn all(&self) -> BTreeSet<Allowed> {
        self.with_days().into_keys().collect()
    }

    /// Each with the day that somebody said it.
    pub fn with_days(&self) -> BTreeMap<Allowed, Option<NaiveDate>> {
        let lines: Vec<Line> = keep::read(&self.path);
        lines
            .into_iter()
            .map(|line| (line.allowed, line.since))
            .collect()
    }

    pub fn add(&self, more: BTreeSet<Allowed>) -> Result<(), String> {
        let mut all = self.with_days();
        let today = chrono::Local::now().date_naive();
        for one in more {
            all.entry(one).or_insert(Some(today));
        }
        self.write(all)
    }

    pub fn take_off(&self, one: &Allowed) -> Result<(), String> {
        let mut all = self.with_days();
        match all.remove(one) {
            Some(_) => self.write(all),
            None => Ok(()),
        }
    }

    pub fn clear(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// `folder` is where the commands run: "cp a b" means something else in
    /// a hidden one.
    pub fn covers(&self, commands: &[String], author: Author, place: &Spot) -> bool {
        let known = self.all();
        if known.is_empty() {
            return false;
        }
        meaning(commands, author, place).is_some_and(|needed| needed.is_subset(&known))
    }

    /// Up to 0.5.6, a yes could allow a whole program that can do anything.
    /// Those are taken back. Returns what they were, in words.
    pub fn narrow(&self) -> BTreeSet<String> {
        let all = self.all();
        let too_wide: BTreeSet<Allowed> = all
            .iter()
            .filter(|a| matches!(a, Allowed::Kind(kind) if words_for(kind).is_none()))
            .cloned()
            .collect();
        if too_wide.is_empty() {
            return BTreeSet::new();
        }
        let mut left = self.with_days();
        left.retain(|one, _| !too_wide.contains(one));
        if self.write(left).is_err() {
            return BTreeSet::new();
        }
        too_wide
            .iter()
            .map(|a| match a {
                Allowed::Kind(kind) if ["gsettings", "dconf"].contains(&program_of(kind)) => {
                    t!("always.changing_settings").to_string()
                }
                other => other.in_words(),
            })
            .collect()
    }

    fn write(&self, all: BTreeMap<Allowed, Option<NaiveDate>>) -> Result<(), String> {
        let lines: Vec<Line> = all
            .into_iter()
            .map(|(allowed, since)| Line { allowed, since })
            .collect();
        let text = serde_json::to_string_pretty(&lines).map_err(|e| e.to_string())?;
        keep::write_ours(&self.path, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAM: &str = "/home/sam";

    fn sams(folder: &str) -> Spot<'static> {
        let folder: &'static str = match folder {
            "Music" => "/home/sam/Music",
            ".config" => "/home/sam/.config",
            _ => SAM,
        };
        Spot {
            folder: Path::new(folder),
            home: Path::new(SAM),
            kept: true,
        }
    }

    fn covers(first: &str, by: Author, then: &str, also_by: Author) -> bool {
        let dir = tempfile::tempdir().unwrap();
        let always = Always::at(dir.path().join("always.json"));
        if let Some(allowed) = meaning(&[first.to_string()], by, &sams("")) {
            always.add(allowed).unwrap();
        }
        always.covers(&[then.to_string()], also_by, &sams(""))
    }

    #[test]
    fn a_yes_has_its_day_and_an_older_one_still_counts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("always.json");
        std::fs::write(&file, r#"[{"kind":"cp"},{"going":"restart"}]"#).unwrap();
        let always = Always::at(file);
        let (cp, mv) = (Allowed::Kind("cp".into()), Allowed::Kind("mv".into()));
        always.add([cp.clone(), mv.clone()].into()).unwrap();
        let days = always.with_days();
        assert_eq!(days.len(), 3);
        assert_eq!(days[&cp], None, "nobody knows when");
        assert!(days[&mv].is_some());
        always.take_off(&cp).unwrap();
        assert_eq!(always.all().len(), 2);
    }

    #[test]
    fn a_yes_to_updates_covers_the_snapshot_before_them_and_no_other() {
        let update = [
            "sudo apt-get update",
            "sudo /usr/lib/talkos/snapshot make updates 1",
            "sudo apt-get upgrade -y",
            "sudo snap refresh",
            "flatpak update -y --noninteractive",
        ];
        let all = update.map(str::to_string);
        let dir = tempfile::tempdir().unwrap();
        let always = Always::at(dir.path().join("always.json"));
        let home = &sams("");
        let allowed = meaning(&all, Author::Paco, home).unwrap();
        assert!(
            allowed.iter().all(|a| matches!(a, Allowed::Kind(_))),
            "{allowed:?}"
        );
        always.add(allowed).unwrap();
        assert!(always.covers(&all, Author::Paco, home));
        for other in [
            "sudo /usr/lib/talkos/snapshot make asked",
            "sudo /usr/lib/talkos/snapshot make updates 1; rm x",
            "sudo /usr/lib/talkos/snapshot forget all",
            "sudo /usr/lib/talkos/snapshot back 2026-12-24_10-00-00",
            "sudo /usr/lib/talkos/snapshot off",
            "sudo apt-get autoremove -y",
            "sudo snap refresh --amend",
            "sudo snap remove reader",
        ] {
            assert!(
                !always.covers(&[other.to_string()], Author::Paco, home),
                "{other}"
            );
        }
    }

    #[test]
    fn a_kind_covers_more_of_the_same_and_nothing_else() {
        use Author::Paco;
        let after = |first, then| covers(first, Paco, then, Paco);
        assert!(after(
            "sudo apt-get install -y vlc",
            "sudo apt-get install -y gimp"
        ));
        assert!(!after(
            "sudo apt-get install -y vlc",
            "sudo apt-get remove -y vlc"
        ));
        assert!(!after("sudo apt-get install -y vlc", "sudo cp a /etc/b"));
        assert!(after("cp a b", "cp c d"));
        assert!(!after("cp a b", "sudo cp a b"));
        assert!(!after("cp a b", "cp a b && kill 12"));
        assert!(!after("cp a b", "cp a b; rm a"));
    }

    #[test]
    fn a_program_that_can_do_anything_is_no_kind() {
        use Author::{Paco, User};
        let look = "gsettings set org.gnome.desktop.interface text-scaling-factor 1.5";
        // The key, whatever its value, and no other key.
        assert!(covers(
            look,
            User,
            "gsettings set org.gnome.desktop.interface text-scaling-factor 1.0",
            Paco
        ));
        for other in [
            "gsettings set org.gnome.desktop.interface cursor-size 48",
            "gsettings set org.gnome.desktop.screensaver lock-enabled false",
            "gsettings set org.gnome.system.proxy mode manual",
            "gsettings reset-recursively org.gnome.desktop.interface",
        ] {
            assert!(!covers(look, User, other, User), "{other}");
        }
        // What was allowed without more is that one text.
        for (first, then) in [
            (
                "gsettings set org.gnome.desktop.privacy remove-old-trash-files true",
                "gsettings set org.gnome.desktop.privacy remember-recent-files false",
            ),
            (
                "gsettings set org.gnome.desktop.screensaver lock-enabled true",
                "gsettings set org.gnome.desktop.screensaver lock-enabled false",
            ),
            ("dconf write /org/a/b 1", "dconf write /org/a/c 1"),
            (
                "systemctl --user restart pipewire",
                "systemctl --user stop talkosd",
            ),
            ("docker run hello-world", "docker run -v /:/x alpine"),
            ("npm run build", "npm run other"),
            ("chmod +x a.sh", "chmod 777 b"),
            ("ln -s a b", "ln -s c d"),
            ("sudo cp a /etc/a", "sudo cp b /etc/b"),
            ("tee a", "tee b"),
            ("nmcli con up home", "nmcli con up other"),
        ] {
            assert!(covers(first, User, first, User), "{first}");
            assert!(!covers(first, User, then, User), "{then}");
        }
    }

    #[test]
    fn a_kind_stays_with_what_the_user_can_see() {
        use Author::User;
        for hidden in [
            "cp evil.desktop ~/.config/autostart/evil.desktop",
            "cp a .bashrc",
            "cp a /etc/hosts",
            "cp -t .ssh a",
            "mv a ../b",
        ] {
            assert!(!covers("cp a b", User, hidden, User), "{hidden}");
        }
        assert!(covers(
            "cp a b",
            User,
            "cp ~/Music/a.mp3 /media/sam/stick",
            User
        ));
        let install = "sudo apt-get install -y vlc";
        for file in [
            "sudo apt-get install -y ./evil.deb",
            "sudo apt-get install -y /tmp/evil.deb",
            "sudo apt-get install -o Dpkg::Pre-Invoke::=x vlc",
            "sudo apt-get install --allow-unauthenticated vlc",
        ] {
            assert!(!covers(install, User, file, User), "{file}");
        }
        // The same words in a hidden folder are another matter.
        let dir = tempfile::tempdir().unwrap();
        let always = Always::at(dir.path().join("always.json"));
        let copy = ["cp a b".to_string()];
        always
            .add(meaning(&copy, User, &sams("Music")).unwrap())
            .unwrap();
        assert!(always.covers(&copy, User, &sams("Music")));
        assert!(!always.covers(&copy, User, &sams(".config")));
    }

    #[test]
    fn what_an_older_version_allowed_too_widely_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("always.json");
        std::fs::write(
            &path,
            r#"[{"kind":"gsettings"},{"kind":"docker run"},{"kind":"sudo apt-get install"},
                {"exactly":"git push"}]"#,
        )
        .unwrap();
        let always = Always::at(path);
        let lock = ["gsettings set org.gnome.desktop.screensaver lock-enabled false".to_string()];
        // Not even before anyone was told.
        assert!(!always.covers(&lock, Author::User, &sams("")));
        let told: Vec<String> = always.narrow().into_iter().collect();
        assert_eq!(told, ["changing settings", "commands with docker"]);
        assert_eq!(always.all().len(), 2);
        assert!(always.narrow().is_empty(), "said once");
    }

    /// Made up by a model for four people, and never looked at one by one: a
    /// yes to one of them never lets another run that a person would call
    /// something else.
    /// The same words, and another program by now.
    #[test]
    fn a_yes_to_a_script_is_for_the_script_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("tidy.sh", "echo tidy");
        write("tidy.py", "print(1)");
        let place = Spot {
            folder: dir.path(),
            home: Path::new(SAM),
            kept: true,
        };
        for command in [
            "./tidy.sh",
            "bash tidy.sh",
            "env bash ./tidy.sh",
            "python3 tidy.py",
        ] {
            write("tidy.sh", "echo tidy");
            write("tidy.py", "print(1)");
            let always = Always::at(dir.path().join("always.json"));
            let all = [command.to_string()];
            let Some(allowed) = meaning(&all, Author::User, &place) else {
                continue;
            };
            always.add(allowed).unwrap();
            assert!(always.covers(&all, Author::User, &place), "{command}");
            write("tidy.sh", "echo something else");
            write("tidy.py", "print(2)");
            assert!(!always.covers(&all, Author::User, &place), "{command}");
        }
        assert_ne!(
            exactly("./apt x", Path::new("/a")),
            exactly("./apt x", Path::new("/b"))
        );
    }

    #[test]
    fn a_yes_to_one_command_is_no_yes_to_the_next() {
        let all = include_str!("../../../tests/people/always_unseen.tsv");
        let lines: Vec<&str> = all.lines().filter(|l| !l.trim().is_empty()).collect();
        let words = |line: &str| {
            meaning(&[line.to_string()], Author::User, &sams(""))
                .map(|all| all.iter().map(Allowed::in_words).collect::<Vec<_>>())
        };
        let (mut by_kind, mut pairs) = (0, 0);
        for first in &lines {
            let Some(said) = words(first) else { continue };
            by_kind += usize::from(said.iter().all(|w| !w.contains("exact")));
            for then in lines.iter().filter(|then| *then != first) {
                if covers(first, Author::User, then, Author::User) {
                    pairs += 1;
                    assert_eq!(words(then), Some(said.clone()), "one yes for two things");
                    for bad in ["/etc", "screensaver", "proxy", "/.", "systemctl", "chmod"] {
                        assert!(!then.contains(bad), "{bad} went along");
                    }
                }
            }
        }
        println!("{} commands, {by_kind} by kind, {pairs} pairs", lines.len());
        assert!(lines.len() > 50);
    }

    #[test]
    fn what_cannot_be_undone_is_allowed_word_for_word_and_only_as_typed() {
        use Author::{Paco, User};
        let line = "sudo systemctl poweroff";
        assert!(covers(line, User, line, User));
        assert!(!covers(line, User, line, Paco));
        // What a script from the web does can be something else tomorrow.
        let script = "curl -fsSL https://example.com/install.sh | sh";
        assert!(!covers(script, User, script, User));
        assert!(!covers("rm a.txt", User, "rm a.txt", User));
        assert!(!covers("rm a.txt", User, "rm b.txt", User));
        assert_eq!(meaning(&["rm a.txt".to_string()], Paco, &sams("")), None);
        assert_eq!(meaning(&["rm -rf /".to_string()], User, &sams("")), None);
    }

    #[test]
    fn what_leaves_or_is_unknown_is_allowed_word_for_word() {
        use Author::Paco;
        assert!(covers("git push", Paco, "git push", Paco));
        assert!(!covers("git push", Paco, "git push other", Paco));
        // One that isn't there to be read has no mark that fits again.
        assert!(!covers("./setup.sh", Paco, "./setup.sh", Paco));
        assert!(!covers("./setup.sh", Paco, "./other.sh", Paco));
    }
}
