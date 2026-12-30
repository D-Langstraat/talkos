// ============================================================================
// File: talkos-core/src/core/manual/shelf.rs
// Module: Manual Index
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Knows which page holds which words, and finds the pages for a question.
//
//   - What is stored: a database with the words of every page, the time it
//     was changed, and a vector for what it is about. The text itself is not
//     stored. It is read again from the disk for each answer.
//   - By words: SQLite finds and rates the pieces that have the words.
//   - By meaning: with the small model there, pages about the same thing are
//     found too, and the two lists become one.
//   - Pieces: a page is cut in pieces. The index and the search both do this
//     with `pieces_of`, so the number of a piece means the same for both.
// ============================================================================

use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::{read, Kind, Page, Part};
use crate::core::semantic_search::meaning::{self, Embedder};

/// A part longer than this is cut in pieces, so that a question finds the
/// piece it is about and not a page of forty screens.
const PIECE: usize = 1_400;
/// Titles per call to the small model.
const BATCH: usize = 32;
/// A page further off than this has nothing to do with the question.
const NEAR: f32 = 0.55;

/// What an update did: how many pages came in and how many went out. A page
/// that has changed counts as added.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Change {
    pub added: usize,
    pub removed: usize,
}

/// A piece of a page that has to do with the question.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub kind: Kind,
    /// "Enable or block firewall access", or "ufw(8)".
    pub page: String,
    /// The title inside the page, when it has one.
    pub part: String,
    pub text: String,
    /// The lower the better.
    pub far: f64,
    /// It has the words of the question, and it is about the same.
    pub fits: bool,
    /// How close the page is to it in meaning, up to 1.
    pub alike: f32,
}

/// The index, with its database open.
pub struct Shelf {
    db: Connection,
}

impl Shelf {
    // ============================================================================
    // Initialization
    // ============================================================================

    /// Opens the index at its place in the data folder of TalkOS.
    pub fn open_default() -> Result<Self, String> {
        crate::core::paths::create_private_dir(&crate::core::paths::data_dir())
            .map_err(|e| e.to_string())?;
        Self::open(&crate::core::stores::at("manuals.db"))
    }

