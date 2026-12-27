//! The manuals and help pages that are on this computer.
//!
//! They belong to the versions that are installed, they are there without a
//! network, and nothing about the person has to leave the computer to read
//! them. So he looks here first, and can name the page an answer came from.
//!
//! Only an index of the words is kept. The pages themselves are read when
//! they are needed, so what he says is always what stands there now.

mod man;
mod others;
mod page;
mod shelf;

use std::io::Read;
use std::path::{Path, PathBuf};

pub use shelf::{Change, Found, Shelf};

/// A piece of a page under its own title.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Written for everyone: the help of the desktop and its apps.
    Help,
    /// Written for the terminal.
    Man,
    /// What a package says of itself.
    Package,
    /// What came with it, in the folder for documents.
    Notes,
    /// What a setting does.
    Setting,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Help,
        Kind::Man,
        Kind::Package,
        Kind::Notes,
        Kind::Setting,
    ];

    fn number(self) -> i64 {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(0) as i64
    }

    fn of(number: i64) -> Self {
        *Self::ALL.get(number as usize).unwrap_or(&Kind::Man)
    }
}

/// A whole page.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub kind: Kind,
    /// "Enable or block firewall access", or "ufw(8)".
    pub title: String,
    /// The one line that says what it is.
    pub about: String,
    pub parts: Vec<Part>,
}

/// Nothing written for people is longer than this.
const MAX_BYTES: u64 = 4_000_000;

/// The text of a file, unpacked when it is packed.
fn text_of(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    match path.extension().is_some_and(|e| e == "gz") {
        true => flate2::read::GzDecoder::new(file)
            .take(MAX_BYTES)
            .read_to_end(&mut bytes),
        false => file.take(MAX_BYTES).read_to_end(&mut bytes),
    }
    .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Between the list of packages and the name of one of them.
const ONE_OF: char = '#';

/// The pages in one of the [`folders`], each with a number that changes when
/// the page does.
pub fn pages_in(folder: &Path) -> Vec<(PathBuf, i64)> {
    if folder.is_file() {
        let status = text_of(folder).unwrap_or_default();
        let place = |name: &str| PathBuf::from(format!("{}{ONE_OF}{name}", folder.display()));
        return others::packages(&status)
            .into_iter()
            .map(|(name, version)| (place(name), version))
            .collect();
    }
    let notes = folder.parent().is_some_and(|up| up.ends_with("doc"));
    let is_one = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Another name for a page that is here already.
        let is_link = path.symlink_metadata().is_ok_and(|m| m.is_symlink());
        let about_it = ["README", "FAQ", "NEWS.Debian"];
        !is_link && (!notes || about_it.iter().any(|start| name.starts_with(start)))
    };
    let mut all: Vec<(PathBuf, i64)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| is_one(path))
        .map(|path| (path.clone(), shelf::changed_ms(&path)))
        .collect();
    all.sort();
    all
}

/// Read one page from the disk.
pub fn read(path: &Path) -> Option<Page> {
    if let Some((list, name)) = path.to_str()?.split_once(ONE_OF) {
        return others::package(&text_of(Path::new(list))?, name);
    }
    let text = text_of(path)?;
    let file = path.file_name()?.to_str()?;
    if file.ends_with(".gschema.xml") {
        return others::settings(&text);
    }
    let folder = path.parent()?;
    if folder.parent().is_some_and(|up| up.ends_with("doc")) {
        let package = folder.file_name()?.to_str()?;
        return Some(others::notes(package, file, &text));
    }
    if path.extension().is_some_and(|e| e == "page") {
        let (title, parts) = page::read(&text)?;
        return Some(Page {
            kind: Kind::Help,
            about: String::new(),
            title,
            parts,
        });
    }
    let page = man::read(&text)?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    let name = name.trim_end_matches(".gz");
    let (name, section) = name.rsplit_once('.')?;
    let mut parts = page.parts;
    parts.insert(
        0,
        Part {
            title: String::new(),
            text: format!("{} - {}", page.names, page.about),
        },
    );
    Some(Page {
        kind: Kind::Man,
        title: format!("{name}({section})"),
        about: page.about,
        parts,
    })
}

/// The folders pages are kept in, below `/usr/share` and the like, and the
/// list of packages.
pub fn folders(share: &Path, packages: &Path) -> Vec<PathBuf> {
    let below = |folder: PathBuf| -> Vec<PathBuf> {
        let read = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        let mut all: Vec<PathBuf> = read.map(|e| e.path()).filter(|p| p.is_dir()).collect();
        all.sort();
        all
    };
    let mut all = below(share.join("help/C"));
    all.extend(below(share.join("man")).into_iter().filter(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.strip_prefix("man")
            .is_some_and(|nth| ["1", "4", "5", "6", "7", "8"].contains(&nth))
    }));
    all.extend(below(share.join("doc")));
    let settings = share.join("glib-2.0/schemas");
    all.extend(settings.is_dir().then_some(settings));
    all.extend(packages.is_file().then(|| packages.to_path_buf()));
    all
}

/// Words that every question has, and that say nothing about what it is about.
const EVERYDAY: &[&str] = &[
    "a",
    "about",
    "all",
    "am",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "been",
    "being",
    "best",
    "better",
    "but",
    "by",
    "can",
    "cant",
    "could",
    "did",
    "do",
    "does",
    "doing",
    "dont",
    "else",
    "ever",
    "every",
    "explain",
    "for",
    "from",
    "get",
    "gets",
    "give",
    "go",
    "good",
    "got",
    "had",
    "has",
    "have",
    "he",
    "her",
    "here",
    "him",
    "how",
    "i",
    "if",
    "im",
    "in",
    "into",
    "is",
    "it",
    "its",
    "just",
    "keep",
    "know",
    "let",
    "like",
    "look",
    "make",
    "may",
    "me",
    "mean",
    "means",
    "might",
    "more",
    "most",
    "much",
    "must",
    "my",
    "need",
    "no",
    "not",
    "of",
    "often",
    "ok",
    "on",
    "one",
    "ones",
    "only",
    "or",
    "our",
    "out",
    "please",
    "really",
    "recommend",
    "recommended",
    "say",
    "see",
    "should",
    "show",
    "so",
    "some",
    "someone",
    "something",
    "still",
    "sure",
    "tell",
    "than",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "things",
    "this",
    "those",
    "to",
    "too",
    "up",
    "us",
    "use",
    "used",
    "using",
    "very",
    "want",
    "was",
    "way",
    "we",
    "well",
    "were",
    "what",
    "whats",
    "when",
    "where",
    "which",
    "who",
    "whose",
    "why",
    "will",
    "with",
    "work",
    "would",
    "you",
    "your",
    // The subject of every page there is.
    "computer",
    "laptop",
    "linux",
    "pc",
    "system",
    "ubuntu",
];

/// The words to look for. When there are only everyday ones, those.
pub fn words_of(question: &str) -> Vec<String> {
    let low = question.to_lowercase().replace(['\'', '\u{2019}'], "");
    let all: Vec<String> = low
        .split(|c: char| !c.is_alphanumeric() && !['-', '_', '.', '/'].contains(&c))
        .map(|w| w.trim_matches(['-', '_', '.', '/']).to_string())
        .filter(|w| !w.is_empty())
        .collect();
    let telling = |w: &&String| !EVERYDAY.contains(&w.as_str());
    let some: Vec<String> = all.iter().filter(telling).cloned().collect();
    match some.is_empty() {
        true => all,
        false => some,
    }
}
