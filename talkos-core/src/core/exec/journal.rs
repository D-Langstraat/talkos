//! The list of commands: every one that ran through TalkOS and, when the user
//! allows it, every one in their terminals. It has the time and the end of the
//! output, is kept on this computer only, and is as long as the user wants.
//! What TalkOS changes about itself stands in the same table, so "what happened
//! shortly before this?" is one question.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use super::runner::Outcome;
use crate::core::settings::{Keep, Settings};
use crate::core::{paths, stores};

/// How much of each output stream is worth keeping. Errors sit at the end.
const TAIL_CHARS: usize = 2_000;

/// Where a command ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// TalkOS ran it.
    #[default]
    Here,
    /// The user did, in an ordinary terminal.
    Terminal,
    /// It is no command, but something TalkOS changed about itself.
    Itself,
}

impl Place {
    fn name(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Terminal => "terminal",
            Self::Itself => "itself",
        }
    }

    fn named(name: &str) -> Self {
        match name {
            "terminal" => Self::Terminal,
            "itself" => Self::Itself,
            _ => Self::Here,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub time_utc_ms: i64,
    pub command: String,
    pub cwd: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u64,
    pub stdout_tail: String,
    pub stderr_tail: String,
    #[serde(default)]
    pub place: Place,
    /// What was typed, when a slip in it was put right before it ran.
    #[serde(default)]
    pub typed: Option<String>,
    /// They wrote this line themselves, and this is how: with their own short
    /// names in it.
    #[serde(default)]
    pub by_hand: Option<String>,
}

/// Noted with a command that waited for the password and never got it.
pub const NO_PASSWORD: &str = "sudo: no password was given";

impl Record {
    pub fn new(command: &str, cwd: &Path, outcome: &Outcome) -> Self {
        Self {
            time_utc_ms: chrono::Utc::now().timestamp_millis(),
            command: without_secrets(command),
            cwd: cwd.display().to_string(),
            exit_code: outcome.exit_code,
            timed_out: outcome.timed_out,
            duration_ms: outcome.duration_ms,
            stdout_tail: redact(tail(&outcome.stdout)),
            stderr_tail: match outcome.waited_for_password {
                true => redact(tail(&format!("{}\n{NO_PASSWORD}", outcome.stderr))),
                false => redact(tail(&outcome.stderr)),
            },
            place: Place::Here,
            typed: None,
            by_hand: None,
        }
    }

    fn with(self, details: Option<String>) -> Self {
        let read = details.and_then(|details| serde_json::from_str::<Details>(&details).ok());
        let Details { typed, by_hand } = read.unwrap_or_default();
        Self {
            typed,
            by_hand,
            ..self
        }
    }

    pub fn in_a_terminal(self) -> Self {
        Self {
            place: Place::Terminal,
            ..self
        }
    }

    /// Something that ran, and not a note of my own.
    pub fn is_a_command(&self) -> bool {
        self.place != Place::Itself
    }

    pub fn failed(&self) -> bool {
        self.exit_code != Some(0)
    }
}

/// The timeline lives in a table of its own, in the database that holds the
/// chats.
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
    /// How many commands stay. Without a number it is what the settings say.
    keep: Option<Keep>,
    /// The chat that is open, for what runs in it.
    pub chat: Option<i64>,
    /// During a private chat, records are only here.
    unwritten: Option<Arc<Mutex<Vec<Record>>>>,
}

impl Default for Journal {
    fn default() -> Self {
        Self::at(stores::at("memory.db"))
    }
}

const COLUMNS: &str =
    "at_ms, place, what, folder, exit_code, timed_out, took_ms, output, errors, details";

