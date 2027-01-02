// ============================================================================
// File: talkos-core/src/core/system_record.rs
// Module: System Record (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps what the files that run this computer looked like, so "what
// changed?" has an answer with a before and an after.
//
//   - What is watched: the settings of the system in /etc, and in the home
//     folder what starts by itself and the start files of the shell.
//   - What is kept: the text, only when the file is in /etc, everyone on the
//     computer may read it anyway and nothing in it looks like a secret. Of
//     every other file only when it changed, how big it was and a
//     fingerprint, which shows that it changed and not what it says.
//   - How it fits in: assistant/changed.rs asks it when someone wants to
//     know what changed. The same database also holds the busy programs
//     (busy.rs) and the record of the days (day_by_day).
//   - Limits: the record is only as good as the last look. What changed twice
//     between two looks shows once. A file keeps its last 6 versions.
// ============================================================================

use super::busy::{self, Look, Minute};
use super::exec::journal::redact;
use super::{day_by_day, paths, stores};
use chrono::{DateTime, Local, TimeZone};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::hash::{Hash, Hasher};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Bigger files are lists that programs make, and nobody reads them.
const MOST_TEXT: u64 = 64 * 1024;
/// How many versions of one file stay.
const VERSIONS: i64 = 6;

/// The tables of the record. `looks` has the moments of the first and the last
/// look, `files` one row for each version of a file, and `watching` the moment
/// since when busy programs are written down.
const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS looks (at_ms INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS files (
        path TEXT NOT NULL,
        seen_ms INTEGER NOT NULL,
        changed_ms INTEGER NOT NULL,
        size INTEGER NOT NULL,
        print TEXT NOT NULL,
        text TEXT,
        gone INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS files_by_path ON files (path, seen_ms);
    CREATE TABLE IF NOT EXISTS watching (since_ms INTEGER NOT NULL);
";

/// One file as it was at some moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// When it became like this, as the file itself says.
    pub changed: DateTime<Local>,
    /// What it said, or None when the text may not be kept.
    pub text: Option<String>,
    /// The file was deleted at that moment.
    pub gone: bool,
    /// It was there when the record began.
    pub first: bool,
}

/// A file that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub path: PathBuf,
    /// When it changed. For a deleted file, when that was noticed.
    pub when: DateTime<Local>,
    pub gone: bool,
    /// It wasn't there before, as far as the record goes back.
    pub new: bool,
}

/// What the record says about a file, without its text.
#[derive(Default)]
struct Known {
    changed_ms: i64,
    gone: bool,
    /// It wasn't there when the record began.
    came_later: bool,
    versions: i64,
}

