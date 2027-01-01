//! Find files and folders by name, kind and age.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::core::text::is_typo_of;

/// Stop after this long and answer with what was found.
const TIME_LIMIT: Duration = Duration::from_secs(3);

/// Folders full of machine-made files, never what someone is looking for.
pub(crate) const NOISE: &[&str] = &[
    "node_modules",
    "target",
    "__pycache__",
    "venv",
    "site-packages",
    "vendor",
    "snap",
    "lost+found",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Picture,
    Video,
    Audio,
    Document,
    Spreadsheet,
    Presentation,
    Pdf,
    Archive,
    Code,
    Folder,
}

impl Kind {
    /// Whether a file is one of these, going by its ending.
    pub fn fits(self, path: &Path) -> bool {
        path.file_name().is_some_and(|name| {
            kind_fits(Some(self), &name.to_string_lossy().to_lowercase(), false)
        })
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Picture => &[
                "jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "svg", "tif", "tiff",
            ],
            Kind::Video => &["mp4", "mkv", "mov", "avi", "webm", "m4v"],
            Kind::Audio => &["mp3", "flac", "wav", "ogg", "m4a", "opus", "aac"],
            Kind::Document => &["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "epub"],
            Kind::Spreadsheet => &["xls", "xlsx", "ods", "csv"],
            Kind::Presentation => &["ppt", "pptx", "odp"],
            Kind::Pdf => &["pdf"],
            Kind::Archive => &["zip", "tar", "gz", "xz", "7z", "rar", "bz2"],
            Kind::Code => &[
                "rs", "py", "js", "ts", "c", "cpp", "h", "java", "go", "sh", "html", "css",
            ],
            Kind::Folder => &[],
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Kind::Picture => "pictures",
            Kind::Video => "videos",
            Kind::Audio => "songs",
            Kind::Document => "documents",
            Kind::Spreadsheet => "spreadsheets",
            Kind::Presentation => "presentations",
            Kind::Pdf => "PDFs",
            Kind::Archive => "archives",
            Kind::Code => "code files",
            Kind::Folder => "folders",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    /// Words that should appear in the name. Empty matches every name.
    pub words: Vec<String>,
    pub kind: Option<Kind>,
    /// Only files changed at or after this moment.
    pub changed_since: Option<SystemTime>,
    pub larger_than: Option<u64>,
    /// Prefer big files over recent ones.
    pub largest_first: bool,
    /// Each word is one of the name, and not only letters somewhere in it.
    pub whole_words: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub is_folder: bool,
    pub size: u64,
    pub changed: SystemTime,
    score: u32,
}

impl Hit {
    /// Has exactly this name, with or without an ending.
    pub fn is_called(&self, name: &str) -> bool {
        let same = |part: Option<&std::ffi::OsStr>| {
            part.is_some_and(|part| part.to_string_lossy().to_lowercase() == name.to_lowercase())
        };
        same(self.path.file_name()) || !self.is_folder && same(self.path.file_stem())
    }
}

/// Look through `root`, best match first.
pub fn search(root: &Path, query: &Query, limit: usize) -> Vec<Hit> {
    first_of(root, std::slice::from_ref(query), limit)
}

/// What the first of these finds that finds anything.
pub fn first_of(root: &Path, queries: &[Query], limit: usize) -> Vec<Hit> {
    first_outside(root, queries, limit, &[])
}

/// The same, and nothing inside of the `closed` ones. The folders are looked
/// through once for all of the queries, as they are now.
pub fn first_outside(root: &Path, queries: &[Query], limit: usize, closed: &[PathBuf]) -> Vec<Hit> {
    let words: Vec<Vec<String>> = queries
        .iter()
        .map(|q| q.words.iter().map(|w| w.to_lowercase()).collect())
        .collect();
    let mut found: Vec<Vec<Hit>> = vec![Vec::new(); queries.len()];
    each_below(root, closed, &mut |path, name, meta| {
        let changed = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        for ((query, words), hits) in queries.iter().zip(&words).zip(&mut found) {
            if !kind_fits(query.kind, name, meta.is_dir())
                || query.changed_since.is_some_and(|since| changed < since)
                || query.larger_than.is_some_and(|size| meta.len() < size)
                || (meta.is_dir() && (query.larger_than.is_some() || query.largest_first))
            {
                continue;
            }
            let Some(score) = score(name, words, query.whole_words) else {
                continue;
            };
            hits.push(Hit {
                path: path.to_path_buf(),
                is_folder: meta.is_dir(),
                size: meta.len(),
                changed,
                score,
            });
        }
    });
    let first = queries.iter().zip(found).find(|(_, hits)| !hits.is_empty());
    let Some((query, mut hits)) = first else {
        return Vec::new();
    };
    hits.sort_by(|a, b| {
        let by_size = if query.largest_first {
            b.size.cmp(&a.size)
        } else {
            std::cmp::Ordering::Equal
        };
        b.score
            .cmp(&a.score)
            .then(by_size)
            .then(b.changed.cmp(&a.changed))
            .then(a.path.cmp(&b.path))
    });
    hits.truncate(limit);
    hits
}

/// Shows each file and folder below `root` to `see`, with its name in small
/// letters. Hidden ones, links and the `closed` folders are left out.
pub fn each_below(
    root: &Path,
    closed: &[PathBuf],
    see: &mut dyn FnMut(&Path, &str, &std::fs::Metadata),
) {
    let real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let is_closed = |folder: &Path| {
        let below = folder.strip_prefix(root).unwrap_or(folder);
        let place = real.join(below);
        closed.iter().any(|closed| place.starts_with(closed))
    };
    let started = Instant::now();
    // Nearby folders first, so running out of time costs the deep ones.
    let mut folders = VecDeque::from([root.to_path_buf()]);
    while let Some(folder) = folders.pop_front() {
        if started.elapsed() > TIME_LIMIT {
            break;
        }
        if is_closed(&folder) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            // Links are not followed: they repeat files and can go in circles.
            let Ok(meta) = entry.metadata() else { continue };
            if name.starts_with('.') || meta.is_symlink() {
                continue;
            }
            if meta.is_dir() && !NOISE.contains(&name.as_str()) {
                folders.push_back(entry.path());
            }
            see(&entry.path(), &name, &meta);
        }
    }
}

fn kind_fits(kind: Option<Kind>, name: &str, is_folder: bool) -> bool {
    match kind {
        None => true,
        Some(Kind::Folder) => is_folder,
        Some(kind) => {
            !is_folder
                && name
                    .rsplit_once('.')
                    .is_some_and(|(_, ext)| kind.extensions().contains(&ext))
        }
    }
}

/// How well a name fits. Every word has to be there in some form.
fn score(name: &str, words: &[String], whole: bool) -> Option<u32> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let parts: Vec<&str> = stem.split(|c: char| !c.is_alphanumeric()).collect();
    let mut total = 0;
    for word in words {
        // "resumes" should find "resume.pdf".
        let singular = word.strip_suffix('s').filter(|w| w.len() >= 3);
        total += if name == word || stem == word {
            10
        } else if parts.contains(&word.as_str()) {
            8
        } else if singular.is_some_and(|w| parts.contains(&w)) {
            7
        } else if whole {
            return None;
        } else if name.contains(word.as_str()) {
            5
        } else if parts.iter().any(|part| is_typo_of(word, part)) {
            2
        } else {
            return None;
        };
    }
    Some(total)
}