impl Journal {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            keep: None,
            chat: None,
            unwritten: None,
        }
    }

    pub fn keeping(self, keep: Keep) -> Self {
        Self {
            keep: Some(keep),
            ..self
        }
    }

    fn keep(&self) -> Keep {
        self.keep
            .unwrap_or_else(|| Settings::load().unwrap_or_default().terminal.keep)
    }

    /// Keep new records in memory only, or stop that and forget them.
    pub fn write_nothing(&mut self, private: bool) {
        self.unwritten = private.then(Arc::default);
    }

    /// Best effort: a full disk must not stop the user's command.
    pub fn append(&self, record: &Record) {
        if let Some(unwritten) = &self.unwritten {
            let mut unwritten = unwritten.lock().unwrap_or_else(|e| e.into_inner());
            unwritten.push(record.clone());
            return;
        }
        let written = self.open().and_then(|conn| {
            write(&conn, record, self.chat)?;
            shorten(&conn, self.keep())
        });
        if let Err(e) = written {
            log::warn!("could not record a command: {e}");
        }
    }

    /// Something that TalkOS did to itself: another setting, another version,
    /// another model.
    pub fn note(&self, what: &str) {
        let done = Outcome {
            exit_code: Some(0),
            ..Outcome::default()
        };
        self.append(&Record {
            place: Place::Itself,
            cwd: String::new(),
            ..Record::new(what, Path::new(""), &done)
        });
    }

    /// Let go of all but the newest, for good. Returns how many went.
    pub fn shorten(&self, keep: Keep) -> Result<usize, String> {
        self.open()
            .and_then(|conn| shorten(&conn, keep))
            .map_err(|e| e.to_string())
    }

    /// Let go of every command, or only of those from the user's terminals,
    /// for good. Returns how many went.
    pub fn forget(&self, only: Option<Place>) -> Result<usize, String> {
        let mut went = 0;
        let goes = |place: Place| match only {
            Some(only) => place == only,
            None => place != Place::Itself,
        };
        if let Some(unwritten) = &self.unwritten {
            let mut unwritten = unwritten.lock().unwrap_or_else(|e| e.into_inner());
            let before = unwritten.len();
            unwritten.retain(|record| !goes(record.place));
            went = before - unwritten.len();
        }
        let conn = self.open().map_err(|e| e.to_string())?;
        for place in [Place::Here, Place::Terminal, Place::Itself] {
            if goes(place) {
                went += conn
                    .execute("DELETE FROM timeline WHERE place = ?1", [place.name()])
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(went)
    }

    /// Take out whatever holds these words, or says one of them and no more.
    pub fn scrub(&self, holds: &[String], says: &[String]) -> Result<(), String> {
        // Nobody makes a database only to take something out of it.
        if !self.path.exists() {
            return Ok(());
        }
        let scrub = || -> rusqlite::Result<()> {
            let conn = self.open()?;
            for words in holds.iter().filter(|words| !words.trim().is_empty()) {
                conn.execute(
                    "DELETE FROM timeline WHERE instr(lower(what), lower(?1)) > 0
                     OR instr(lower(output), lower(?1)) > 0
                     OR instr(lower(errors), lower(?1)) > 0",
                    [words],
                )?;
            }
            for command in says {
                conn.execute(
                    "DELETE FROM timeline WHERE lower(what) = lower(?1)",
                    [command],
                )?;
            }
            Ok(())
        };
        scrub().map_err(|e| e.to_string())
    }

    /// Take out what TalkOS ran and printed in these times, in milliseconds.
    /// What someone typed in a terminal of their own is no part of a chat.
    pub fn scrub_times(&self, when: &[(i64, i64)]) -> Result<(), String> {
        if !self.path.exists() || when.is_empty() {
            return Ok(());
        }
        let scrub = || -> rusqlite::Result<()> {
            let conn = self.open()?;
            for (from, to) in when {
                conn.execute(
                    "DELETE FROM timeline WHERE at_ms BETWEEN ?1 AND ?2 AND place != ?3",
                    rusqlite::params![from, to, Place::Terminal.name()],
                )?;
            }
            Ok(())
        };
        scrub().map_err(|e| e.to_string())
    }

    /// Every command, oldest first.
    pub fn read(&self) -> Vec<Record> {
        let mut all = self.select("kind = 'command'", []);
        all.extend(self.only_in_memory());
        all
    }

    /// Commands, and what TalkOS did to itself, between two moments. Oldest
    /// first.
    pub fn between(&self, from_ms: i64, to_ms: i64) -> Vec<Record> {
        let mut all = self.select("at_ms BETWEEN ?1 AND ?2", [from_ms, to_ms]);
        let there = from_ms..=to_ms;
        let in_memory = self.only_in_memory();
        all.extend(
            in_memory
                .into_iter()
                .filter(|r| there.contains(&r.time_utc_ms)),
        );
        all
    }

    /// How long this very command took the last few times it went through.
    pub fn how_long(&self, command: &str, times: usize) -> Vec<Duration> {
        let command = without_secrets(command);
        let mut all = self.select("command = ?1 AND kind = 'command'", [&command]);
        let in_memory = self.only_in_memory().into_iter();
        all.extend(in_memory.filter(|r| r.command == command));
        all.retain(|r| r.exit_code == Some(0));
        let last = all.iter().rev().take(times);
        last.map(|r| Duration::from_millis(r.duration_ms)).collect()
    }

    fn only_in_memory(&self) -> Vec<Record> {
        self.unwritten.as_ref().map_or_else(Vec::new, |records| {
            records.lock().unwrap_or_else(|e| e.into_inner()).clone()
        })
    }

    pub fn last(&self) -> Option<Record> {
        self.newest("kind = 'command'")
    }

    pub fn last_failure(&self) -> Option<Record> {
        self.newest("kind = 'command' AND exit_code IS NOT 0")
            .filter(Record::failed)
    }

    /// The newest thing TalkOS noted about itself that begins like this.
    pub fn last_note(&self, begins: &str) -> Option<String> {
        let all = self.select("kind = 'change' AND instr(what, ?1) = 1", [begins]);
        all.last().map(|record| record.command.clone())
    }

    /// The newest that fits. What is only in memory is newer than the rest.
    fn newest(&self, fits: &str) -> Option<Record> {
        let failed = fits.contains("exit_code");
        let mut in_memory = self.only_in_memory().into_iter().rev();
        in_memory
            .find(|r| r.place != Place::Itself && (!failed || r.failed()))
            .or_else(|| {
                let one = format!("id = (SELECT max(id) FROM timeline WHERE {fits})");
                self.select(&one, []).pop()
            })
    }

    fn select(&self, which: &str, with: impl rusqlite::Params) -> Vec<Record> {
        if !self.path.exists() {
            return Vec::new();
        }
        let read = || -> rusqlite::Result<Vec<Record>> {
            let conn = self.open()?;
            let sql = format!("SELECT {COLUMNS} FROM timeline WHERE {which} ORDER BY at_ms, id");
            let mut query = conn.prepare(&sql)?;
            let rows = query.query_map(with, |row| {
                Ok(Record {
                    time_utc_ms: row.get(0)?,
                    place: Place::named(&row.get::<_, String>(1)?),
                    command: row.get(2)?,
                    cwd: row.get(3)?,
                    exit_code: row.get(4)?,
                    timed_out: row.get(5)?,
                    duration_ms: row.get::<_, i64>(6)?.max(0) as u64,
                    stdout_tail: row.get(7)?,
                    stderr_tail: row.get(8)?,
                    typed: None,
                    by_hand: None,
                }
                .with(row.get(9)?))
            })?;
            rows.collect()
        };
        read().unwrap_or_else(|e| {
            log::warn!("could not read the commands: {e}");
            Vec::new()
        })
    }

    fn open(&self) -> rusqlite::Result<Connection> {
        let new = !self.path.exists();
        if let Some(folder) = self.path.parent() {
            let _ = paths::create_private_dir(folder);
        }
        let conn = Connection::open(&self.path)?;
        #[cfg(unix)]
        if new {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
        }
        // The service, a terminal and the command line write to it.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // Deleted text is overwritten, not just marked as free.
        conn.pragma_update(None, "secure_delete", true)?;
        conn.execute_batch(TABLE)?;
        self.bring_over_the_old_file(&conn)?;
        Ok(conn)
    }

    /// Before 0.6 the list was a text file beside the logs.
    fn bring_over_the_old_file(&self, conn: &Connection) -> rusqlite::Result<()> {
        let Some(old) = self.path.parent().map(|data| data.join("logs/exec.jsonl")) else {
            return Ok(());
        };
        let Ok(text) = std::fs::read_to_string(&old) else {
            return Ok(());
        };
        let tx = conn.unchecked_transaction()?;
        for line in text.lines() {
            if let Ok(record) = serde_json::from_str::<Record>(line) {
                let command = without_secrets(&record.command);
                write(&tx, &Record { command, ..record }, None)?;
            }
        }
        // Someone else may have been quicker. Then theirs counts.
        if std::fs::remove_file(&old).is_ok() {
            tx.commit()?;
        }
        Ok(())
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Details {
    typed: Option<String>,
    #[serde(default)]
    by_hand: Option<String>,
}

/// "What" is a command, or in a few words what TalkOS did to itself. With the
/// time as an index, what happened shortly before something is one quick look.
///
/// "Kind" is "command" or "change", with room for others, and "details" is for
/// what they need that has no column.
pub(crate) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS timeline (
        id        INTEGER PRIMARY KEY AUTOINCREMENT,
        at_ms     INTEGER NOT NULL,
        kind      TEXT NOT NULL,
        place     TEXT NOT NULL,
        what      TEXT NOT NULL,
        folder    TEXT NOT NULL,
        exit_code INTEGER,
        timed_out INTEGER NOT NULL,
        took_ms   INTEGER NOT NULL,
        output    TEXT NOT NULL,
        errors    TEXT NOT NULL,
        chat      INTEGER,
        details   TEXT
    );
    CREATE INDEX IF NOT EXISTS timeline_at ON timeline (at_ms);
";

fn write(conn: &Connection, record: &Record, chat: Option<i64>) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "INSERT INTO timeline ({COLUMNS}, chat, kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ),
        params![
            record.time_utc_ms,
            record.place.name(),
            record.command,
            record.cwd,
            record.exit_code,
            record.timed_out,
            i64::try_from(record.duration_ms).unwrap_or(i64::MAX),
            record.stdout_tail,
            record.stderr_tail,
            Some((&record.typed, &record.by_hand))
                .filter(|(typed, by_hand)| typed.is_some() || by_hand.is_some())
                .and_then(|(typed, by_hand)| {
                    let clean = |line: &Option<String>| line.as_deref().map(without_secrets);
                    let (typed, by_hand) = (clean(typed), clean(by_hand));
                    serde_json::to_string(&Details { typed, by_hand }).ok()
                }),
            // What runs in a terminal belongs to no chat.
            chat.filter(|_| record.place == Place::Here),
            match record.place {
                Place::Itself => "change",
                Place::Here | Place::Terminal => "command",
            },
        ],
    )?;
    Ok(())
}

/// What TalkOS did to itself has a list of its own, just as long.
fn shorten(conn: &Connection, keep: Keep) -> rusqlite::Result<usize> {
    let Keep::Newest(most) = keep else {
        return Ok(0);
    };
    let mut went = 0;
    for which in ["kind != 'command'", "kind = 'command'"] {
        went = conn.execute(
            &format!(
                "DELETE FROM timeline WHERE {which} AND id <= (SELECT id FROM timeline \
                 WHERE {which} ORDER BY id DESC LIMIT 1 OFFSET ?1)"
            ),
            [most],
        )?;
    }
    Ok(went)
}

fn tail(text: &str) -> &str {
    let text = text.trim_end();
    match text.char_indices().rev().nth(TAIL_CHARS - 1) {
        Some((start, _)) => &text[start..],
        None => text,
    }
}

/// For a command, where a long word that is no word is a key more often than in
/// what a program prints.
fn without_secrets(command: &str) -> String {
    hidden(command, true)
}

/// Blank out values that look like secrets before anything is written down or
/// shown to a model. There is one filter for commands, for what they print, for
/// logs and for what a model reads.
pub fn redact(text: &str) -> String {
    hidden(text, false)
}

const HIDDEN: &str = "[hidden]";
const KEY: &str = concat!("PRIVATE", " KEY");

fn hidden(text: &str, is_command: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_a_key = false;
    for line in text.split_inclusive('\n') {
        // "-----BEGIN OPENSSH PRIVATE KEY-----", and all of it until the end.
        if line.contains("-----BEGIN") && line.contains(KEY) {
            in_a_key = !line.contains("-----END");
            out.push_str(HIDDEN);
            out.push_str(if line.ends_with('\n') { "\n" } else { "" });
            continue;
        }
        if in_a_key {
            in_a_key = !line.contains("-----END");
            continue;
        }
        out.push_str(&hidden_in_a_line(line, is_command));
    }
    // A name can stand on one line and its value on the next.
    by_their_names(&out)
}

/// Secrets that stand in places of their own: "mysql -phunter2",
/// "https://sam:hunter2@example.org", "echo hunter2 | sudo -S".
fn hidden_in_a_line(line: &str, is_command: bool) -> String {
    const PASSWORD_AFTER_P: &[&str] = &[
        "mysql",
        "mysqldump",
        "mysqladmin",
        "mariadb",
        "sshpass",
        "7z",
        "7za",
        "zip",
        "unzip",
        "smbclient",
        "htpasswd",
    ];
    let mut out = String::with_capacity(line.len());
    let mut program = "";
    let mut hide_next = false;
    let mut hide_login = false;
    let for_sudo = line.contains("sudo -S") || line.contains("--stdin");
    for piece in line.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let space = &piece[word.len()..];
        let bare = word.trim_matches(|c| "\"',;.()<>`".contains(c));
        let starts = program.is_empty();
        let called = bare.rsplit('/').next().unwrap_or(bare);
        if ["|", "||", "&&", ";", "&", "sudo", "env", "$", "+", "#"].contains(&word) {
            program = "";
        } else if PASSWORD_AFTER_P.contains(&called)
            || starts && !word.is_empty() && !word.contains('=')
        {
            program = called;
        }
        let asks_for_it = PASSWORD_AFTER_P.contains(&program) && called != program;
        if hide_next && !word.is_empty() {
            out.push_str(HIDDEN);
            hide_next = false;
        } else if let Some(name) = login_of(bare).filter(|_| hide_login) {
            out.push_str(&format!("{name}:{HIDDEN}"));
        } else if let Some(open) = without_its_login(word) {
            out.push_str(&open);
        } else if is_a_key(bare, is_command)
            || (for_sudo
                && ["echo", "printf"].contains(&program)
                && called != program
                && word != "|")
        {
            out.push_str(HIDDEN);
        } else if asks_for_it
            && word.len() > 2
            && word.starts_with(['-'])
            && word[1..].starts_with(['p', 'P'])
        {
            out.push_str(&format!("{}{HIDDEN}", &word[..2]));
        } else {
            out.push_str(word);
            hide_next = asks_for_it && ["-p", "-P"].contains(&word);
        }
        if !word.is_empty() {
            hide_login = ["-u", "--user", "--proxy-user", "-U"].contains(&word);
        }
        out.push_str(space);
    }
    out
}