/// What is there now, and what was there before.
#[derive(Debug, Clone)]
pub struct SystemRecord {
    db: PathBuf,
    /// "/" everywhere but in tests.
    root: PathBuf,
    home: PathBuf,
    set_up: Option<DateTime<Local>>,
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the local time for a number of milliseconds since 1970. A number
/// that is no valid time gives the time now.
fn local(ms: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .unwrap_or_else(Local::now)
}

/// Returns when something about the file last changed, in milliseconds since
/// 1970. The date of its text can be older: a file that a package brings keeps
/// the date from where it was made.
fn changed_ms(meta: &Metadata) -> i64 {
    meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000
}

/// Returns true if the name of the file says that it holds secrets, or is
/// about them. Capital letters make no difference.
fn sounds_secret(path: &Path) -> bool {
    const PARTS: [&str; 16] = [
        "shadow",
        "secret",
        "token",
        "passw",
        "credential",
        "private",
        ".key",
        ".pem",
        ".p12",
        ".gpg",
        "keyring",
        "sudoers",
        "wpa_supplicant",
        "ppp",
        "netplan",
        "system-connections",
    ];
    let low = path.to_string_lossy().to_lowercase();
    // The list of accounts holds no passwords, whatever it is called.
    // && binds stronger than ||, so these are two rules: a listed part in the
    // name, or an SSH key of this computer that is not the public half.
    low != "/etc/passwd" && PARTS.iter().any(|part| low.contains(part))
        || low.contains("ssh_host") && !low.ends_with(".pub")
}

/// Returns true if the line gives something a secret value: "password = 1234".
///
/// What counts is a listed word at the end of the name, before the first "="
/// or ":". A comment line and a name without a value do not count.
fn gives_a_secret(line: &str) -> bool {
    const NAMES: [&str; 8] = [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "key",
        "psk",
        "credential",
    ];
    let low = line.trim().to_lowercase();
    let Some((name, value)) = low.split_once(['=', ':']) else {
        return false;
    };
    !low.starts_with(['#', ';'])
        && !value.trim().is_empty()
        && NAMES.iter().any(|secret| name.trim_end().ends_with(secret))
}

/// Returns the text of a file if it may be kept, and None if not.
///
/// `shown` is the path that people know, `real` is where to read it. They
/// differ only in tests. The file has to be in /etc, readable for everyone,
/// not too big, proper text, and free of anything that looks like a secret.
fn text_of(shown: &Path, real: &Path, meta: &Metadata) -> Option<String> {
    // 0o004 is the permission bit for reading by everyone else.
    let anyone = meta.permissions().mode() & 0o004 != 0;
    if !anyone || meta.len() > MOST_TEXT || sounds_secret(shown) || !shown.starts_with("/etc") {
        return None;
    }
    let text = String::from_utf8(fs::read(real).ok()?).ok()?;
    // redact blanks out what looks like a secret. If that changes anything, the
    // text had one in it, and the whole text is left out.
    let open = redact(&text) == text && !text.lines().any(gives_a_secret);
    (open && !text.contains('\0')).then_some(text)
}

// ============================================================================
// Public API
// ============================================================================

/// Calls `found` for every file and link under `folder`, without following
/// links.
///
/// With `until` it stops at that moment. Returns true if it got through
/// everything, and false if the time ran out. A folder that can not be read is
/// passed over.
pub fn walk(
    folder: &Path,
    until: Option<Instant>,
    found: &mut dyn FnMut(&Path, &Metadata),
) -> bool {
    // A list of folders that are still to do, in place of a function that calls
    // itself. However deep the folders go, the stack does not grow.
    let mut open = vec![folder.to_path_buf()];
    while let Some(folder) = open.pop() {
        if until.is_some_and(|until| Instant::now() > until) {
            return false;
        }
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            if meta.is_dir() {
                open.push(path);
            } else {
                found(&path, &meta);
            }
        }
    }
    true
}

impl SystemRecord {
    /// Returns the record of this computer, with its database in the TalkOS
    /// data folder. `home` is the home folder of the user.
    pub fn open_default(home: &Path) -> Self {
        let mut record = Self::at(stores::at("system.db"), PathBuf::from("/"), home);
        // The home folder is the last thing that is made, so one hour after it
        // the installation is taken as finished. Not every disk knows the date.
        let made = fs::metadata(home).and_then(|meta| meta.created());
        record.set_up = made
            .ok()
            .map(|made| DateTime::from(made) + chrono::TimeDelta::hours(1));
        record
    }

    /// Returns when this computer got its system, if that is known. What came with
    /// that is no change.
    pub fn set_up(&self) -> Option<DateTime<Local>> {
        self.set_up
    }

    /// Returns a record with its database at `db`, for a computer whose files
    /// are under `root`. For tests, and the base of `open_default`.
    pub fn at(db: PathBuf, root: PathBuf, home: &Path) -> Self {
        Self {
            db,
            root,
            home: home.to_path_buf(),
            set_up: None,
        }
    }

    /// Returns where a file really is. "/etc/hosts" stays the same on this
    /// computer, and is a path under `root` in a test. The home folder is given as
    /// it is, so paths in there stay.
    fn real(&self, path: &Path) -> PathBuf {
        match path.strip_prefix(&self.home) {
            Ok(_) => path.to_path_buf(),
            Err(_) => self.root.join(path.strip_prefix("/").unwrap_or(path)),
        }
    }

