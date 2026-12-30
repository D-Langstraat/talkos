// ============================================================================
// File: talkos-core/src/core/files/media.rs
// Module: Media Search
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Finds music and films by name, whatever their files are called.
//
//   - The problem: "S04E07", "4x07", "07 - Title", "Season 4/Title.mkv",
//     dots, underscores and a tail of technical words. Everybody's files are
//     named by somebody else.
//   - How: this reads what a name holds, from the file and from the folders
//     around it, and compares words instead of names.
//   - Privacy and speed: Only names are read, never what is in a file. The
//     one exception is a file that has no title in its name: then the title
//     and the album that it carries inside are used (see `tags.rs`).
//   - Keep the words "Only names are read" up to date. A test in os_canon.rs
//     looks for them here, because Paco tells people the same.
//   - Steps: `look_in` makes an `Item` of every file, `Wanted::read` does the
//     same for what the user said, and `find` brings the two together.
//   - Used by: the player and what remembers the episodes of a show.
// ============================================================================

use super::find::NOISE;
use super::tags;
use crate::core::text::is_typo_of;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const AUDIO: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "m4a", "opus", "aac", "wma", "aif", "aiff", "ape", "wv",
    "alac",
];
const VIDEO: &[&str] = &[
    "mp4", "mkv", "avi", "m4v", "mov", "webm", "wmv", "mpg", "mpeg", "ts", "m2ts", "vob", "flv",
    "ogv", "divx",
];
/// What Windows shows for a song on an audio CD. There is no music in it.
const MARKERS: &str = "cda";

/// Where someone's technical notes in a name begin.
const TAIL: &[&str] = &[
    "480p",
    "576p",
    "720p",
    "1080p",
    "1080i",
    "2160p",
    "4k",
    "uhd",
    "hdr",
    "x264",
    "x265",
    "h264",
    "h265",
    "hevc",
    "avc",
    "xvid",
    "divx",
    "web",
    "webrip",
    "webdl",
    "bluray",
    "brrip",
    "bdrip",
    "dvdrip",
    "dvd",
    "hdtv",
    "hdrip",
    "aac",
    "ac3",
    "dts",
    "ddp5",
    "dd5",
    "amzn",
    "nf",
    "hulu",
    "dsnp",
    "proper",
    "repack",
    "internal",
    "remux",
    "10bit",
    "8bit",
    "multi",
    "subbed",
    "dubbed",
    "320kbps",
    "256kbps",
    "192kbps",
    "128kbps",
    "remastered",
];

/// The walk through one folder stops after this, and keeps what it has.
/// `look_in` waits twice as long before it gives up on a folder.
const PATIENCE: Duration = Duration::from_secs(4);
/// The walk also stops soon after this many files.
const MOST: usize = 60_000;

/// What a file is, by the ending of its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Audio,
    Video,
}

/// One song, episode or film, with everything that its name says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub kind: Kind,
    /// The show or the album.
    pub of: String,
    /// What the folder is called, when the file says something else.
    pub also: String,
    /// All files of one show or album have the same.
    pub group: String,
    /// Whoever made the album, when a folder above says so.
    pub by: String,
    pub season: Option<u32>,
    pub disc: Option<u32>,
    /// The episode, or the track.
    pub number: Option<u32>,
    /// The last episode, when one file holds more than one.
    pub last: Option<u32>,
    /// Empty when the name holds none.
    pub title: String,
    /// Only a marker for a song that isn't here.
    pub empty_marker: bool,
}

// ============================================================================
// Public API: Items
// ============================================================================

impl Item {
    /// "season 4, episode 7: The Trip" or "The Trip".
    ///
    /// What is known decides which of the two it is. Without any of it, this is
    /// the name of the file.
    pub fn in_words(&self) -> String {
        let place = match (self.kind, self.season, self.number) {
            (Kind::Video, Some(season), Some(number)) => {
                format!("season {season}, episode {number}")
            }
            (Kind::Video, None, Some(number)) => format!("episode {number}"),
            (Kind::Audio, _, Some(number)) if self.title.is_empty() => format!("track {number}"),
            _ => String::new(),
        };
        match (place.is_empty(), self.title.is_empty()) {
            (true, true) => self
                .path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            (true, false) => self.title.clone(),
            (false, true) => place,
            (false, false) => format!("{place}: {}", self.title),
        }
    }

    /// Returns the key for sorting: season, disc, number, then path. What has
    /// no season or number comes last, and what has no disc comes first.
    fn order(&self) -> (u32, u32, u32, PathBuf) {
        let last = u32::MAX;
        (
            self.season.unwrap_or(last),
            self.disc.unwrap_or(0),
            self.number.unwrap_or(last),
            self.path.clone(),
        )
    }
}

/// What a folder had to say.
#[derive(Debug)]
pub enum Look {
    Found(Vec<Item>),
    /// It didn't answer in time, as with a share whose computer is off.
    NoAnswer,
    NotThere,
}

// ============================================================================
// Public API: Looking in a Folder
// ============================================================================