/// The name in "sam:hunter2". "1000:1000" is an account and a group.
fn login_of(word: &str) -> Option<&str> {
    let (name, rest) = word.split_once(':')?;
    let numbers =
        rest.chars().all(|c| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_digit());
    (!rest.is_empty() && !numbers).then_some(name)
}

/// The same address without the password in it. There can be more than one in
/// a word, as in a line of a log.
fn without_its_login(word: &str) -> Option<String> {
    let mut out = String::new();
    let mut left = word;
    let mut found = false;
    while let Some(at) = left.find("://") {
        let (before, rest) = left.split_at(at + 3);
        out.push_str(before);
        left = rest;
        let place = rest.split(|c| "/?#\"'<>".contains(c)).next().unwrap_or("");
        if let Some((name, _)) = place
            .rsplit_once('@')
            .and_then(|(login, _)| login.split_once(':'))
        {
            let login = place.rfind('@').unwrap_or(0);
            out.push_str(&format!("{name}:{HIDDEN}"));
            left = &rest[login..];
            found = true;
        }
    }
    out.push_str(left);
    found.then_some(out)
}

/// A long word that nobody chose: a token, a key or a signed pass.
fn is_a_key(word: &str, is_command: bool) -> bool {
    let word = word
        .rsplit(['=', ':'])
        .next()
        .unwrap_or(word)
        .trim_matches(|c| "\"'".contains(c));
    // "eyJhbGciOi...": three parts, and the first says how it is signed.
    if word.starts_with("eyJ") && word.len() > 30 {
        return true;
    }
    let whole = word.len() >= 24
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    let has = |is: fn(&char) -> bool| word.chars().any(|c| is(&c));
    let mixed =
        has(char::is_ascii_uppercase) && has(char::is_ascii_lowercase) && has(char::is_ascii_digit);
    if !whole || !mixed {
        return false;
    }
    // "2024-Report-Final-Version" is made of words and years.
    let parts = word.split(['-', '_']);
    let made_up = |part: &str| {
        let letters: Vec<char> = part.chars().collect();
        let turns = letters
            .windows(2)
            .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
            .count();
        turns >= 3
    };
    is_command && !word.contains('-') || parts.into_iter().any(made_up)
}