    /// Returns the path that people know for a real one. It undoes `real`.
    fn shown(&self, real: &Path) -> PathBuf {
        match real.strip_prefix(&self.home) {
            Ok(_) => real.to_path_buf(),
            Err(_) => Path::new("/").join(real.strip_prefix(&self.root).unwrap_or(real)),
        }
    }

    /// Opens the database, and makes the file and its tables if they are
    /// missing. Returns the connection or the error of SQLite.
    pub(super) fn open(&self) -> rusqlite::Result<Connection> {
        let new = !self.db.exists();
        if let Some(folder) = self.db.parent() {
            let _ = paths::create_private_dir(folder);
        }
        let conn = Connection::open(&self.db)?;
        // 0o600 means only the owner can read or write the file.
        if new {
            let _ = fs::set_permissions(&self.db, fs::Permissions::from_mode(0o600));
        }
        // Several threads and programs write here. This waits up to 5 seconds
        // for one of them to finish before it gives up.
        conn.busy_timeout(Duration::from_secs(5))?;
        // With this, SQLite overwrites deleted text with zeros. Without it the
        // text would stay in the file until its place is used again.
        conn.pragma_update(None, "secure_delete", true)?;
        conn.execute_batch(TABLE)?;
        conn.execute_batch(busy::TABLE)?;
        conn.execute_batch(day_by_day::TABLE)?;
        Ok(conn)
    }

    /// Returns the root of the computer and the home folder in it.
    pub(super) fn places(&self) -> (&Path, &Path) {
        (&self.root, &self.home)
    }

    /// Returns a look at everything that runs right now, from /proc.
    pub fn look_at_work(&self) -> Look {
        Look::take(&self.root.join("proc"))
    }

    /// Writes down which programs were busy between two looks, if any were worth
    /// it. Returns how many that is, or the error as text.
    pub fn note_busy(&self, before: &Look, now: &Look) -> Result<usize, String> {
        let note = || {
            let conn = self.open()?;
            let at = Local::now();
            // Only the first time writes this row, so it keeps the moment when
            // watching began.
            conn.execute(
                "INSERT INTO watching SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM watching)",
                params![at.timestamp_millis()],
            )?;
            busy::write(&conn, at, now, &now.since(before))
        };
        note().map_err(|e: rusqlite::Error| e.to_string())
    }

    /// Returns since when busy minutes are written down, or None if they never
    /// were.
    pub fn busy_since(&self) -> Option<DateTime<Local>> {
        // The first `?` takes the Option of a missing file, the second one that
        // of a database that does not open.
        let conn = self.db.exists().then(|| self.open().ok())??;
        let since = conn.query_row("SELECT since_ms FROM watching", [], |row| row.get(0));
        since.ok().map(local)
    }

    /// Returns the busy minutes between two moments, the oldest first. Empty when
    /// there is no record or it can not be read.
    pub fn busy_between(&self, from: DateTime<Local>, to: DateTime<Local>) -> Vec<Minute> {
        if !self.db.exists() {
            return Vec::new();
        }
        let conn = self.open();
        conn.and_then(|conn| busy::between(&conn, from, to))
            .unwrap_or_default()
    }

    /// Returns everything the record is about as it is now: each path as people
    /// know it, with its size, dates and rights.
    fn now_there(&self) -> HashMap<PathBuf, Metadata> {
        let mut all = HashMap::new();
        let places = [
            self.real(Path::new("/etc")),
            self.home.join(".config/autostart"),
            self.home.join(".config/systemd/user"),
        ];
        for place in places {
            walk(&place, None, &mut |path, meta| {
                all.insert(self.shown(path), meta.clone());
            });
        }
        for name in [".profile", ".bashrc", ".bash_profile", ".xprofile"] {
            let path = self.home.join(name);
            if let Ok(meta) = path.symlink_metadata() {
                all.insert(path, meta);
            }
        }
        all
    }

    /// Looks at all of it, and writes down what is different from the last time.
    ///
    /// Returns how many files that were. The very first look only begins the
    /// record, so it returns 0.
    pub fn look(&self) -> Result<usize, String> {
        self.look_at(Local::now()).map_err(|e| e.to_string())
    }

