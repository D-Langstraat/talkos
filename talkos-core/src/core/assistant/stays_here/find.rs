//! Where the secrets of this computer lie: places that every computer has for
//! them, and whatever is named like one, in any folder of theirs.
//!
//! Every folder is looked at once. After that only its date is, which takes a
//! few millionths of a second each, so a new file is known before the next
//! word leaves. What takes longer goes on in the background.

use super::super::engine::looks_secret;
use super::super::what_stands_in::{INSIDES, WORDS_IN_A_DOCUMENT};
use super::blank::Known;
use super::values::{self, How, Kind};
use crate::core::paths;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Files with a name that says nothing, and what they are.
const PLACES: &[(&str, Kind)] = &[
    (".netrc", Kind::Settings),
    (".pgpass", Kind::Note),
    (".my.cnf", Kind::Settings),
    (".npmrc", Kind::Settings),
    (".pypirc", Kind::Settings),
    (".git-credentials", Kind::Settings),
    (".config/git/credentials", Kind::Settings),
    (".docker/config.json", Kind::Settings),
    (".kube/config", Kind::Settings),
    (".aws/credentials", Kind::Settings),
    (".aws/config", Kind::Settings),
    (".config/gh/hosts.yml", Kind::Settings),
    (
        ".config/gcloud/application_default_credentials.json",
        Kind::Settings,
    ),
    (".config/rclone/rclone.conf", Kind::Settings),
    (".s3cfg", Kind::Settings),
    (".boto", Kind::Settings),
    (".cargo/credentials.toml", Kind::Settings),
    (".m2/settings.xml", Kind::Settings),
    (".gradle/gradle.properties", Kind::Settings),
    (".smbcredentials", Kind::Settings),
    (".msmtprc", Kind::Settings),
    (".config/msmtp/config", Kind::Settings),
    (".fetchmailrc", Kind::Settings),
    (".muttrc", Kind::Settings),
    (".config/environment.d", Kind::Settings),
    (".ssh", Kind::Note),
    (".local/share/keyrings", Kind::Settings),
    (".bashrc", Kind::Lines),
    (".bash_profile", Kind::Lines),
    (".bash_aliases", Kind::Lines),
    (".profile", Kind::Lines),
    (".zshrc", Kind::Lines),
    (".zshenv", Kind::Lines),
    (".config/fish/config.fish", Kind::Lines),
    (".bash_history", Kind::Lines),
    (".zsh_history", Kind::Lines),
    (".local/share/fish/fish_history", Kind::Lines),
    (".python_history", Kind::Lines),
    (".psql_history", Kind::Lines),
    (".mysql_history", Kind::Lines),
    ("/etc/environment", Kind::Settings),
    ("/etc/NetworkManager/system-connections", Kind::Settings),
];
/// Folders that programs fill, with thousands of files and nothing of theirs.
const NOT_THEIRS: &[&str] = &[
    "node_modules",
    "__pycache__",
    "site-packages",
    "target",
    "venv",
    ".venv",
    ".git",
    ".cache",
    ".cargo",
    ".rustup",
    ".npm",
    ".nvm",
    ".gradle",
    ".m2",
    ".steam",
    "Steam",
    // Under a profile of the browser and of the mail.
    "storage",
    "cache2",
    "datareporting",
    "ImapMail",
    "flatpak",
    "containers",
    "GPUCache",
    "Cache",
    "CachedData",
];
/// Folders of the system. What lies there comes with Ubuntu.
const THE_SYSTEMS: &[&str] = &[
    "/usr", "/proc", "/sys", "/dev", "/boot", "/snap", "/bin", "/sbin", "/lib", "/run",
];
const MOST_FOLDERS: usize = 20_000;
const DEEPEST: usize = 12;
/// Of a command history, the last part.
const END_OF_LINES: u64 = 256 * 1024;
const MOST_OF_A_NOTE: u64 = 64 * 1024;
const MOST_OF_SETTINGS: u64 = 256 * 1024;
const MOST_OF_A_DOCUMENT: u64 = 5 * 1024 * 1024;
/// For the program that reads a document, as `prlimit` wants it.
const MEMORY_FOR_READING: &str = "--as=1500000000";
/// What stands above what a command printed.
pub(super) const OUTPUT: &str = "--- output ---";
/// A date this fresh can hide a second change with the same date.
const FRESH: Duration = Duration::from_secs(2);