/// A size the way people say it.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1000.0 && unit < UNITS.len() - 1 {
        size /= 1000.0;
        unit += 1;
    }
    if unit == 0 || size >= 10.0 {
        format!("{size:.0} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, size) in [
            ("Documents/Resume 2026.pdf", 10),
            ("Documents/old/resume.docx", 20),
            ("Documents/budget.xlsx", 30),
            ("Pictures/beach-trip.jpg", 5_000),
            ("Pictures/résumé photo.png", 40),
            (".secret/resume.txt", 1),
            ("code/node_modules/resume.js", 1),
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![0u8; size]).unwrap();
        }
        dir
    }

    fn names(dir: &tempfile::TempDir, query: Query) -> Vec<String> {
        search(dir.path(), &query, 10)
            .iter()
            .map(|h| h.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn finds_by_name_and_skips_hidden_and_generated_folders() {
        let dir = tree();
        let query = Query {
            words: words("resume"),
            ..Query::default()
        };
        assert_eq!(names(&dir, query), ["resume.docx", "Resume 2026.pdf"]);
    }

    #[test]
    fn every_word_must_fit_and_typos_are_forgiven() {
        let dir = tree();
        let find = |text: &str| {
            names(
                &dir,
                Query {
                    words: words(text),
                    ..Query::default()
                },
            )
        };
        assert_eq!(find("beach trip"), ["beach-trip.jpg"]);
        assert_eq!(find("bugdet"), ["budget.xlsx"]);
        assert!(find("beach budget").is_empty());
    }

    #[test]
    fn filters_by_kind_size_and_age() {
        let dir = tree();
        let pictures = Query {
            kind: Some(Kind::Picture),
            largest_first: true,
            ..Query::default()
        };
        assert_eq!(names(&dir, pictures)[0], "beach-trip.jpg");
        let big = Query {
            larger_than: Some(1_000),
            ..Query::default()
        };
        assert_eq!(names(&dir, big), ["beach-trip.jpg"]);
        let future = Query {
            changed_since: Some(SystemTime::now() + Duration::from_secs(60)),
            ..Query::default()
        };
        assert!(names(&dir, future).is_empty());
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1_500), "1.5 KB");
        assert_eq!(human_size(25_000_000), "25 MB");
    }
}