    /// Does the same as `look`, unless someone looked in the last hour. Returns
    /// true if it looked.
    pub fn look_now_and_then(&self) -> Result<bool, String> {
        const APART: i64 = 60 * 60 * 1000;
        let now = Local::now();
        let last = self.last_look().map_err(|e| e.to_string())?;
        // abs() is there for a clock that was set back: a last look in the
        // future would otherwise put off the next one for a long time.
        let due = last.is_none_or(|last| (now.timestamp_millis() - last).abs() > APART);
        if due {
            self.look_at(now).map_err(|e| e.to_string())?;
        }
        Ok(due)
    }

    /// Returns the moment of the last look in milliseconds, or None if there
    /// was none.
    fn last_look(&self) -> rusqlite::Result<Option<i64>> {
        self.open()?
            .query_row("SELECT max(at_ms) FROM looks", [], |row| row.get(0))
    }

    /// Compares everything with the newest version on record, and writes the
    /// differences. `now` is the moment to write down. Returns how many files
    /// differ.
    fn look_at(&self, now: DateTime<Local>) -> rusqlite::Result<usize> {
        let mut conn = self.open()?;
        let now = now.timestamp_millis();
        // The newest row of each file: when it changed, its size, its
        // fingerprint and whether it was gone. With max(rowid), SQLite takes
        // the other columns from that same row.
        let known: HashMap<PathBuf, (i64, i64, String, bool)> = {
            let mut last = conn.prepare(
                "SELECT path, changed_ms, size, print, gone, max(rowid) FROM files GROUP BY path",
            )?;
            let rows = last.query_map([], |row| {
                Ok((
                    PathBuf::from(row.get::<_, String>(0)?),
                    (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
                ))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let there = self.now_there();
        let mut different = 0;
        // One transaction for all of it: after a power cut there is either the
        // whole look in the record or nothing of it.
        let write = conn.transaction()?;
        for (path, meta) in &there {
            let changed = changed_ms(meta);
            let size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
            let before = known.get(path);
            if before.is_some_and(|(ms, s, _, gone)| (*ms, *s, *gone) == (changed, size, false)) {
                continue;
            }
            let real = self.real(path);
            let (print, text) = print_and_text(path, &real, meta);
            // The same content: only its date is another one. The row is put right,
            // and there is no new version.
            if before.is_some_and(|(_, _, p, gone)| *p == print && !gone) {
                write.execute(
                    "UPDATE files SET changed_ms = ?2, size = ?3 WHERE rowid = \
                     (SELECT max(rowid) FROM files WHERE path = ?1)",
                    params![path.to_string_lossy(), changed, size],
                )?;
                continue;
            }
            write.execute(
                "INSERT INTO files VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                params![path.to_string_lossy(), now, changed, size, print, text],
            )?;
            // On the first look nothing is known yet, so nothing counts as
            // changed.
            different += usize::from(!known.is_empty());
        }
        // What is on record and no longer there gets a row that says so.
        for (path, (_, _, _, gone)) in &known {
            if *gone || there.contains_key(path) {
                continue;
            }
            write.execute(
                "INSERT INTO files VALUES (?1, ?2, ?2, 0, '', NULL, 1)",
                params![path.to_string_lossy(), now],
            )?;
            different += 1;
        }
        // Number the versions of each file from the newest, and delete what
        // comes after VERSIONS.
        write.execute(
            "DELETE FROM files WHERE rowid IN (SELECT rowid FROM (SELECT rowid, row_number() \
             OVER (PARTITION BY path ORDER BY rowid DESC) AS n FROM files) WHERE n > ?1)",
            [VERSIONS],
        )?;
        // The first look is where the record begins, and the last one is when
        // it was last right. What is in between says nothing.
        write.execute(
            "DELETE FROM looks WHERE at_ms <> (SELECT min(at_ms) FROM looks)",
            [],
        )?;
        write.execute("INSERT INTO looks VALUES (?1)", [now])?;
        write.commit()?;
        Ok(different)
    }

    /// Returns since when it is known what the files said, or None before the
    /// first look.
    pub fn since(&self) -> Option<DateTime<Local>> {
        let first = |conn: Connection| {
            conn.query_row("SELECT min(at_ms) FROM looks", [], |row| {
                row.get::<_, Option<i64>>(0)
            })
        };
        self.open().and_then(first).ok().flatten().map(local)
    }

    /// Returns the versions of a file on record, the newest last. Empty when there
    /// are none.
    pub fn versions(&self, path: &Path) -> Vec<Version> {
        let read = || -> rusqlite::Result<Vec<Version>> {
            let conn = self.open()?;
            let began: Option<i64> = conn
                .query_row("SELECT min(at_ms) FROM looks", [], |row| row.get(0))
                .optional()?
                .flatten();
            let mut all = conn.prepare(
                "SELECT changed_ms, text, gone, seen_ms FROM files \
                 WHERE path = ?1 ORDER BY rowid",
            )?;
            let rows = all.query_map([path.to_string_lossy()], |row| {
                Ok(Version {
                    changed: local(row.get(0)?),
                    text: row.get(1)?,
                    gone: row.get(2)?,
                    first: Some(row.get::<_, i64>(3)?) == began,
                })
            })?;
            rows.collect()
        };
        read().unwrap_or_default()
    }

    /// Returns the files that are different since a moment, the newest last.
    ///
    /// This comes from the dates of the files as they are now, and from the record
    /// for the ones that are gone. So it also has what changed after the last look.
    pub fn changed_after(&self, from: DateTime<Local>) -> Vec<Changed> {
        let from_ms = from.timestamp_millis();
        let there = self.now_there();
        let mut all: Vec<Changed> = there
            .iter()
            .filter(|(_, meta)| changed_ms(meta) >= from_ms)
            .map(|(path, meta)| Changed {
                path: path.clone(),
                when: local(changed_ms(meta)),
                gone: false,
                new: false,
            })
            .collect();
        // Without the texts, which nobody needs here.
        let known = || -> rusqlite::Result<HashMap<PathBuf, Known>> {
            let conn = self.open()?;
            let mut rows = conn.prepare(
                "SELECT path, changed_ms, gone, seen_ms, (SELECT min(at_ms) FROM looks) \
                 FROM files ORDER BY rowid",
            )?;
            let mut rows = rows.query([])?;
            let mut all: HashMap<PathBuf, Known> = HashMap::new();
            while let Some(row) = rows.next()? {
                let path = PathBuf::from(row.get::<_, String>(0)?);
                // The first look of the record wrote every file down at the
                // same moment. A file whose oldest row is from a later one came
                // later.
                let later = row.get::<_, i64>(3)? != row.get::<_, i64>(4)?;
                let entry = all.entry(path).or_insert_with(|| Known {
                    came_later: later,
                    ..Known::default()
                });
                entry.changed_ms = row.get(1)?;
                entry.gone = row.get(2)?;
                entry.versions += 1;
            }
            Ok(all)
        };
        let known = known().unwrap_or_default();
        // When a file has VERSIONS rows, its oldest ones may have been deleted
        // already. Then nobody knows if it was new, and it is not called that.
        for one in &mut all {
            one.new = known
                .get(&one.path)
                .is_some_and(|known| known.came_later && known.versions < VERSIONS);
        }
        let gone = known.iter().filter(|(path, known)| {
            known.gone && known.changed_ms >= from_ms && !there.contains_key(*path)
        });
        all.extend(gone.map(|(path, known)| Changed {
            path: path.clone(),
            when: local(known.changed_ms),
            gone: true,
            new: false,
        }));
        all.sort_by_key(|one| one.when);
        all
    }

    /// Returns every file that is on the record or there now, sorted by path.
    pub fn paths(&self) -> Vec<PathBuf> {
        let kept = || -> rusqlite::Result<Vec<PathBuf>> {
            let conn = self.open()?;
            let mut all = conn.prepare("SELECT DISTINCT path FROM files")?;
            let rows = all.query_map([], |row| row.get::<_, String>(0))?;
            rows.map(|path| path.map(PathBuf::from)).collect()
        };
        let mut all = kept().unwrap_or_default();
        all.extend(self.now_there().into_keys());
        all.sort();
        all.dedup();
        all
    }

    /// Returns what is known about one file, also about one that is not on the
    /// record. None when there is no such file and never was.
    pub fn one(&self, path: &Path) -> Option<Changed> {
        let versions = self.versions(path);
        let last = versions.last();
        let meta = self.real(path).symlink_metadata().ok();
        let when = match (&meta, last) {
            (Some(meta), _) => local(changed_ms(meta)),
            (None, Some(last)) => last.changed,
            (None, None) => return None,
        };
        Some(Changed {
            path: path.to_path_buf(),
            when,
            gone: meta.is_none(),
            new: versions.first().is_some_and(|first| !first.first),
        })
    }

    /// Returns the programs and system files that are newer than `from`, the
    /// newest last.
    ///
    /// `within` is how long it may take. The second value is false when there were
    /// too many to get through in that time, and then the list is not complete.
    pub fn programs_after(&self, from: DateTime<Local>, within: Duration) -> (Vec<Changed>, bool) {
        const PLACES: [&str; 6] = [
            "/usr/bin",
            "/usr/sbin",
            "/usr/local",
            "/usr/lib",
            "/boot",
            "/opt",
        ];
        let until = Instant::now() + within;
        let from = from.timestamp_millis();
        let mut all = Vec::new();
        let mut whole = true;
        for place in PLACES {
            whole &= walk(
                &self.real(Path::new(place)),
                Some(until),
                &mut |path, meta| {
                    if changed_ms(meta) >= from {
                        all.push(Changed {
                            path: self.shown(path),
                            when: local(changed_ms(meta)),
                            gone: false,
                            new: false,
                        });
                    }
                },
            );
        }
        all.sort_by_key(|one| one.when);
        (all, whole)
    }
}

// ============================================================================
// Internal Helpers: Fingerprints
// ============================================================================

/// Returns the fingerprint of a file, and its text if that may be kept.
///
/// `path` is the path that people know, `real` is where to read it. For a link
/// the fingerprint is of where it points. For a file it is of its content and
/// its rights, so a change of rights is a change too.
fn print_and_text(path: &Path, real: &Path, meta: &Metadata) -> (String, Option<String>) {
    let text = text_of(path, real, meta);
    let mut print = std::collections::hash_map::DefaultHasher::new();
    if meta.file_type().is_symlink() {
        fs::read_link(real).ok().hash(&mut print);
        return (format!("{:x}", print.finish()), None);
    }
    match fs::read(real) {
        Ok(bytes) => bytes.hash(&mut print),
        // Not for us to read. Then its date and size have to do.
        Err(_) => (meta.mtime(), meta.mtime_nsec(), meta.len()).hash(&mut print),
    }
    meta.mode().hash(&mut print);
    (format!("{:x}", print.finish()), text)
}

// ============================================================================
// Public API: Comparing Two Texts
// ============================================================================

/// Returns the lines that are only in one of two texts: what went, and what
/// came.
///
/// Spaces around a line and empty lines do not count, and neither does the
/// order.
pub fn difference(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    // How often each line is there. A line that is in both texts, but more
    // often in one of them, shows as many times as it is extra.
    let count = |text: &str| {
        let mut lines: HashMap<String, usize> = HashMap::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            *lines.entry(line.to_string()).or_default() += 1;
        }
        lines
    };
    // Each line of `text` uses up one equal line of the other text. What finds
    // none left is only here.
    let only = |text: &str, mut other: HashMap<String, usize>| {
        let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        lines
            .filter(|line| match other.get_mut(*line) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .map(str::to_string)
            .collect()
    };
    (only(before, count(after)), only(after, count(before)))
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend computer in a temporary folder, with its record.
    struct Computer {
        folder: tempfile::TempDir,
        record: SystemRecord,
    }

    /// Returns a pretend computer with a plain file, a password file and a file
    /// with a password in it, all readable for everyone.
    fn computer() -> Computer {
        let folder = tempfile::tempdir().unwrap();
        let etc = folder.path().join("root/etc");
        fs::create_dir_all(&etc).unwrap();
        fs::create_dir_all(folder.path().join("home/.config/autostart")).unwrap();
        fs::write(etc.join("hosts"), "127.0.0.1 localhost\n").unwrap();
        fs::write(etc.join("shadow"), "root:$y$scrambled\n").unwrap();
        fs::write(etc.join("app.conf"), "password = hunter2\n").unwrap();
        for name in ["hosts", "shadow", "app.conf"] {
            let open = fs::Permissions::from_mode(0o644);
            fs::set_permissions(etc.join(name), open).unwrap();
        }
        let record = SystemRecord::at(
            folder.path().join("system.db"),
            folder.path().join("root"),
            &folder.path().join("home"),
        );
        Computer { folder, record }
    }

    /// The record knows what was changed, added and deleted, and which line
    /// came.
    #[test]
    fn it_says_what_was_there_before() {
        let it = computer();
        assert_eq!(it.record.since(), None);
        it.record.look().unwrap();
        assert!(it.record.since().is_some());
        assert_eq!(it.record.look().unwrap(), 0);

        let etc = it.folder.path().join("root/etc");
        std::thread::sleep(Duration::from_millis(20));
        let before = Local::now();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(etc.join("hosts"), "127.0.0.1 localhost\n10.0.0.5 nas\n").unwrap();
        fs::write(etc.join("extra"), "one\n").unwrap();
        fs::remove_file(etc.join("app.conf")).unwrap();
        assert_eq!(it.record.look().unwrap(), 3);

        let mut changed = it.record.changed_after(before);
        changed.sort_by(|a, b| a.path.cmp(&b.path));
        let short: Vec<_> = changed
            .iter()
            .map(|c| (c.path.to_str().unwrap(), c.gone, c.new))
            .collect();
        let wanted = [
            ("/etc/app.conf", true, false),
            ("/etc/extra", false, true),
            ("/etc/hosts", false, false),
        ];
        assert_eq!(short, wanted);
        let versions = it.record.versions(Path::new("/etc/hosts"));
        let texts: Vec<&str> = versions.iter().filter_map(|v| v.text.as_deref()).collect();
        let (went, came) = difference(texts[0], texts[1]);
        assert!(went.is_empty(), "{went:?}");
        assert_eq!(came, ["10.0.0.5 nas"]);
    }

    /// Files with secrets are on record without their text, the secret is
    /// nowhere in the database, and only the owner can open that.
    #[test]
    fn what_a_secret_says_is_never_kept() {
        let it = computer();
        it.record.look().unwrap();
        for file in ["/etc/shadow", "/etc/app.conf"] {
            let versions = it.record.versions(Path::new(file));
            assert_eq!(versions.len(), 1);
            assert_eq!(versions[0].text, None, "{file}");
        }
        let all = fs::read(it.folder.path().join("system.db")).unwrap();
        for secret in ["scrambled", "hunter2"] {
            let found = all.windows(secret.len()).any(|w| w == secret.as_bytes());
            assert!(!found, "{secret}");
        }
        let mode = fs::metadata(it.folder.path().join("system.db")).unwrap();
        assert_eq!(mode.permissions().mode() & 0o777, 0o600);
    }

    /// After 9 changes only the last 6 versions are there, with the newest
    /// text.
    #[test]
    fn only_so_many_versions_stay() {
        let it = computer();
        let hosts = it.folder.path().join("root/etc/hosts");
        for n in 0..9 {
            fs::write(&hosts, "x".repeat(n + 1)).unwrap();
            it.record.look().unwrap();
        }
        let versions = it.record.versions(Path::new("/etc/hosts"));
        assert_eq!(versions.len(), 6);
        assert_eq!(versions[5].text.as_deref(), Some("xxxxxxxxx"));
    }
}

// END OF FILE