/// When something changed last, and whether that can still be the same date
/// after another change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    changed: (i64, i64),
    size: u64,
    fresh: bool,
}

impl Stamp {
    fn of(path: &Path) -> Option<(Self, bool)> {
        let about = std::fs::metadata(path).ok()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        let changed = Duration::from_secs(about.ctime().max(0) as u64);
        let stamp = Self {
            changed: (about.ctime(), about.ctime_nsec()),
            size: about.size(),
            fresh: now < changed + FRESH,
        };
        Some((stamp, about.is_dir()))
    }

    fn is_the_same(&self, now: &Self) -> bool {
        !self.fresh && (self.changed, self.size) == (now.changed, now.size)
    }
}

struct Folder {
    path: PathBuf,
    depth: usize,
    seen: Option<Stamp>,
}

pub(super) struct Finder {
    pub(super) home: PathBuf,
    pub(super) known: Known,
    files: HashMap<PathBuf, (Kind, Option<Stamp>)>,
    folders: Vec<Folder>,
    /// So that no folder is in there twice.
    in_there: HashSet<PathBuf>,
    /// The next one to look at, and how many are left of this round.
    next: usize,
    left: usize,
    /// All of them have been seen once.
    seen_all: bool,
    /// What was said and has been looked at.
    heard: HashSet<u64>,
    /// Lists in an office's format, which take a while to open.
    documents: VecDeque<PathBuf>,
}

impl Finder {
    pub(super) fn new(home: &Path) -> Self {
        let mut finder = Self {
            home: home.to_path_buf(),
            known: Known::default(),
            files: HashMap::new(),
            folders: Vec::new(),
            in_there: HashSet::new(),
            next: 0,
            left: 0,
            seen_all: false,
            heard: HashSet::new(),
            documents: VecDeque::new(),
        };
        for (name, value) in std::env::vars_os() {
            let (name, value) = (name.to_string_lossy(), value.to_string_lossy());
            if let Some((value, how)) = values::in_a_variable(&name, &value) {
                finder.known.learn(&value, how);
            }
        }
        for (place, kind) in PLACES {
            finder.files.insert(home.join(place), (*kind, None));
        }
        let own = paths::config_dir();
        for key in ["cloud.key", "search.key"] {
            finder.files.insert(own.join(key), (Kind::Note, None));
        }
        finder.also_in(home);
        finder.left = 1;
        finder
    }

    pub(super) fn also_in(&mut self, folder: &Path) {
        self.add_folder(folder.to_path_buf(), 0);
    }

    fn add_folder(&mut self, path: PathBuf, depth: usize) {
        let room = self.folders.len() < MOST_FOLDERS && depth <= DEEPEST;
        if room && self.in_there.insert(path.clone()) {
            self.folders.push(Folder {
                path,
                depth,
                seen: None,
            });
            // The round goes on to the new ones.
            self.left += 1;
        }
    }

    /// Every folder has been looked at.
    pub(super) fn is_through(&self) -> bool {
        self.left == 0 && self.documents.is_empty()
    }

    pub(super) fn round_never_ended(&self) -> bool {
        !self.seen_all
    }

    pub(super) fn start_over(&mut self) {
        if self.is_through() {
            self.left = self.folders.len();
        }
    }

    /// The files that are known: this is quick, and always done to the end.
    pub(super) fn look_at_the_files(&mut self) {
        let all: Vec<(PathBuf, Kind, Option<Stamp>)> = self
            .files
            .iter()
            .map(|(path, (kind, seen))| (path.clone(), *kind, *seen))
            .collect();
        for (path, kind, seen) in all {
            let Some((now, is_folder)) = Stamp::of(&path) else {
                continue;
            };
            if is_folder {
                self.add_the_files_of(&path, kind);
            } else if !seen.is_some_and(|seen| seen.is_the_same(&now)) {
                self.read(&path, kind);
                self.files.insert(path, (kind, Some(now)));
            }
        }
    }