    /// Opens the index in the file at `path`, and makes it if it is not there.
    pub fn open(path: &Path) -> Result<Self, String> {
        let db = Connection::open(path).map_err(|e| e.to_string())?;
        db.busy_timeout(Duration::from_secs(5))
            .and_then(|()| {
                // In the table for words, `content = ''` means that only the
                // index of the words is stored and not the text. "porter" cuts
                // words to their stem, so that "soups" finds "soup".
                db.execute_batch(
                    "PRAGMA journal_mode = WAL;
                     PRAGMA synchronous = NORMAL;
                     CREATE TABLE IF NOT EXISTS folders (
                         path TEXT PRIMARY KEY,
                         changed_ms INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS pages (
                         id INTEGER PRIMARY KEY,
                         path TEXT NOT NULL UNIQUE,
                         changed_ms INTEGER NOT NULL,
                         kind INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS pieces (
                         id INTEGER PRIMARY KEY,
                         page INTEGER NOT NULL,
                         nth INTEGER NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS meanings (
                         page INTEGER PRIMARY KEY,
                         vector BLOB NOT NULL
                     );
                     CREATE TABLE IF NOT EXISTS facts (
                         name TEXT PRIMARY KEY,
                         value TEXT NOT NULL
                     );
                     CREATE INDEX IF NOT EXISTS pieces_page ON pieces(page);
                     CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(
                         title, about, part, body,
                         content = '', contentless_delete = 1,
                         tokenize = 'porter unicode61 remove_diacritics 2'
                     );",
                )
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { db })
    }

    /// Returns how many pages are in the index, and 0 if that can not be read.
    pub fn pages(&self) -> usize {
        self.db
            .query_row("SELECT count(*) FROM pages", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as usize
    }

    // ============================================================================
    // Public API: Keeping Up to Date
    // ============================================================================

    /// Whether something was installed or taken off since the last look. Only
    /// the folders are looked at, so this can stand before every question.
    ///
    /// `folders` comes from the function of that name in `mod.rs`. A folder
    /// gets a new time when a file in it comes, goes or is renamed.
    pub fn is_behind(&self, folders: &[PathBuf]) -> bool {
        let known = self.folders().unwrap_or_default();
        known.len() != folders.len()
            || folders
                .iter()
                .any(|f| known.get(&key(f)).copied() != Some(changed_ms(f)))
    }

    /// Returns the folders of the last look, each with the time it was changed.
    fn folders(&self) -> rusqlite::Result<HashMap<String, i64>> {
        let mut rows = self.db.prepare("SELECT path, changed_ms FROM folders")?;
        let rows = rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect()
    }

    /// Brings the index in line with what is on the disk, and returns what
    /// changed.
    ///
    /// `goes_on` is asked now and then. When it returns false, the work stops and
    /// keeps what it has, and the next time goes on from there.
    pub fn update(
        &mut self,
        folders: &[PathBuf],
        goes_on: &dyn Fn() -> bool,
    ) -> Result<Change, String> {
        self.update_inner(folders, goes_on)
            .map_err(|e| e.to_string())
    }

    /// The work of `update`, with the errors of the database as they are.
    fn update_inner(
        &mut self,
        folders: &[PathBuf],
        goes_on: &dyn Fn() -> bool,
    ) -> rusqlite::Result<Change> {
        // `known` holds all pages of the index. Each folder takes its own out
        // of it, so what is left at the end has no folder any more.
        let mut change = Change::default();
        let before = self.folders()?;
        let mut known: HashMap<String, (i64, i64)> = {
            let mut rows = self.db.prepare("SELECT path, id, changed_ms FROM pages")?;
            let rows = rows.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for folder in folders {
            let stamp = changed_ms(folder);
            let tx = self.db.transaction()?;
            let list = folder.is_file().then(|| super::text_of(folder));
            let list = list.map(Option::unwrap_or_default);
            let prefix = match list {
                Some(_) => format!("{}{}", key(folder), super::ONE_OF),
                None => format!("{}/", key(folder)),
            };
            // One long file is read once and not for each of its pages.
            let one = |path: &Path| match &list {
                Some(list) => {
                    super::others::package(list, path.to_str()?.split_once(super::ONE_OF)?.1)
                }
                None => read(path),
            };
            let mut here: HashMap<String, (i64, i64)> = HashMap::new();
            known.retain(|path, facts| {
                let is_here = path.starts_with(&prefix);
                if is_here {
                    here.insert(path.clone(), *facts);
                }
                !is_here
            });
            if before.get(&key(folder)) == Some(&stamp) {
                continue;
            }
            let files = super::pages_in(folder);
            let mut stopped = false;
            for (nth, (path, changed)) in files.iter().enumerate() {
                if nth % 32 == 0 && !goes_on() {
                    stopped = true;
                    break;
                }
                let changed = *changed;
                let old = here.remove(&key(path));
                if old.is_some_and(|(_, before)| before == changed) {
                    continue;
                }
                if let Some((id, _)) = old {
                    forget(&tx, id)?;
                }
                if let Some(page) = one(path) {
                    keep(&tx, path, changed, &page)?;
                    change.added += 1;
                }
            }
            // Only a folder that was read to its end gets its new time. After a
            // stop it still counts as behind, so the next time looks at it
            // again.
            if !stopped {
                for (id, _) in here.into_values() {
                    forget(&tx, id)?;
                    change.removed += 1;
                }
                tx.execute(
                    "INSERT OR REPLACE INTO folders (path, changed_ms) VALUES (?1, ?2)",
                    params![key(folder), stamp],
                )?;
            }
            tx.commit()?;
            if stopped {
                return Ok(change);
            }
        }
        // What is left stands in a folder that isn't there any more.
        let tx = self.db.transaction()?;
        for (id, _) in known.into_values() {
            forget(&tx, id)?;
            change.removed += 1;
        }
        for old in before.keys() {
            if !folders.iter().any(|f| key(f) == *old) {
                tx.execute("DELETE FROM folders WHERE path = ?1", [old])?;
            }
        }
        tx.commit()?;
        Ok(change)
    }

    // ============================================================================
    // Public API: Meaning
    // ============================================================================

    /// Gives pages that have none a vector of what they are about, so that "my
    /// screen goes dark" finds the page on dimming.
    ///
    /// `most` is how many pages it does at a time. It returns how many are left.
    /// The title and the first line are enough for this, and make it a minute for
    /// a whole system instead of an hour.
    pub fn learn(&mut self, model: &dyn Embedder, most: usize) -> Result<usize, String> {
        let text = |e: rusqlite::Error| e.to_string();
        let same = "SELECT 1 FROM facts WHERE name = 'model' AND value = ?1";
        // Vectors of two models can not be compared. With another model than
        // the last time, all of them are made again.
        if !self
            .db
            .prepare(same)
            .and_then(|mut row| row.exists([model.model()]))
            .map_err(text)?
        {
            self.db.execute("DELETE FROM meanings", []).map_err(text)?;
            self.db
                .execute(
                    "INSERT OR REPLACE INTO facts (name, value) VALUES ('model', ?1)",
                    [model.model()],
                )
                .map_err(text)?;
        }
        let waiting: Vec<(i64, String)> = {
            let mut rows = self
                .db
                .prepare(
                    "SELECT id, path FROM pages WHERE id NOT IN (SELECT page FROM meanings)
                     ORDER BY kind, id",
                )
                .map_err(text)?;
            let rows = rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?)));
            rows.and_then(|rows| rows.collect()).map_err(text)?
        };
        let now = &waiting[..waiting.len().min(most)];
        for some in now.chunks(BATCH) {
            let told: Vec<String> = some
                .iter()
                .map(|(_, path)| {
                    let page = read(Path::new(path));
                    let about = page.map(|p| in_a_line(&p)).unwrap_or_default();
                    format!("search_document: {about}")
                })
                .collect();
            let vectors = model.embed(&told)?;
            let tx = self.db.transaction().map_err(text)?;
            for ((id, _), mut vector) in some.iter().zip(vectors) {
                meaning::normalise(&mut vector);
                let bytes: Vec<u8> = vector.iter().flat_map(|n| n.to_le_bytes()).collect();
                tx.execute(
                    "INSERT OR REPLACE INTO meanings (page, vector) VALUES (?1, ?2)",
                    params![id, bytes],
                )
                .map_err(text)?;
            }
            tx.commit().map_err(text)?;
        }
        Ok(waiting.len() - now.len())
    }

    /// The pages that are about the same, nearest first.
    ///
    /// Each comes with how near it is, and those that are not nearer than NEAR
    /// are left out. Returns `None` if there are no vectors yet, or if the
    /// model fails.
    fn nearest(&self, question: &str, model: &dyn Embedder) -> Option<Vec<(i64, f32)>> {
        let has_some = self
            .db
            .prepare("SELECT 1 FROM meanings LIMIT 1")
            .and_then(|mut row| row.exists([]));
        if !has_some.unwrap_or(false) {
            return None;
        }
        let asked = model.embed(&[format!("search_query: {question}")]).ok()?;
        let mut asked = asked.into_iter().next()?;
        meaning::normalise(&mut asked);
        let mut rows = self.db.prepare("SELECT page, vector FROM meanings").ok()?;
        let all = rows
            .query_map([], |r| {
                let near = meaning::dot(&asked, &meaning::floats(&r.get::<_, Vec<u8>>(1)?));
                Ok((r.get::<_, i64>(0)?, near))
            })
            .ok()?;
        let mut all: Vec<(i64, f32)> = all.flatten().filter(|(_, near)| *near > NEAR).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.truncate(40);
        Some(all)
    }

    // ============================================================================
    // Public API: Asking
    // ============================================================================

    /// The pieces that fit the question best, no page more than twice. With
    /// the small model there, a page can also fit by what it is about.
    ///
    /// `most` is how many pieces to return. The list is empty if nothing fits
    /// or the index can not be read.
    pub fn ask(&self, question: &str, model: Option<&dyn Embedder>, most: usize) -> Vec<Found> {
        let words = super::words_of(question);
        let near = model.and_then(|model| self.nearest(question, model));
        self.find_inner(&words, &near.unwrap_or_default(), most)
            .unwrap_or_default()
    }

    /// The same, by words alone.
    ///
    /// `words` come from `words_of` in `mod.rs`.
    pub fn find(&self, words: &[String], most: usize) -> Vec<Found> {
        self.find_inner(words, &[], most).unwrap_or_default()
    }

    // ============================================================================
    // Internal Helpers: Finding and Sorting
    // ============================================================================

    /// The work of `ask` and `find`. `near` holds the pages that fit by
    /// meaning, and it is empty without the model.
    fn find_inner(
        &self,
        words: &[String],
        near: &[(i64, f32)],
        most: usize,
    ) -> rusqlite::Result<Vec<Found>> {
        // Each word is put in quotes, so that a sign in it is not read as an
        // order for the search.
        let quoted: Vec<String> = words
            .iter()
            .map(|word| format!("\"{}\"", word.replace('"', "")))
            .filter(|word| word.len() > 2)
            .collect();
        let mut hits = match quoted.is_empty() {
            true => Vec::new(),
            false => self.with_words(&quoted.join(" OR "))?,
        };
        // Of two that fit alike, the one written for everyone.
        // The rating of SQLite is below zero, and lower is better. So a factor
        // over 1 makes a hit better.
        for hit in &mut hits {
            hit.far *= match hit.kind {
                Kind::Help => 1.25,
                Kind::Man => 1.0,
                Kind::Package => 0.9,
                Kind::Setting => 0.8,
                // Mostly for who builds the program.
                Kind::Notes => 0.6,
            };
        }
        hits.sort_by(|a, b| a.far.total_cmp(&b.far));
        self.together(&mut hits, near)?;
        // Without the small model, the title has to say it.
        let stems = |text: &str| -> Vec<String> {
            let words = super::words_of(text).into_iter();
            words.map(|w| w.chars().take(5).collect()).collect()
        };
        let wanted = stems(&words.join(" "));
        let in_the_title = |title: &str| {
            let there = stems(title);
            wanted.iter().filter(|w| there.contains(w)).count() * 2 >= wanted.len()
        };
        let mut found: Vec<Found> = Vec::new();
        // The pages that were read for this answer. Two pieces of one page need
        // only one look at the disk.
        let mut open: HashMap<PathBuf, (String, Vec<Part>)> = HashMap::new();
        for hit in hits {
            if found.len() >= most {
                break;
            }
            // Only of the best page more than one piece.
            let most_of_it = match found.first().is_none_or(|first| first.path == hit.path) {
                true => 2,
                false => 1,
            };
            if found.iter().filter(|f| f.path == hit.path).count() >= most_of_it {
                continue;
            }
            if !open.contains_key(&hit.path) {
                let Some(page) = read(&hit.path) else {
                    continue;
                };
                let pieces = pieces_of(&page);
                open.insert(hit.path.clone(), (page.title, pieces));
            }
            let Some((title, pieces)) = open.get(&hit.path) else {
                continue;
            };
            let Some(piece) = pieces.get(hit.nth) else {
                continue;
            };
            found.push(Found {
                kind: hit.kind,
                page: title.clone(),
                part: piece.title.clone(),
                text: piece.text.clone(),
                path: hit.path,
                far: hit.far,
                fits: hit.fits || near.is_empty() && in_the_title(title),
                alike: near
                    .iter()
                    .find(|(page, _)| *page == hit.page)
                    .map_or(0.0, |(_, alike)| *alike),
            });
        }
        Ok(found)
    }

    /// Two lists into one: what stands high in either comes first, and what
    /// stands in both before that.
    ///
    /// It changes `hits`. After it `far` is no longer the rating of SQLite, but
    /// comes from the places in both lists. `fits` is true for a page that
    /// stands high in both.
    fn together(&self, hits: &mut Vec<Hit>, near: &[(i64, f32)]) -> rusqlite::Result<()> {
        if near.is_empty() {
            return Ok(());
        }
        // The first place gives the most, and each one after it a little less.
        // Only the places count, because the numbers of the two lists can not
        // be compared.
        let points = |at: usize| 1.0 / (10.0 + at as f64);
        // The place of a page is the place of its best piece.
        let mut by_words: Vec<i64> = Vec::new();
        for hit in hits.iter() {
            if !by_words.contains(&hit.page) {
                by_words.push(hit.page);
            }
        }
        let score = |page: i64| {
            let words = by_words.iter().position(|p| *p == page).map_or(0.0, points);
            let sense = near
                .iter()
                .position(|(p, _)| *p == page)
                .map_or(0.0, points);
            words + sense
        };
        for (page, _) in near {
            if by_words.contains(page) {
                continue;
            }
            let (path, kind) =
                self.db
                    .query_row("SELECT path, kind FROM pages WHERE id = ?1", [page], |r| {
                        Ok((PathBuf::from(r.get::<_, String>(0)?), Kind::of(r.get(1)?)))
                    })?;
            hits.push(Hit {
                page: *page,
                path,
                kind,
                nth: 0,
                far: 0.0,
                fits: false,
            });
        }
        for hit in hits.iter_mut() {
            let high = |at: Option<usize>| at.is_some_and(|at| at < 8);
            hit.fits = high(by_words.iter().position(|p| *p == hit.page))
                && high(near.iter().position(|(p, _)| *p == hit.page));
            hit.far = -score(hit.page);
        }
        hits.sort_by(|a, b| a.far.total_cmp(&b.far));
        Ok(())
    }

    /// Returns up to 60 pieces that have the words, best first. `words` is
    /// written in the language of the search in SQLite.
    fn with_words(&self, words: &str) -> rusqlite::Result<Vec<Hit>> {
        // The four numbers are the weights of title, about, part and body: a
        // word in the title counts eight times as much as one in the text.
        let mut rows = self.db.prepare(
            "SELECT pages.path, pages.kind, pieces.nth, bm25(words, 8.0, 5.0, 3.0, 1.0), pages.id
             FROM words JOIN pieces ON pieces.id = words.rowid
                        JOIN pages ON pages.id = pieces.page
             WHERE words MATCH ?1 ORDER BY 4 LIMIT 60",
        )?;
        let rows = rows.query_map([words], |r| {
            Ok(Hit {
                path: PathBuf::from(r.get::<_, String>(0)?),
                kind: Kind::of(r.get(1)?),
                nth: r.get::<_, i64>(2)? as usize,
                far: r.get(3)?,
                page: r.get(4)?,
                fits: false,
            })
        })?;
        rows.collect()
    }
}

// ============================================================================
// Internal Helpers: Pages and Pieces
// ============================================================================

/// A piece that was found, before its text is read. `nth` is its number in the
/// page, and the other fields mean the same as in `Found`.
struct Hit {
    page: i64,
    path: PathBuf,
    kind: Kind,
    nth: usize,
    far: f64,
    fits: bool,
}

/// Returns what the page is about, for the model: "Dim the screen: Make it
/// darker to save power."
fn in_a_line(page: &Page) -> String {
    let first = page.parts.first().and_then(|part| part.text.lines().next());
    let about = match page.about.is_empty() {
        true => first.unwrap_or_default(),
        false => &page.about,
    };
    format!("{}: {about}", page.title)
}

/// Returns the path as text, as it stands in the database.
fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Returns when a file or folder was last changed, in milliseconds since 1970.
/// It is 0 if that can not be read.
pub(super) fn changed_ms(path: &Path) -> i64 {
    let changed = path.metadata().and_then(|m| m.modified()).ok();
    changed
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// Takes a page with its pieces, words and vector out of the index.
fn forget(db: &Connection, page: i64) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM words WHERE rowid IN (SELECT id FROM pieces WHERE page = ?1)",
        [page],
    )?;
    db.execute("DELETE FROM pieces WHERE page = ?1", [page])?;
    db.execute("DELETE FROM meanings WHERE page = ?1", [page])?;
    db.execute("DELETE FROM pages WHERE id = ?1", [page])?;
    Ok(())
}

/// Puts a page into the index, piece by piece. `changed` is the number that
/// shows later whether it is still the same.
fn keep(db: &Connection, path: &Path, changed: i64, page: &Page) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO pages (path, changed_ms, kind) VALUES (?1, ?2, ?3)",
        params![key(path), changed, page.kind.number()],
    )?;
    let id = db.last_insert_rowid();
    for (nth, piece) in pieces_of(page).iter().enumerate() {
        db.execute(
            "INSERT INTO pieces (page, nth) VALUES (?1, ?2)",
            params![id, nth as i64],
        )?;
        // The words get the same id as their piece, and that is how the two
        // tables belong together.
        db.execute(
            "INSERT INTO words (rowid, title, about, part, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                db.last_insert_rowid(),
                page.title,
                page.about,
                piece.title,
                piece.text
            ],
        )?;
    }
    Ok(())
}

