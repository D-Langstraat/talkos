//! Full-text index of the folders the user opted in.
//!
//! SQLite's own full-text search keeps this small and fast on any computer,
//! with no model involved. The database only ever holds text from folders in
//! `files.indexed_folders`; taking a folder off that list removes its text at
//! the next update.

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::find::NOISE;
use crate::core::paths;

/// Larger files are skipped: they are data, not something a person wrote.
const MAX_FILE_BYTES: u64 = 1_000_000;

const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "org", "rst", "csv", "tsv", "json", "yaml", "yml", "toml", "ini", "cfg", "conf",
    "log", "tex", "html", "xml", "css", "rs", "py", "js", "ts", "c", "cpp", "h", "java", "go",
    "sh", "rb", "sql",
];

/// Names that suggest passwords or keys. Such files are never read.
const PRIVATE_NAMES: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "credential",
    "apikey",
    "api_key",
    "api-key",
    "private",
    "id_rsa",
    "id_ed25519",
    "wallet",
    "recovery",
];

#[derive(Debug, Clone, PartialEq)]
pub struct TextHit {
    pub path: PathBuf,
    /// The passage around the match.
    pub excerpt: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Update {
    pub added: usize,
    pub unchanged: usize,
    pub removed: usize,
}

pub struct FileIndex {
    db: Connection,
}

impl FileIndex {
    pub fn open_default() -> Result<Self, String> {
        paths::create_private_dir(&paths::data_dir()).map_err(|e| e.to_string())?;
        Self::open(&crate::core::stores::at("files.db"))
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let db = Connection::open(path).map_err(|e| e.to_string())?;
        db.busy_timeout(Duration::from_secs(5))
            .and_then(|()| {
                db.execute_batch(
                    "PRAGMA journal_mode = WAL;
                     PRAGMA secure_delete = ON;
                     CREATE TABLE IF NOT EXISTS files (
                         id INTEGER PRIMARY KEY,
                         path TEXT NOT NULL UNIQUE,
                         size INTEGER NOT NULL,
                         changed_ms INTEGER NOT NULL
                     );
                     CREATE VIRTUAL TABLE IF NOT EXISTS texts USING fts5(
                         name, body, tokenize = 'porter unicode61 remove_diacritics 2'
                     );",
                )
            })
            .map_err(|e| e.to_string())?;
        // Words that were taken out shouldn't stay in the file. An older
        // SQLite doesn't know this, and there `wipe` does it.
        let _ = db.execute(
            "INSERT INTO texts(texts, rank) VALUES('secure-delete', 1)",
            [],
        );
        Ok(Self { db })
    }

    /// Bring the index in line with `folders`: read what is new or changed,
    /// forget what is gone or no longer allowed.
    pub fn update(&mut self, folders: &[PathBuf]) -> Result<Update, String> {
        self.update_outside(folders, &[])
    }

    /// The same, without what lies in one of the `closed` ones.
    pub fn update_outside(
        &mut self,
        folders: &[PathBuf],
        closed: &[PathBuf],
    ) -> Result<Update, String> {
        self.update_inner(folders, closed)
            .map_err(|e| e.to_string())
    }