    fn add_the_files_of(&mut self, folder: &Path, kind: Kind) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_public(&name) {
                continue;
            }
            let path = entry.path();
            let is_file = std::fs::metadata(&path).is_ok_and(|about| about.is_file());
            if is_file && !self.files.contains_key(&path) {
                self.take_in(&path, kind);
            }
        }
    }

    fn take_in(&mut self, path: &Path, kind: Kind) {
        let stamp = Stamp::of(path).map(|(stamp, _)| stamp);
        self.read(path, kind);
        self.files.insert(path.to_path_buf(), (kind, stamp));
    }

    /// Folders, from where it stopped last time, for so long.
    pub(super) fn look_at_folders(&mut self, no_longer_than: Duration) {
        let start = Instant::now();
        while self.left > 0 && start.elapsed() < no_longer_than {
            self.next %= self.folders.len().max(1);
            let at = self.next;
            self.next += 1;
            self.left -= 1;
            self.look_at_one(at);
        }
        while start.elapsed() < no_longer_than {
            let Some(path) = self.documents.pop_front() else {
                break;
            };
            self.read_a_document(&path);
        }
        self.seen_all |= self.is_through();
    }

    fn look_at_one(&mut self, at: usize) {
        let folder = &self.folders[at];
        let Some((now, true)) = Stamp::of(&folder.path) else {
            return;
        };
        if folder.seen.is_some_and(|seen| seen.is_the_same(&now)) {
            return;
        }
        let (path, depth) = (folder.path.clone(), folder.depth);
        self.folders[at].seen = Some(now);
        for entry in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                if !NOT_THEIRS.contains(&name.as_str()) {
                    self.add_folder(entry.path(), depth + 1);
                }
                continue;
            }
            self.maybe_a_secret(&entry.path());
        }
    }

    /// A file that is named like one is read and remembered.
    pub(super) fn maybe_a_secret(&mut self, path: &Path) {
        let short = path.strip_prefix(&self.home).unwrap_or(path);
        if self.files.contains_key(path) || !may_hold_one(short) {
            return;
        }
        if std::fs::metadata(path).is_ok_and(|about| about.is_file()) {
            self.take_in(path, kind_of(path));
        }
    }

    fn read(&mut self, path: &Path, kind: Kind) {
        if is_a_document(path) {
            self.documents.push_back(path.to_path_buf());
            return;
        }
        if let Some(text) = text_of(path, kind) {
            self.learn(&text, kind);
        }
    }

    fn learn(&mut self, text: &str, kind: Kind) {
        for (value, how) in values::in_text(text, kind) {
            self.known.learn(&value, how);
        }
    }

    pub(super) fn has_heard(&self, text: &str) -> bool {
        self.heard.contains(&self.known.sum_as_is(text))
    }

    pub(super) fn learn_what_is_said(&mut self, text: &str) {
        // A long chat goes along again with every question.
        if !self.heard.insert(self.known.sum_as_is(text)) {
            return;
        }
        for (value, how) in values::said(text) {
            if how != How::Alone {
                self.known.learn(&value, how);
            }
        }
    }

    /// What came back from a program that hands out passwords.
    pub(super) fn learn_what_a_keeper_gave(&mut self, text: &str) {
        let printed = text.rsplit(OUTPUT).next().unwrap_or(text);
        for (value, how) in values::from_a_keeper(printed) {
            self.known.learn(&value, how);
        }
    }

    fn read_a_document(&mut self, path: &Path) {
        let small = std::fs::metadata(path).is_ok_and(|about| about.len() < MOST_OF_A_DOCUMENT);
        let text = small.then(|| words_of(path)).flatten();
        if let Some(text) = text.filter(|text| text.len() < 256 * 1024) {
            self.learn(&text, Kind::Note);
        }
    }

    /// A command names places outside the home folder, and what comes back
    /// names files there.
    pub(super) fn follow(&mut self, command: &str) {
        for word in command.split(|c: char| c.is_whitespace() || "\"';|&()<>=,".contains(c)) {
            if !word.starts_with('/') || word.len() < 3 {
                continue;
            }
            let path = Path::new(word.split(['*', '?', '[', '{']).next().unwrap_or(word));
            let a_drive = path.starts_with("/run/media");
            let system = !a_drive && THE_SYSTEMS.iter().any(|one| path.starts_with(one));
            if system || path.starts_with(&self.home) {
                continue;
            }
            let folder = match path.is_dir() {
                true => Some(path),
                false => path.parent(),
            };
            if let Some(folder) = folder.filter(|folder| folder.parent().is_some()) {
                self.also_in(folder);
            }
        }
    }
}

