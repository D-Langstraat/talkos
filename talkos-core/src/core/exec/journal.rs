//! A record of every command TalkOS ran, kept on this computer only.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::runner::Outcome;
use crate::core::{paths, stores};

/// How much of each output stream is worth keeping. Errors sit at the end.
const TAIL_CHARS: usize = 2_000;
/// When the file passes this, the older half is dropped.
const MAX_BYTES: u64 = 2 * 1024 * 1024;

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
}

impl Record {
    pub fn new(command: &str, cwd: &Path, outcome: &Outcome) -> Self {
        Self {
            time_utc_ms: chrono::Utc::now().timestamp_millis(),
            command: redact(command),
            cwd: cwd.display().to_string(),
            exit_code: outcome.exit_code,
            timed_out: outcome.timed_out,
            duration_ms: outcome.duration_ms,
            stdout_tail: redact(tail(&outcome.stdout)),
            stderr_tail: redact(tail(&outcome.stderr)),
        }
    }

    pub fn failed(&self) -> bool {
        self.exit_code != Some(0)
    }
}

#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
    /// During a private chat, records are only here.
    unwritten: Option<Arc<Mutex<Vec<Record>>>>,
}

impl Default for Journal {
    fn default() -> Self {
        Self::at(stores::at("logs").join("exec.jsonl"))
    }
}

impl Journal {
    pub fn at(path: PathBuf) -> Self {
        Self {
            path,
            unwritten: None,
        }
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
        let Ok(line) = serde_json::to_string(record) else {
            return;
        };
        if let Some(parent) = self.path.parent() {
            let _ = paths::create_private_dir(parent);
        }
        self.trim();
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        if let Err(e) = options
            .open(&self.path)
            .and_then(|mut file| writeln!(file, "{line}"))
        {
            log::warn!("could not record a command: {e}");
        }
    }

    /// Oldest first. Lines that do not parse are skipped.
    pub fn read(&self) -> Vec<Record> {
        std::fs::read_to_string(&self.path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .chain(self.only_in_memory())
            .collect()
    }

    fn only_in_memory(&self) -> Vec<Record> {
        self.unwritten.as_ref().map_or_else(Vec::new, |records| {
            records.lock().unwrap_or_else(|e| e.into_inner()).clone()
        })
    }

    pub fn last(&self) -> Option<Record> {
        self.read().pop()
    }

    pub fn last_failure(&self) -> Option<Record> {
        self.read().into_iter().rev().find(Record::failed)
    }

    fn trim(&self) {
        let too_big = std::fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_BYTES);
        if !too_big {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(&self.path) {
            let lines: Vec<&str> = text.lines().collect();
            let kept = lines[lines.len() / 2..].join("\n") + "\n";
            let _ = std::fs::write(&self.path, kept);
        }
    }
}

fn tail(text: &str) -> &str {
    let text = text.trim_end();
    match text.char_indices().rev().nth(TAIL_CHARS - 1) {
        Some((start, _)) => &text[start..],
        None => text,
    }
}

/// Blank out values that look like secrets before anything is written down or
/// shown to a model.
pub fn redact(text: &str) -> String {
    const NAMES: [&str; 8] = [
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
    fn finds_the_last_failure() {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::at(dir.path().join("logs/exec.jsonl"));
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