    fn update_inner(
        &mut self,
        folders: &[PathBuf],
        closed: &[PathBuf],
    ) -> rusqlite::Result<Update> {
        let mut stats = Update::default();
        let tx = self.db.transaction()?;
        let mut known: HashMap<String, (i64, i64, i64)> = HashMap::new();
        {
            let mut rows = tx.prepare("SELECT path, id, size, changed_ms FROM files")?;
            let rows =
                rows.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?;
            for row in rows {
                let (path, facts) = row?;
                known.insert(path, facts);
            }
        }
        let is_open = |path: &Path| {
            let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            !closed.iter().any(|folder| real.starts_with(folder))
        };
        let mut all = readable_files(folders);
        all.retain(|(path, ..)| closed.is_empty() || is_open(path));
        let mut seen: HashSet<String> = HashSet::new();
        for (path, size, changed_ms) in all {
            let key = path.to_string_lossy().into_owned();
            // Two names that differ only in letters nobody can read are the
            // same here. One of them is left out, and not everything.
            if !seen.insert(key.clone()) {
                continue;
            }
            let before = known.remove(&key);
            if before.is_some_and(|(_, s, c)| s == size && c == changed_ms) {
                stats.unchanged += 1;
                continue;
            }
            let Some(text) = read_text(&path) else {
                // Unreadable now: drop the old text rather than keep it stale.
                if let Some(old) = before {
                    known.insert(key, old);
                }
                continue;
            };
            if let Some((id, ..)) = before {
                forget(&tx, id)?;
            }
            tx.execute(
                "INSERT INTO files (path, size, changed_ms) VALUES (?1, ?2, ?3)",
                params![key, size, changed_ms],
            )?;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            tx.execute(
                "INSERT INTO texts (rowid, name, body) VALUES (?1, ?2, ?3)",
                params![tx.last_insert_rowid(), name, text],
            )?;
            stats.added += 1;
        }
        for (id, ..) in known.into_values() {
            forget(&tx, id)?;
            stats.removed += 1;
        }
        tx.commit()?;
        Ok(stats)
    }

    /// After a folder was taken off: write the file new, so that nothing of
    /// what was in it is left between the lines.
    pub fn wipe(&self) -> Result<(), String> {
        self.db
            .execute_batch(
                "INSERT INTO texts(texts) VALUES('optimize');
                 VACUUM;
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .map_err(|e| e.to_string())
    }

    fn paths_in(&self, folder: &Path) -> Vec<PathBuf> {
        let read = || -> rusqlite::Result<Vec<String>> {
            let mut rows = self.db.prepare("SELECT path FROM files")?;
            let rows = rows.query_map([], |r| r.get(0))?.collect();
            rows
        };
        let all = read().unwrap_or_default().into_iter().map(PathBuf::from);
        all.filter(|path| path.starts_with(folder)).collect()
    }

    /// How many files of this folder are in here.
    pub fn count_in(&self, folder: &Path) -> usize {
        self.paths_in(folder).len()
    }

    /// What the files of this folder are called.
    pub fn names_in(&self, folder: &Path) -> Vec<String> {
        let all = self.paths_in(folder);
        let names = all.iter().filter_map(|path| path.file_name());
        names.map(|n| n.to_string_lossy().into_owned()).collect()
    }

    /// Files that contain the words, best first.
    pub fn search(&self, words: &str, limit: usize) -> Result<Vec<TextHit>, String> {
        let query = match_expression(words, " ");
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let hits = self.matches(&query, limit)?;
        if !hits.is_empty() {
            return Ok(hits);
        }
        // Nothing holds every word: settle for some of them.
        self.matches(&match_expression(words, " OR "), limit)
    }

    fn matches(&self, query: &str, limit: usize) -> Result<Vec<TextHit>, String> {
        let run = || -> rusqlite::Result<Vec<TextHit>> {
            let mut statement = self.db.prepare(
                "SELECT files.path, snippet(texts, 1, '', '', '…', 24)
                 FROM texts JOIN files ON files.id = texts.rowid
                 WHERE texts MATCH ?1 ORDER BY bm25(texts, 4.0, 1.0) LIMIT ?2",
            )?;
            let rows = statement.query_map(params![query, limit as i64], |r| {
                let excerpt: String = r.get(1)?;
                Ok(TextHit {
                    path: PathBuf::from(r.get::<_, String>(0)?),
                    excerpt: excerpt.split_whitespace().collect::<Vec<_>>().join(" "),
                })
            })?;
            rows.collect()
        };
        run().map_err(|e| e.to_string())
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.db
            .query_row(
                "SELECT 1 FROM files WHERE path = ?1",
                [path.to_string_lossy()],
                |_| Ok(()),
            )
            .optional()
            .is_ok_and(|row| row.is_some())
    }

    pub fn len(&self) -> usize {
        self.db
            .query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn forget(db: &Connection, id: i64) -> rusqlite::Result<()> {
    db.execute("DELETE FROM texts WHERE rowid = ?1", [id])?;
    db.execute("DELETE FROM files WHERE id = ?1", [id])?;
    Ok(())
}

/// Quote each word, so nothing the user types is read as query syntax.
fn match_expression(words: &str, joiner: &str) -> String {
    words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\""))
        .collect::<Vec<_>>()
        .join(joiner)
}

fn readable_files(folders: &[PathBuf]) -> Vec<(PathBuf, i64, i64)> {
    let mut files = Vec::new();
    let mut waiting: Vec<PathBuf> = folders.to_vec();
    while let Some(folder) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let Ok(meta) = entry.metadata() else { continue };
            let private = PRIVATE_NAMES.iter().any(|p| name.contains(p));
            if name.starts_with('.') || private || meta.is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if !NOISE.contains(&name.as_str()) {
                    waiting.push(entry.path());
                }
                continue;
            }
            // A pipe with the name of a note would keep whoever reads it waiting.
            if !meta.is_file() {
                continue;
            }
            let known_type = name
                .rsplit_once('.')
                .is_some_and(|(_, ext)| TEXT_EXTENSIONS.contains(&ext));
            if known_type && meta.len() <= MAX_FILE_BYTES {
                let changed = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_millis() as i64);
                files.push((entry.path(), meta.len() as i64, changed));
            }
        }
    }
    files.sort();
    files.dedup();
    files
}