/// "password: x", "API_KEY=x" and keys that say what they are.
fn by_their_names(text: &str) -> String {
    const NAMES: [&str; 12] = [
        "access_key",
        "private_key",
        "_pass",
        "_pwd",
        "password",
        "passwd",
        "passphrase",
        "token",
        "secret",
        "api_key",
        "apikey",
        "authorization",
    ];
    const PREFIXES: [&str; 8] = [
        "sk-",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "glpat-",
    ];
    let mut out = String::with_capacity(text.len());
    let mut hide_next = false;
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let space = &piece[word.len()..];
        let bare = word.trim_matches(|c| "\"',;".contains(c));
        let lower = bare.to_lowercase();
        let split = lower.find(['=', ':']);
        let names_secret = |name: &str| NAMES.iter().any(|n| name.ends_with(n));

        if PREFIXES.iter().any(|p| bare.starts_with(p)) && bare.len() > 12 {
            out.push_str("[hidden]");
            hide_next = false;
        } else if let Some(at) = split.filter(|&at| names_secret(lower[..at].trim_matches('"'))) {
            let at = word.to_lowercase().find(&lower).unwrap_or(0) + at + 1;
            // Lowercasing can move byte offsets in unusual scripts.
            let head = word.get(..at).unwrap_or("");
            out.push_str(head);
            if bare.len() > lower[..split.unwrap()].len() + 1 {
                out.push_str("[hidden]");
                hide_next = false;
            } else {
                hide_next = true;
            }
        } else if hide_next && !word.is_empty() {
            // "Authorization: Bearer abc" has the secret one word later.
            if matches!(lower.as_str(), "bearer" | "basic") {
                out.push_str(word);
            } else {
                out.push_str("[hidden]");
                hide_next = false;
            }
        } else {
            out.push_str(word);
            hide_next = word.starts_with("--") && names_secret(&lower.replace('-', "_"));
        }
        out.push_str(space);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden_and_the_rest_is_kept() {
        let cases = [
            ("curl -H 'Authorization: Bearer abc123' x", "abc123"),
            ("export API_KEY=hunter2 && make", "hunter2"),
            ("login --password hunter2 now", "hunter2"),
            ("{\"token\": \"hunter2\"}", "hunter2"),
            ("push ghp_abcdefghijklmnop1234", "ghp_"),
        ];
        for (text, secret) in cases {
            let hidden = redact(text);
            assert!(!hidden.contains(secret), "{hidden}");
            assert!(hidden.contains("[hidden]"), "{hidden}");
        }
        let plain = "cp -r ~/Documents /media/backup\n  two  spaces: kept";
        assert_eq!(redact(plain), plain);
    }

    #[test]
    fn what_a_program_prints_goes_through_the_same_filter() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3Blbm\nNzaC1r\n-----END OPENSSH PRIVATE KEY-----";
        let pass = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJwaSJ9.dozjgNryP4J3jVmNHl0w5N";
        for (text, secret) in [
            (
                "fatal: unable to access 'https://sam:hunter2@example.org/x.git/': 403",
                "hunter2",
            ),
            (
                "origin\thttps://sam:hunter2@example.org/x.git (fetch)",
                "hunter2",
            ),
            ("url=https://sam:p@ss-hunter2@example.org", "hunter2"),
            ("+ curl -u sam:hunter2 https://example.org", "hunter2"),
            (
                "then run curl --user \"sam:hunter2\" example.org",
                "hunter2",
            ),
            ("$ mysql -u root -phunter2 shop", "hunter2"),
            ("echo hunter2 | sudo -S apt update", "hunter2"),
            (key, "NzaC1r"),
            (pass, "eyJ"),
            (&format!("got {pass}, fine"), "eyJ"),
            ("id_token = 4fXk29Bq7LmZ81TnVw30RsYd", "4fXk"),
            ("the key is 4fXk29Bq7LmZ81TnVw30RsYd.", "4fXk"),
        ] {
            let shown = redact(text);
            assert!(!shown.contains(secret), "{shown}");
            assert!(shown.contains(HIDDEN), "{shown}");
        }
        for plain in [
            "see https://example.org/a@b:c and https://example.org:8080/x",
            "docker run -u 1000:1000 nginx",
            "commit 3253869ab3253869ab3253869ab3253869ab3253",
            "2024-Report-Final-Version-Of-The-Year.pdf",
            "4c6b2a1e-93f0-4d0b-8b3e-1f2a3b4c5d6e",
            "-----BEGIN CERTIFICATE-----\nMIIC\n-----END CERTIFICATE-----",
            "at 10:30 Mia said: bring the plates\n\n  and two  bowls",
        ] {
            assert_eq!(redact(plain), plain);
        }
    }

    #[test]
    fn secrets_in_a_command_have_places_of_their_own() {
        for command in [
            "mysql -u root -phunter2 shop",
            "sshpass -p hunter2 ssh pi@garden",
            "git clone https://sam:hunter2@example.org/x.git",
            "curl -u sam:hunter2 https://example.org",
            "echo hunter2 | sudo -S apt update",
            "export AWS_SECRET_ACCESS_KEY=hunter2",
            "DB_PASS=hunter2 ./start.sh",
            "unzip -P hunter2 letters.zip",
            "login hunter2hunter2HUNTER2x99",
        ] {
            let hidden = without_secrets(command);
            assert!(!hidden.contains("hunter2"), "{hidden}");
            assert!(hidden.contains("[hidden]"), "{hidden}");
        }
        for command in [
            "mkdir -p a/b",
            "sudo apt install vlc",
            "git checkout 3253869ab3253869ab3253869ab3253869ab3253",
            "docker run -p 8080:80 nginx",
            "echo hello world",
            "cp ~/Documents/2024-Report-Final.pdf /media/usb",
            "ssh pi@garden",
        ] {
            assert_eq!(without_secrets(command), command);
        }
    }

    #[test]
    fn the_list_is_as_long_as_someone_wants_and_what_goes_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::at(dir.path().join("memory.db"));
        let outcome = Outcome {
            exit_code: Some(0),
            ..Outcome::default()
        };
        for i in 0..6 {
            let record = Record::new(&format!("step {i}"), dir.path(), &outcome);
            let record = if i % 2 == 0 {
                record.in_a_terminal()
            } else {
                record
            };
            journal.clone().keeping(Keep::Newest(5)).append(&record);
        }
        let steps = || -> Vec<String> { journal.read().into_iter().map(|r| r.command).collect() };
        let on_disk = || {
            let bytes = std::fs::read(dir.path().join("memory.db")).unwrap();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        assert_eq!(steps(), ["step 1", "step 2", "step 3", "step 4", "step 5"]);
        assert!(!on_disk().contains("step 0"));
        assert_eq!(journal.shorten(Keep::Newest(3)).unwrap(), 2);
        assert_eq!(steps(), ["step 3", "step 4", "step 5"]);
        assert_eq!(journal.forget(Some(Place::Terminal)).unwrap(), 1);
        assert_eq!(steps(), ["step 3", "step 5"]);
        assert!(!on_disk().contains("step 4"));
        let mode = {
            use std::os::unix::fs::PermissionsExt;
            let file = std::fs::metadata(dir.path().join("memory.db")).unwrap();
            file.permissions().mode() & 0o777
        };
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn the_old_file_comes_along_once() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("logs/exec.jsonl");
        std::fs::create_dir_all(dir.path().join("logs")).unwrap();
        let line = |command: &str| {
            format!(
                "{{\"time_utc_ms\":5,\"command\":\"{command}\",\"cwd\":\"/\",\"exit_code\":1,\
                 \"timed_out\":false,\"duration_ms\":2,\"stdout_tail\":\"\",\"stderr_tail\":\"no\"}}\n"
            )
        };
        let text = line("mysql -phunter2") + "half a li\n" + &line("cat x");
        std::fs::write(&old, text).unwrap();
        let journal = Journal::at(dir.path().join("memory.db"));
        journal.note("version 0.6.0");
        let commands: Vec<String> = journal.read().into_iter().map(|r| r.command).collect();
        assert_eq!(commands, ["mysql -p[hidden]", "cat x"]);
        assert!(!old.exists());
        assert_eq!(journal.last_failure().unwrap().stderr_tail, "no");
        // Its own changes aren't commands, but they are on the timeline.
        assert_eq!(journal.last().unwrap().command, "cat x");
        assert_eq!(journal.between(0, i64::MAX).len(), 3);
        assert_eq!(journal.between(6, i64::MAX)[0].place, Place::Itself);
        journal.scrub(&["CAT".into()], &[]).unwrap();
        assert_eq!(journal.read().len(), 1);
        assert_eq!(journal.forget(None).unwrap(), 1);
        assert_eq!(journal.between(0, i64::MAX).len(), 1);
    }

    #[test]
    fn several_can_write_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::at(dir.path().join("memory.db")).keeping(Keep::Newest(50));
        std::thread::scope(|all| {
            for who in 0..4 {
                let (journal, folder) = (journal.clone(), dir.path());
                all.spawn(move || {
                    for i in 0..20 {
                        let outcome = Outcome::default();
                        journal.append(&Record::new(&format!("{who} {i}"), folder, &outcome));
                    }
                });
            }
        });
        assert_eq!(journal.read().len(), 50);
    }

    #[test]
    fn finds_the_last_failure() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::at(dir.path().join("memory.db"));
        assert_eq!(journal.last_failure(), None);
        let outcome = |code| Outcome {
            exit_code: Some(code),
            stderr: format!("code {code}"),
            ..Outcome::default()
        };
        for code in [0, 2, 0] {
            journal.append(&Record::new("step", dir.path(), &outcome(code)));
        }
        assert_eq!(journal.last_failure().unwrap().stderr_tail, "code 2");
        assert!(!journal.last().unwrap().failed());
    }

    #[test]
    fn tail_respects_character_boundaries() {
        let text = "é".repeat(TAIL_CHARS + 10);
        assert_eq!(tail(&text).chars().count(), TAIL_CHARS);
    }
}