fn is_public(name: &str) -> bool {
    [".pub", ".example", ".sample", ".template", ".dist"]
        .iter()
        .any(|end| name.ends_with(end))
        || name.starts_with("known_hosts")
        || ["authorized_keys", "config", "allowed_signers"].contains(&name)
}

/// More names than the ones that are never read: what is blanked by mistake
/// costs a word, and what isn't is out in the world.
pub(in super::super) fn may_hold_one(path: &Path) -> bool {
    const MORE: &[&str] = &[
        "passcode",
        "passphrase",
        "passwort",
        "contraseña",
        "logins",
        "login details",
        "log-ins",
        "recovery code",
        "recovery-code",
        "recovery_code",
        "backup code",
        "backup-code",
        "backup_code",
        "seed phrase",
        "wifi pass",
        "pin code",
        "pins.",
        "pwds",
        "api key",
        "api_key",
        "apikey",
        "api-key",
    ];
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    if is_public(&name) || name.contains("tokeniz") {
        return false;
    }
    looks_secret(path) || MORE.iter().any(|more| name.contains(more))
}

fn kind_of(path: &Path) -> Kind {
    const CODE: &[&str] = &[
        "rs", "py", "js", "mjs", "ts", "tsx", "jsx", "c", "h", "cpp", "hpp", "cc", "go", "java",
        "kt", "rb", "php", "cs", "swift", "sh", "pl", "lua", "css", "scss", "html", "htm", "vue",
        "svelte", "sql", "ipynb",
    ];
    const SETTINGS: &[&str] = &[
        "env",
        "json",
        "yaml",
        "yml",
        "toml",
        "ini",
        "conf",
        "cfg",
        "xml",
        "properties",
    ];
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    let end = name.rsplit('.').next().unwrap_or("");
    match () {
        () if CODE.contains(&end) => Kind::Code,
        () if name.contains(".env") || SETTINGS.contains(&end) => Kind::Settings,
        () => Kind::Note,
    }
}

fn is_a_document(path: &Path) -> bool {
    let end = path.extension().unwrap_or_default().to_string_lossy();
    ["docx", "odt", "xlsx", "ods", "pdf"].contains(&end.to_lowercase().as_str())
}

/// The text of it, or nothing where it is none or too much to be a list.
fn text_of(path: &Path, kind: Kind) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let about = file.metadata().ok()?;
    let most = match kind {
        Kind::Note => MOST_OF_A_NOTE,
        _ => MOST_OF_SETTINGS,
    };
    if !about.is_file() || kind != Kind::Lines && about.len() > most {
        return None;
    }
    if about.len() > END_OF_LINES {
        file.seek(SeekFrom::End(-(END_OF_LINES as i64))).ok()?;
    }
    let mut bytes = Vec::with_capacity(about.len().min(most) as usize);
    file.take(END_OF_LINES).read_to_end(&mut bytes).ok()?;
    super::super::what_stands_in::as_text(&bytes)
}

/// What stands in a document, by the same little programs that read one for
/// them. One that can't be opened has nothing to give to anybody else either.
fn words_of(path: &Path) -> Option<String> {
    let end = path.extension()?.to_string_lossy().to_lowercase();
    // A document can be made to blow up while it's read, or to use a slip in
    // the program that reads it. So there is an end to the time, the memory and
    // the text, and the rest of the computer is closed to it.
    let mut command = Command::new("timeout");
    command.args(["5", "prlimit", MEMORY_FOR_READING]);
    match end.as_str() {
        "pdf" => command.args(["pdftotext", "-layout"]).arg(path).arg("-"),
        "xlsx" | "ods" => command
            .args(["python3", "-I", "-c", INSIDES])
            .arg(path)
            .arg("sheets"),
        _ => command
            .args(["python3", "-I", "-c", WORDS_IN_A_DOCUMENT])
            .arg(path)
            .arg("all"),
    };
    crate::core::exec::lock::only_a_look(&mut command);
    let mut ran = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut text = Vec::new();
    let out = ran.stdout.take()?;
    let read = out.take(MOST_OF_A_DOCUMENT + 1).read_to_end(&mut text);
    // Whoever has more to say hears that nobody reads it, and ends.
    let whole = read.is_ok() && text.len() as u64 <= MOST_OF_A_DOCUMENT;
    let went_well = ran.wait().ok()?.success();
    let text = String::from_utf8_lossy(&text).into_owned();
    (went_well || !whole).then_some(text)
}