fn read_text(path: &Path) -> Option<String> {
    let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
    (!text.contains('\0')).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf, FileIndex) {
        let dir = tempfile::tempdir().unwrap();
        let docs = dir.path().join("docs");
        std::fs::create_dir_all(docs.join(".hidden")).unwrap();
        std::fs::write(docs.join("trip.md"), "Flights to Lisbon leave at nine").unwrap();
        std::fs::write(docs.join("recipe.txt"), "Bake the bread at 220 degrees").unwrap();
        std::fs::write(docs.join("passwords.txt"), "lisbon hunter2").unwrap();
        std::fs::write(docs.join(".hidden/x.md"), "lisbon hidden").unwrap();
        std::fs::write(docs.join("photo.jpg"), "lisbon").unwrap();
        let index = FileIndex::open(&dir.path().join("files.db")).unwrap();
        (dir, docs, index)
    }

    #[test]
    fn finds_words_inside_files_and_never_reads_private_ones() {
        let (_dir, docs, mut index) = setup();
        let stats = index.update(std::slice::from_ref(&docs)).unwrap();
        assert_eq!(stats.added, 2);
        let hits = index.search("lisbon", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path.ends_with("trip.md"));
        assert!(hits[0].excerpt.contains("Flights to Lisbon"));
        // Word forms and partly matching questions work too.
        assert_eq!(index.search("baking bread", 10).unwrap().len(), 1);
        assert_eq!(
            index
                .search("what flight goes to lisbon", 10)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn follows_changes_and_forgets_folders_taken_off_the_list() {
        let (_dir, docs, mut index) = setup();
        let folders = [docs.clone()];
        index.update(&folders).unwrap();
        assert_eq!(index.update(&folders).unwrap().unchanged, 2);

        std::fs::write(docs.join("trip.md"), "Now we go to Porto instead").unwrap();
        std::fs::remove_file(docs.join("recipe.txt")).unwrap();
        let stats = index.update(&folders).unwrap();
        assert_eq!((stats.added, stats.removed), (1, 1));
        assert!(index.search("lisbon", 10).unwrap().is_empty());
        assert_eq!(index.search("porto", 10).unwrap().len(), 1);

        index.update(&[]).unwrap();
        assert!(index.is_empty());
    }

    #[test]
    fn query_syntax_is_only_text() {
        let (_dir, docs, mut index) = setup();
        index.update(&[docs]).unwrap();
        for odd in ["\"", "NEAR(", "* OR *", "name:trip -bread", "", "'); DROP"] {
            assert!(index.search(odd, 5).is_ok(), "{odd}");
        }
    }
}