/// All music and films under a folder. A share can hang for minutes, so this
/// waits a moment and then goes on without it.
///
/// `root` is the folder. The items come with the titles from inside the files
/// where a name has none.
pub fn look_in(root: &Path) -> Look {
    // The work is done in a thread of its own that sends its result back.
    // Waiting for a message can have an end, and waiting for a hanging disk can
    // not.
    let (send, receive) = mpsc::channel();
    let folder = root.to_path_buf();
    // Stays behind when the folder never answers. It holds nothing up.
    std::thread::spawn(move || {
        let all = folder.is_dir().then(|| {
            let files = walk(&folder);
            let mut items: Vec<Item> = files.iter().filter_map(|f| read(&folder, f)).collect();
            read_titles(&mut items);
            items
        });
        let _ = send.send(all);
    });
    match receive.recv_timeout(PATIENCE * 2) {
        Ok(Some(items)) => Look::Found(items),
        Ok(None) => Look::NotThere,
        Err(_) => Look::NoAnswer,
    }
}

/// One file, with what its name says.
///
/// `root` is the folder that the search started from: the folders between it
/// and the file are read too. Returns `None` if the file is no music or film.
pub fn one(root: &Path, file: &Path) -> Option<Item> {
    read(root, file)
}

/// Returns all music and film files below `root`, sorted by path. Hidden files,
/// links and folders full of noise are left out.
fn walk(root: &Path) -> Vec<PathBuf> {
    let started = Instant::now();
    let mut files = Vec::new();
    // The nearest folders come first. If the time runs out, what is missing
    // lies deep down. Links are not followed, so this can not go in circles.
    let mut folders = std::collections::VecDeque::from([root.to_path_buf()]);
    while let Some(folder) = folders.pop_front() {
        if started.elapsed() > PATIENCE || files.len() > MOST {
            break;
        }
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !NOISE.contains(&name.as_str()) {
                    folders.push_back(entry.path());
                }
            } else if kind_of(&entry.path()).is_some() {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    files
}

/// Tells from the ending of the name whether this is music or film. Returns
/// `None` for anything else.
fn kind_of(path: &Path) -> Option<Kind> {
    let ending = path.extension()?.to_string_lossy().to_lowercase();
    let ending = ending.as_str();
    if AUDIO.contains(&ending) || ending == MARKERS {
        return Some(Kind::Audio);
    }
    VIDEO.contains(&ending).then_some(Kind::Video)
}

// ============================================================================
// Internal Helpers: Words and Numbers in a Name
// ============================================================================

/// The numbers in a name, and the words around them.
///
/// `before` holds the words in front of the first number, and `after` those
/// behind the last one. Without any number, all words are in `after`.
#[derive(Debug, Default, PartialEq)]
struct Numbers {
    season: Option<u32>,
    episode: Option<u32>,
    disc: Option<u32>,
    before: Vec<String>,
    after: Vec<String>,
}

/// The words of a name, as they are written. Dots and underscores stand for
/// spaces where there are no real ones.
fn words_of(name: &str) -> Vec<String> {
    let spaced = name.contains(' ');
    let mut text = String::new();
    let mut depth = 0;
    let mut inside = String::new();
    for c in name.chars() {
        match c {
            // What stands in brackets is a note, unless it is all there is.
            '[' | '(' | '{' => {
                depth += 1;
                inside.clear();
            }
            ']' | ')' | '}' if depth > 0 => {
                depth -= 1;
                if !is_a_note(&inside) {
                    text.push(' ');
                    text.push_str(&inside);
                    text.push(' ');
                }
            }
            _ if depth > 0 => inside.push(c),
            '_' => text.push(' '),
            '.' if !spaced => text.push(' '),
            '\u{2013}' | '\u{2014}' => text.push('-'),
            _ => text.push(c),
        }
    }
    // A bracket that was never closed: what follows it is kept.
    if depth > 0 {
        text.push(' ');
        text.push_str(&inside);
    }
    text.split_whitespace().map(str::to_string).collect()
}

/// Returns true for text that says nothing about the title: a year, a technical
/// word, nothing at all, or a check number of eight signs.
fn is_a_note(text: &str) -> bool {
    let low = text.trim().to_lowercase();
    let year = low.len() == 4
        && (low.starts_with("19") || low.starts_with("20"))
        && low.chars().all(|c| c.is_ascii_digit());
    year || low.is_empty()
        || low
            .split([' ', '.', '-', '_', ','])
            .any(|w| TAIL.contains(&w))
        || low.chars().all(|c| c.is_ascii_hexdigit()) && low.len() == 8
}

/// Reads a number of up to three digits, with or without signs around it. A
/// longer one is more likely a year, so it gives `None`.
fn number(text: &str) -> Option<u32> {
    let text = text.trim_matches(|c: char| !c.is_alphanumeric());
    (!text.is_empty() && text.len() <= 3 && text.chars().all(|c| c.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// "s04e07", "4x07", "s4e7e8".
///
/// Returns season and episode, or `None` if the word is something else.
fn both(word: &str) -> Option<(u32, u32)> {
    let low = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let split = |low: &str, by: char| -> Option<(u32, u32)> {
        let (season, episode) = low.split_once(by)?;
        let digits: String = episode.chars().take_while(char::is_ascii_digit).collect();
        let rest = &episode[digits.len()..];
        // What follows the digits has to be another episode, a range or a
        // version, as in "s04e07v2". With an "x", an episode over 99 is not
        // taken.
        let sensible = rest.is_empty() || rest.starts_with(['e', '-', 'v']);
        (season.len() <= 2 && digits.len() <= 3 && sensible)
            .then(|| Some((season.parse().ok()?, digits.parse().ok()?)))
            .flatten()
    };
    match low.strip_prefix('s') {
        Some(rest) => split(rest, 'e'),
        None => split(&low, 'x').filter(|(_, e)| *e < 100),
    }
}

/// "S01E01E02", "s01e01-e02", "1x01-02": the last one in it.
///
/// Returns `None` for one episode, and for a number that is not a little higher
/// than the first one.
fn last_of(word: &str) -> Option<u32> {
    let (_, first) = both(word)?;
    let low = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let end = low.rsplit(['e', '-', 'x']).next()?;
    number(end).filter(|last| *last > first && *last < first + 10)
}

/// "season4", "s04", "e07", "ep7": a letter or a word with its number.
///
/// `marks` are the words to try. Returns the number behind the first one that
/// fits.
fn after_mark(word: &str, marks: &[&str]) -> Option<u32> {
    let low = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    marks
        .iter()
        .find_map(|mark| low.strip_prefix(mark).and_then(number))
}

const SEASON: &[&str] = &["season", "series", "staffel", "saison", "s"];
const EPISODE: &[&str] = &["episode", "ep", "e", "folge", "part", "pt"];
const DISC: &[&str] = &["disc", "disk", "cd", "dvd"];
const TRACK: &[&str] = &["track", "trk"];

/// Finds season, episode and disc in the words of a name, and what stands
/// before and after them.
fn numbers_in(words: &[String]) -> Numbers {
    let mut found = Numbers::default();
    let mut from = None;
    let mut to = 0;
    let mut i = 0;
    // Returns one word in small letters without signs around it, or "" behind
    // the end.
    let low = |i: usize| {
        words.get(i).map_or(String::new(), |w: &String| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
    };
    while i < words.len() {
        let mut used = 0;
        if let Some((season, episode)) = both(&words[i]) {
            found.season = Some(season);
            found.episode = Some(episode);
            used = 1;
        } else {
            // The second part says what the number is for: 0 is a season, 1 an
            // episode or a track, 2 a disc.
            for (marks, place) in [(SEASON, 0), (EPISODE, 1), (TRACK, 1), (DISC, 2)] {
                // A mark of one letter, like "s", only counts when it is joined
                // to its number.
                let whole = marks.contains(&low(i).as_str()) && low(i).len() > 1;
                let next = words.get(i + 1).and_then(|w| number(w)).filter(|_| whole);
                let joined = after_mark(&words[i], marks);
                let Some(n) = next.or(joined) else { continue };
                // "S05E02 Fog, Part 2": the second number is in the title.
                if place == 1 && found.episode.is_some() {
                    continue;
                }
                match place {
                    0 => found.season = Some(n),
                    1 => found.episode = Some(n),
                    _ => found.disc = Some(n),
                }
                used = if next.is_some() { 2 } else { 1 };
                break;
            }
        }
        if used > 0 {
            from.get_or_insert(i);
            i += used;
            to = i;
        } else {
            i += 1;
        }
    }
    match from {
        Some(from) => {
            found.before = words[..from].to_vec();
            found.after = words[to..].to_vec();
        }
        None => found.after = words.to_vec(),
    }
    found
}

/// Words up to the technical tail, without dashes at the ends.
// A tail word that has only letters, like "web" or "multi", may be part of a
// real title. It ends the title only when it is joined to something, as in
// "WEB-DL". The six words in the last line are never a title.
fn title(words: &[String]) -> String {
    let end = words
        .iter()
        .position(|w| {
            let low = w.to_lowercase();
            low.split(['-', '.']).any(|part| TAIL.contains(&part))
                && !low.chars().all(char::is_alphabetic)
                || ["webrip", "bluray", "hdtv", "dvdrip", "xvid", "hevc"].contains(&low.as_str())
        })
        .unwrap_or(words.len());
    words[..end]
        .join(" ")
        .trim_matches(|c: char| c.is_whitespace() || "-.,:_~".contains(c))
        .to_string()
}

// ============================================================================
// Internal Helpers: Reading One File
// ============================================================================

/// Makes an `Item` of a file, from its name and from the folders between it and
/// `root`. Returns `None` if it is no music or film.
fn read(root: &Path, file: &Path) -> Option<Item> {
    let kind = kind_of(file)?;
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let words = words_of(&stem);
    // The steps below go from sure to unsure: first the numbers that are marked
    // as such, then the folders, and then plain numbers by where they stand.
    // Each step only fills in what is still missing.
    let mut own = numbers_in(&words);
    let last = words.iter().find_map(|word| last_of(word));
    let folders: Vec<&Path> = file
        .parent()?
        .ancestors()
        .take_while(|f| f.starts_with(root) && *f != root)
        .collect();
    let folder_name =
        |folder: &Path| words_of(&folder.file_name().unwrap_or_default().to_string_lossy());

    // The folders that only say which season or disc it is.
    let mut above = 0;
    let (mut season, mut disc) = (own.season, own.disc);
    let mut shared: Option<String> = None;
    while let Some(folder) = folders.get(above) {
        let numbers = numbers_in(&folder_name(folder));
        let plain = number(&folder.file_name().unwrap_or_default().to_string_lossy())
            .filter(|_| kind == Kind::Video);
        if numbers.season.or(numbers.disc).or(plain).is_none() {
            break;
        }
        season = season.or(numbers.season).or(plain);
        disc = disc.or(numbers.disc);
        // "Some Show Season 4" names the show as well.
        let name = title(&numbers.before);
        if !name.is_empty() {
            shared = Some(name);
            break;
        }
        above += 1;
    }
    let group = folders.get(above).copied().unwrap_or(root).to_path_buf();
    let inside = folders.get(above).is_some();
    let folder = shared.unwrap_or_else(|| match inside {
        true => title(&folder_name(&group)),
        false => String::new(),
    });
    // "Harbor.Lights.S04E07.mkv" says which show it is, wherever it lies.
    let named = match own.season.is_some() && own.episode.is_some() || !inside {
        true => title(&own.before),
        false => String::new(),
    };
    let (mut of, mut also) = match named.is_empty() {
        true => (folder, String::new()),
        false => (named, folder),
    };
    // A show may be spread over folders. An album is one.
    let mut group = match kind {
        Kind::Video => plain(&of).join(" "),
        Kind::Audio => group.to_string_lossy().into_owned(),
    };
    let by = folders
        .get(above + 1)
        .map(|f| title(&folder_name(f)))
        .unwrap_or_default();

    // "07 - Title", "1-07 Title", "407 Title" in season 4.
    if own.episode.is_none() {
        if let Some(first) = own.after.first().cloned() {
            let bare = first
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string();
            let pair = bare
                .split_once(['-', '.'])
                .and_then(|(d, t)| Some((number(d)?, number(t)?)));
            if let Some((d, t)) = pair.filter(|(d, _)| *d < 20) {
                disc = disc.or(Some(d));
                own.episode = Some(t);
                own.after.remove(0);
            } else if let Some(n) = number(&bare) {
                // Songs and films can start with a number that is their name.
                let apart = first.ends_with(['.', '-', ')'])
                    || bare.starts_with('0')
                    || own.after.get(1).is_none_or(|w| w == "-");
                let film = kind == Kind::Video && season.is_none() && !apart;
                let named = !film && (own.after.len() > 1 || own.before.is_empty());
                if named {
                    let of_season = season.filter(|s| n > 100 && n / 100 == *s);
                    own.episode = Some(of_season.map_or(n, |_| n % 100));
                    own.after.remove(0);
                }
            }
        }
    }
    // "Artist - 07 - Title"
    if own.episode.is_none() {
        let dash = |w: Option<&String>| w.is_some_and(|w| w == "-");
        let at = (2..own.after.len()).find(|&i| {
            number(&own.after[i]).is_some()
                && dash(own.after.get(i - 1))
                && dash(own.after.get(i + 1))
        });
        if let Some(at) = at {
            own.episode = number(&own.after[at]);
            own.after.drain(..=at);
        }
    }
    // "Some Show - 12 [1080p]", with no season anywhere.
    if own.episode.is_none() && kind == Kind::Video && season.is_none() {
        if let [name @ .., dash, last] = own.after.as_slice() {
            if let (false, "-", Some(n)) = (name.is_empty(), dash.as_str(), number(last)) {
                also = std::mem::replace(&mut of, title(name));
                group = plain(&of).join(" ");
                own.episode = Some(n);
                own.after.clear();
            }
        }
    }
    let mut called = title(&own.after);
    // "Artist - 07 - Title": what repeats the folder is no title.
    if called.is_empty() {
        called = title(&own.before);
    }
    let known: Vec<String> = [&of, &also, &by]
        .iter()
        .flat_map(|name| plain(name))
        .collect();
    if plain(&called).iter().all(|w| known.contains(w))
        && (own.episode.is_some() || own.season.is_some())
    {
        called.clear();
    }
    // "Artist - Title" next to "Artist".
    if kind == Kind::Audio {
        if let Some((artist, rest)) = called.split_once(" - ") {
            if plain(artist).iter().all(|w| known.contains(w)) && !rest.trim().is_empty() {
                called = rest.trim().to_string();
            }
        }
    }
    Some(Item {
        kind,
        of,
        also,
        group,
        by,
        season,
        disc,
        number: own.episode,
        last,
        title: called,
        empty_marker: file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(MARKERS)),
        path: file.to_path_buf(),
    })
}

// ============================================================================
// Public API: Words to Compare
// ============================================================================

/// Words to compare: no capitals, accents or apostrophes, and numbers as
/// numbers.
///
/// Two names are the same if this gives the same words for both.
pub fn plain(text: &str) -> Vec<String> {
    let text: String = text
        .to_lowercase()
        .chars()
        .filter(|c| !['\'', '\u{2019}', '\u{2018}', '`'].contains(c))
        .map(|c| match c {
            '\u{e0}'..='\u{e5}' => 'a',
            '\u{e8}'..='\u{eb}' => 'e',
            '\u{ec}'..='\u{ef}' => 'i',
            '\u{f2}'..='\u{f6}' | '\u{f8}' => 'o',
            '\u{f9}'..='\u{fc}' => 'u',
            '\u{e7}' => 'c',
            '\u{f1}' => 'n',
            _ => c,
        })
        .collect();
    text.replace('&', " and ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "one" => "1",
            "two" => "2",
            "three" => "3",
            "four" => "4",
            "five" => "5",
            "six" => "6",
            "seven" => "7",
            "eight" => "8",
            "nine" => "9",
            "ten" => "10",
            "pt" => "part",
            _ => w,
        })
        .map(|w| w.trim_start_matches('0'))
        .map(|w| if w.is_empty() { "0" } else { w }.to_string())
        .collect()
}

// ============================================================================
// Internal Helpers: Comparing Words
// ============================================================================

/// Words that a name can do without.
///
/// Returns true for one of those.
fn small(word: &str) -> bool {
    [
        "the", "a", "an", "of", "and", "to", "in", "on", "is", "s", "from", "by",
    ]
    .contains(&word)
}

/// Returns true if two words are the same, or if the one that was said is a
/// typo of the other. Short words have to be exact, because one letter changes
/// them too much.
fn same_word(said: &str, there: &str) -> bool {
    said == there || said.chars().count() > 3 && is_typo_of(said, there)
}

/// How well what was said fits a name: nothing, or up to 100. Every word that
/// was said has to be there, as far as it says something.
///
/// `said` and `name` are lists of words from `plain`.
fn fits(said: &[String], name: &[String]) -> u32 {
    let telling: Vec<&String> = match said.iter().any(|w| !small(w)) {
        true => said.iter().filter(|w| !small(w)).collect(),
        false => said.iter().collect(),
    };
    let hits = telling
        .iter()
        .filter(|w| name.iter().any(|n| same_word(w, n)))
        .count();
    if telling.is_empty() || hits < telling.len() {
        return 0;
    }
    let there = name.iter().filter(|w| !small(w)).count().max(1);
    let covered = 100 * hits.min(there) / there;
    // Word for word is better than the same words somewhere.
    let exact = said == name;
    // A hit starts at 20. Up to 70 are for how much of the name was said, and
    // 10 for saying it word for word.
    (20 + covered as u32 * 7 / 10 + if exact { 10 } else { 0 }).min(100)
}

// ============================================================================
// Public API: Finding What Was Asked For
// ============================================================================

/// What someone asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wanted {
    pub words: Vec<String>,
    /// The same with its numbers, should they belong to the title.
    said: Vec<String>,
    pub season: Option<u32>,
    pub number: Option<u32>,
    pub kind: Option<Kind>,
    /// "The album", "all of": everything in it, and not one that is called so.
    pub whole: bool,
}

impl Wanted {
    /// "Season 4 episode 7 of Some Show", "Some Show s04e07", "the trip".
    ///
    /// The numbers that are marked are taken out, and the rest are the words to
    /// look for.
    pub fn read(text: &str) -> Self {
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        let numbers = numbers_in(&words);
        let marked = numbers.season.is_some() || numbers.episode.is_some();
        let mut rest = plain(&match marked {
            true => format!("{} {}", numbers.before.join(" "), numbers.after.join(" ")),
            false => text.to_string(),
        });
        if marked {
            while rest
                .first()
                .is_some_and(|w| ["of", "from", "the"].contains(&w.as_str()))
            {
                rest.remove(0);
            }
        }
        Self {
            words: rest,
            said: plain(text),
            season: numbers.season,
            number: numbers.episode,
            ..Self::default()
        }
    }
}

/// Returns true if the item is this episode or track. A file with more than one
/// episode has all of them.
fn holds(item: &Item, number: u32) -> bool {
    let first = item.number;
    first == Some(number)
        || item
            .last
            .is_some_and(|last| first.is_some_and(|first| (first..=last).contains(&number)))
}

/// What there is for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Match {
    One(Item),
    /// A whole album, or a season, in its order.
    All(Vec<Item>),
    /// A show, to pick from or to go on with.
    Show(Vec<Item>),
    /// Each could be meant.
    Several(Vec<Item>),
    Nothing,
}

/// Finds what the user meant among the items.
///
/// First come the names of shows and albums, then whoever made the music, then
/// season and episode numbers, and then single titles. The better score of show
/// and title decides, and what is too close to call comes back as `Several`.
pub fn find(items: &[Item], wanted: &Wanted) -> Match {
    let right_kind = |item: &&Item| wanted.kind.is_none_or(|kind| kind == item.kind);
    let items: Vec<&Item> = items.iter().filter(right_kind).collect();
    let mut groups: BTreeMap<&str, Vec<&Item>> = BTreeMap::new();
    for item in &items {
        groups.entry(&item.group).or_default().push(item);
    }
    let sorted = |all: Vec<&Item>| {
        let mut all: Vec<Item> = all.into_iter().cloned().collect();
        all.sort_by_key(Item::order);
        all
    };
    // Shows and albums by their own name, or with whoever made them.
    let mut whole: Vec<(u32, Vec<&Item>)> = Vec::new();
    for all in groups.into_values() {
        let first = all[0];
        if first.of.is_empty() {
            continue;
        }
        let names = [
            first.of.clone(),
            first.also.clone(),
            format!("{} {}", first.by, first.of),
        ];
        let score = names
            .iter()
            .map(|name| fits(&wanted.words, &plain(name)))
            .max()
            .unwrap_or(0);
        if score > 0 && !wanted.words.is_empty() {
            whole.push((score, all));
        }
    }
    whole.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    // "Something by the Tin Cups": all there is by them.
    let by_maker: Vec<&Item> = items
        .iter()
        .copied()
        .filter(|item| item.kind == Kind::Audio && fits(&wanted.words, &plain(&item.by)) >= 90)
        .collect();
    if !by_maker.is_empty() && (wanted.whole || whole.first().is_none_or(|(score, _)| *score < 90))
    {
        let mut all = by_maker;
        all.sort_by_key(|item| (item.group.clone(), item.order()));
        return Match::All(all.into_iter().cloned().collect());
    }
    let by_number = |all: &[&Item]| -> Vec<Item> {
        sorted(
            all.iter()
                .copied()
                .filter(|i| wanted.season.is_none_or(|s| i.season == Some(s)))
                .filter(|i| wanted.number.is_none_or(|n| holds(i, n)))
                .collect(),
        )
    };
    if wanted.season.is_some() || wanted.number.is_some() {
        let mut hits: Vec<Item> = match wanted.words.is_empty() {
            true => by_number(&items),
            false => whole
                .first()
                .map(|(_, all)| by_number(all))
                .unwrap_or_default(),
        };
        return match (hits.len(), wanted.number) {
            // "Fog part 2" may be what it is called.
            // This asks again without the numbers. Then `words` and `said` are
            // the same, so it can not go around a second time.
            (0, _) if wanted.words != wanted.said => {
                let items: Vec<Item> = items.into_iter().cloned().collect();
                let words = wanted.said.clone();
                find(
                    &items,
                    &Wanted {
                        words,
                        season: None,
                        number: None,
                        ..wanted.clone()
                    },
                )
            }
            (0, _) => Match::Nothing,
            (1, _) => Match::One(hits.remove(0)),
            (_, None) => Match::All(hits),
            _ => Match::Several(hits),
        };
    }
    let mut titles: Vec<(u32, &Item)> = items
        .iter()
        .filter(|item| !item.title.is_empty())
        .map(|item| {
            let own = plain(&item.title);
            let all = plain(&format!("{} {} {}", item.by, item.of, item.title));
            let alone = fits(&wanted.words, &own);
            // "The trip from some show": some of it has to be the title.
            let part = wanted
                .words
                .iter()
                .any(|w| !small(w) && own.iter().any(|n| same_word(w, n)));
            // A title that only fits together with its show or maker counts for
            // less than one that fits by itself.
            let together = if part {
                fits(&wanted.words, &all).min(75)
            } else {
                0
            };
            (alone.max(together), *item)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    titles.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.order().cmp(&b.1.order())));
    let best_title = titles.first().map_or(0, |t| t.0);
    let best_whole = whole.first().map_or(0, |w| w.0);
    if best_whole > 0 && (wanted.whole || best_whole >= best_title) {
        let near = whole
            .iter()
            .take_while(|(score, _)| *score == best_whole)
            .count();
        // The scores alone can be equal for the same show in two groups. Only
        // different names are a question.
        if near > 1 && whole[0].1[0].of != whole[1].1[0].of {
            // One of each, to ask which.
            return Match::Several(
                whole[..near]
                    .iter()
                    .map(|(_, all)| sorted(all.clone()).remove(0))
                    .collect(),
            );
        }
        let all = sorted(whole.remove(0).1);
        return match all[0].kind {
            Kind::Audio => Match::All(all),
            Kind::Video if all.len() == 1 => Match::One(all[0].clone()),
            Kind::Video => Match::Show(all),
        };
    }
    let near: Vec<Item> = titles
        .iter()
        .take_while(|(score, _)| *score + 5 >= best_title)
        .map(|(_, item)| (*item).clone())
        .collect();
    match near.len() {
        // "Moon Garden 13", when nothing is called that.
        0 => match wanted.words.split_last() {
            Some((last, name)) if !name.is_empty() && number(last).is_some() => {
                let items: Vec<Item> = items.into_iter().cloned().collect();
                let again = Wanted {
                    words: name.to_vec(),
                    said: name.to_vec(),
                    number: number(last),
                    ..wanted.clone()
                };
                find(&items, &again)
            }
            _ => Match::Nothing,
        },
        1 => Match::One(near.into_iter().next().unwrap()),
        // The same song twice, on two albums or in two formats, is one song.
        _ if near.iter().all(|i| {
            plain(&i.title) == plain(&near[0].title) && plain(&i.by) == plain(&near[0].by)
        }) =>
        {
            Match::One(near.into_iter().next().unwrap())
        }
        _ => Match::Several(near),
    }
}

/// Looks inside the files that have no title in their name, and fills it in.
///
/// For music that says nothing of its album, that is filled in too. It stops
/// after a short time, so with many such files some stay without a title.
pub fn read_titles(items: &mut [Item]) {
    let started = Instant::now();
    for item in items
        .iter_mut()
        .filter(|item| item.title.is_empty() && !item.empty_marker)
    {
        if started.elapsed() > PATIENCE / 2 {
            break;
        }
        let tags = tags::of(&item.path);
        let known: Vec<String> = [&item.of, &item.also]
            .iter()
            .flat_map(|n| plain(n))
            .collect();
        // Some write the show in there, and no title.
        if !plain(&tags.title).iter().all(|w| known.contains(w)) {
            item.title = tags.title;
        }
        if item.kind == Kind::Audio && item.also.is_empty() {
            item.also = tags.album;
        }
    }
}

/// Whether none of these has a title of its own, only numbers.
pub fn without_titles(items: &[Item]) -> bool {
    !items.is_empty() && items.iter().all(|item| item.title.is_empty())
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads one path below the folder /m and returns its item. Nothing has to
    /// be on the disk for that.
    fn item(path: &str) -> Item {
        read(Path::new("/m"), &Path::new("/m").join(path)).unwrap()
    }

    /// Show, season, number and title come out right for the many ways to name
    /// a file.
    #[test]
    fn a_name_is_read_whatever_it_looks_like() {
        for (path, of, season, number, title) in [
            (
                "Shows/Harbor Lights/Season 4/S04E07 - The Lost Kite.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "The Lost Kite",
            ),
            (
                "Harbor.Lights.S04E07.The.Lost.Kite.1080p.WEB-DL.x264-GRP.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "The Lost Kite",
            ),
            (
                "Harbor Lights/4x07 The Lost Kite.avi",
                "Harbor Lights",
                Some(4),
                Some(7),
                "The Lost Kite",
            ),
            (
                "Harbor Lights Season 4/07 - The Lost Kite.mp4",
                "Harbor Lights",
                Some(4),
                Some(7),
                "The Lost Kite",
            ),
            (
                "Harbor Lights/S04/The Lost Kite.mp4",
                "Harbor Lights",
                Some(4),
                None,
                "The Lost Kite",
            ),
            (
                "Harbor Lights/Season 4/407 The Lost Kite.mp4",
                "Harbor Lights",
                Some(4),
                Some(7),
                "The Lost Kite",
            ),
            (
                "harbor_lights/season_4/episode_7_the_lost_kite.mp4",
                "harbor lights",
                Some(4),
                Some(7),
                "the lost kite",
            ),
            (
                "Harbor Lights/Season 4/Episode 7.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "",
            ),
            (
                "Harbor Lights/Season 4/Harbor Lights S04E07.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "",
            ),
            (
                "Harbor Lights (2005) S04 720p/Harbor.Lights.S04E07.720p.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "",
            ),
            (
                "Harbor Lights/4/7.mkv",
                "Harbor Lights",
                Some(4),
                Some(7),
                "",
            ),
            (
                "Music/The Tin Cups/Low Tide (1994)/03 - Paper Boats.flac",
                "Low Tide",
                None,
                Some(3),
                "Paper Boats",
            ),
            (
                "The Tin Cups - Low Tide/The Tin Cups - 03 - Paper Boats.mp3",
                "The Tin Cups - Low Tide",
                None,
                Some(3),
                "Paper Boats",
            ),
            ("Low Tide/Track 03.wav", "Low Tide", None, Some(3), ""),
            (
                "Low Tide/Disc 2/03. Paper Boats.ogg",
                "Low Tide",
                None,
                Some(3),
                "Paper Boats",
            ),
            (
                "Low Tide/2-03 Paper Boats.m4a",
                "Low Tide",
                None,
                Some(3),
                "Paper Boats",
            ),
            (
                "Films/The Long Ferry (1998) [1080p].mkv",
                "Films",
                None,
                None,
                "The Long Ferry",
            ),
        ] {
            let read = item(path);
            assert_eq!(
                (
                    read.of.as_str(),
                    read.season,
                    read.number,
                    read.title.as_str()
                ),
                (of, season, number, title),
                "{path}"
            );
        }
        assert_eq!(item("Low Tide/Disc 2/03. Paper Boats.ogg").disc, Some(2));
        assert_eq!(item("Low Tide/2-03 Paper Boats.m4a").disc, Some(2));
        assert!(item("Audio CD/Track01.cda").empty_marker);
    }

    /// A small collection of made-up shows, albums and films to search in.
    fn shelf() -> Vec<Item> {
        [
            "Shows/Harbor Lights/Season 4/S04E06 - Who's Got the Oars.mkv",
            "Shows/Harbor Lights/Season 4/S04E07 - The Lost Kite.mkv",
            "Shows/Harbor Lights/Season 5/S05E01 - Fog, Part 1.mkv",
            "Shows/Harbor Lights/Season 5/S05E02 - Fog, Part 2.mkv",
            "Shows/Quiet Street/s01e01.mkv",
            "Shows/Quiet Street/s01e02.mkv",
            "Music/The Tin Cups/Low Tide/02 - Lanterns.flac",
            "Music/The Tin Cups/Low Tide/01 - Paper Boats.flac",
            "Music/The Tin Cups/Low Tide/10 - Harbor Lights.flac",
            "Music/Ada Fern/Fog/01 - Kites.mp3",
            "Films/The Long Ferry (1998).mkv",
        ]
        .iter()
        .map(|p| item(p))
        .collect()
    }

    /// Returns what is found on the shelf for the words that someone said.
    fn wants(text: &str) -> Match {
        find(&shelf(), &Wanted::read(text))
    }

    /// Returns the one hit in words. If it is not one hit, the text shows what
    /// came instead.
    fn one(text: &str) -> String {
        match wants(text) {
            Match::One(item) => item.in_words(),
            other => format!("{other:?}"),
        }
    }

    /// Goes through a list of file names and questions, and each question finds
    /// its file.
    #[test]
    fn files_are_found_whatever_they_are_called() {
        let all = include_str!("../../../tests/people/media_names.tsv");
        let lines = || all.lines().filter(|l| !l.starts_with('#'));
        let shelf: Vec<Item> = lines().filter(|l| !l.starts_with('?')).map(item).collect();
        let mut wrong = Vec::new();
        for line in lines().filter(|l| l.starts_with('?')) {
            let parts: Vec<&str> = line.split('\t').collect();
            let (asked, wanted) = (parts[1], parts[2]);
            let got = match find(&shelf, &Wanted::read(asked)) {
                Match::One(item) => item.path.to_string_lossy().into_owned(),
                Match::All(all) => format!("all {}", all.len()),
                Match::Show(all) => format!("show {}", all.len()),
                Match::Several(all) => format!("several {}", all.len()),
                Match::Nothing => "nothing".into(),
            };
            if !got.ends_with(wanted) {
                wrong.push(format!("{asked}: {got}, not {wanted}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A title finds its file, also with a typo or with the name of the show
    /// behind it.
    #[test]
    fn a_title_is_enough() {
        assert_eq!(one("the lost kite"), "season 4, episode 7: The Lost Kite");
        assert_eq!(
            one("whos got the oars"),
            "season 4, episode 6: Who's Got the Oars"
        );
        assert_eq!(one("the lsot kite"), "season 4, episode 7: The Lost Kite");
        assert_eq!(one("paper boats"), "Paper Boats");
        assert_eq!(one("the long ferry"), "The Long Ferry");
        assert_eq!(one("fog part two"), "season 5, episode 2: Fog, Part 2");
        assert_eq!(
            one("lost kite from harbor lights"),
            "season 4, episode 7: The Lost Kite"
        );
        assert_eq!(wants("something else entirely"), Match::Nothing);
    }

    /// Season and episode find the file however they are written, and a season
    /// alone gives all of it.
    #[test]
    fn numbers_find_an_episode() {
        for said in [
            "harbor lights season 4 episode 7",
            "season 4 episode 7 of harbor lights",
            "harbor lights s4e7",
            "Harbor Lights 4x07",
        ] {
            assert_eq!(one(said), "season 4, episode 7: The Lost Kite", "{said}");
        }
        assert_eq!(one("quiet street episode 2"), "season 1, episode 2");
        let Match::All(season) = wants("season 5 of harbor lights") else {
            panic!()
        };
        assert_eq!(season.len(), 2);
    }

    /// An album comes as a whole and in the order of its tracks, whoever is
    /// named with it.
    #[test]
    fn a_whole_album_comes_in_its_order() {
        for said in [
            "low tide",
            "low tide by the tin cups",
            "the tin cups low tide",
        ] {
            let text = said.replace(" by ", " ");
            let Match::All(all) = wants(&text) else {
                panic!("{said}: {:?}", wants(&text))
            };
            let titles: Vec<&str> = all.iter().map(|i| i.title.as_str()).collect();
            assert_eq!(
                titles,
                ["Paper Boats", "Lanterns", "Harbor Lights"],
                "{said}"
            );
        }
    }

    /// A show comes back as a show, and a name that fits more than one thing as
    /// all or several.
    #[test]
    fn a_show_is_one_to_go_on_with_and_two_are_asked_about() {
        let Match::Show(all) = wants("quiet street") else {
            panic!()
        };
        assert!(without_titles(&all));
        // A show and a song have the same name.
        let video = Wanted {
            kind: Some(Kind::Video),
            ..Wanted::read("harbor lights")
        };
        assert!(matches!(find(&shelf(), &video), Match::Show(_)));
        assert!(matches!(wants("fog"), Match::All(_) | Match::Several(_)));
    }
}

// END OF FILE