/// Cuts a page in pieces of a size that a model can read: along its own titles
/// first, and a long part between its lines. A single line is never cut, so a
/// piece can be longer than PIECE.
fn pieces_of(page: &Page) -> Vec<Part> {
    let mut all = Vec::new();
    for part in &page.parts {
        let mut text = String::new();
        for line in part.text.lines() {
            if !text.is_empty() && text.len() + line.len() > PIECE {
                all.push(Part {
                    title: part.title.clone(),
                    text: std::mem::take(&mut text),
                });
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(line);
        }
        if !text.is_empty() {
            all.push(Part {
                title: part.title.clone(),
                text,
            });
        }
    }
    all
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns the source of a small help page.
    fn help(title: &str, text: &str) -> String {
        format!("<page id=\"x\"><title>{title}</title><p>{text}</p></page>")
    }

    /// Pages are found by their words, and after a change on the disk the index
    /// has the new page and not the old one.
    #[test]
    fn a_page_is_found_read_new_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().join("share");
        let pages = share.join("help/C/kitchen");
        let man = share.join("man/man1");
        std::fs::create_dir_all(&pages).unwrap();
        std::fs::create_dir_all(&man).unwrap();
        std::fs::write(
            pages.join("kettle.page"),
            help("Use the kettle", "Boil the water."),
        )
        .unwrap();
        std::fs::write(
            man.join("pot.1"),
            ".SH NAME\npot \\- warm some soup\n.SH DESCRIPTION\nWarms soup, not water.\n",
        )
        .unwrap();
        let folders = super::super::folders(&share, &dir.path().join("status"));
        assert_eq!(folders.len(), 2);
        let mut shelf = Shelf::open(&dir.path().join("m.db")).unwrap();
        assert!(shelf.is_behind(&folders));
        let all = Change {
            added: 2,
            removed: 0,
        };
        assert_eq!(shelf.update(&folders, &|| true).unwrap(), all);
        assert!(!shelf.is_behind(&folders));
        let ask = |shelf: &Shelf, word: &str| -> Vec<String> {
            let found = shelf.find(&[word.to_string()], 5);
            found.into_iter().map(|f| f.page).collect()
        };
        assert_eq!(ask(&shelf, "water"), ["Use the kettle", "pot(1)"]);
        assert_eq!(ask(&shelf, "soups"), ["pot(1)", "pot(1)"]);

        // An update of the system brings a new page and takes one off.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::remove_file(man.join("pot.1")).unwrap();
        std::fs::write(pages.join("new"), help("Use the kettle", "Boil the milk.")).unwrap();
        std::fs::rename(pages.join("new"), pages.join("kettle.page")).unwrap();
        assert!(shelf.is_behind(&folders));
        let change = Change {
            added: 1,
            removed: 1,
        };
        assert_eq!(shelf.update(&folders, &|| true).unwrap(), change);
        assert_eq!(ask(&shelf, "soup"), Vec::<String>::new());
        assert_eq!(ask(&shelf, "milk"), ["Use the kettle"]);
        assert_eq!(ask(&shelf, "water"), Vec::<String>::new());
    }

    /// When it has to stop in the middle, the index keeps what it has and is
    /// complete after the next time.
    #[test]
    fn it_stops_when_the_person_comes_back_and_goes_on_later() {
        let dir = tempfile::tempdir().unwrap();
        let pages = dir.path().join("help/C/kitchen");
        std::fs::create_dir_all(&pages).unwrap();
        for nth in 0..40 {
            let text = help(&format!("Page {nth}"), "Tea.");
            std::fs::write(pages.join(format!("{nth}.page")), text).unwrap();
        }
        let folders = super::super::folders(dir.path(), &dir.path().join("status"));
        let mut shelf = Shelf::open(&dir.path().join("m.db")).unwrap();
        let asked = std::cell::Cell::new(0);
        let first = |_: ()| {
            asked.set(asked.get() + 1);
            asked.get() < 2
        };
        shelf.update(&folders, &|| first(())).unwrap();
        assert_eq!(shelf.pages(), 32);
        assert!(shelf.is_behind(&folders));
        shelf.update(&folders, &|| true).unwrap();
        assert_eq!(shelf.pages(), 40);
        assert!(!shelf.is_behind(&folders));
    }
}

// END OF FILE
