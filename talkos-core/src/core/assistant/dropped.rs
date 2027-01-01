//! Something let go over TalkOS: "notes.txt is here. What should I do with
//! it?"
//!
//! Until something else comes up, "this" and "them" mean what was dropped, one
//! file, several or a folder, of any kind. They stay where they are, and
//! nothing in them is read before someone asks. What a file says is read as
//! what it is, and never as something to do.

use super::again::CHATTER;
use super::brought::AT_MOST as AT_MOST_AT_ONCE;
use super::documents;
use super::engine::{looks_secret, out_of_the_trash, readable, Assistant, OnProgress, Session};
use super::everyday;
use super::explain::Evidence;
use super::pictures;
use super::reply::Reply;
use super::what_it_is;
use crate::core::exec::plan::{quote, Plan};
use crate::core::exec::right_name::is_an_installer;
use crate::core::paths;
use crate::core::text::shorten;
use crate::t;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FADES: Duration = Duration::from_secs(20 * 60);
/// How long a question right after a picture is taken to be about it.
const IN_VIEW: Duration = Duration::from_secs(10 * 60);
/// Requests about something else, after which "this" could be anything again.
const FADES_AFTER: usize = 3;
/// More than this is a mistake of the mouse, or a job for a folder.
pub(super) const AT_MOST: usize = 500;
/// How many of them are read for one question.
const READ_AT_ONCE: usize = 5;

const WORDS_IN_A_DOCUMENT: &str = include_str!("words.py");

#[derive(Debug, Clone)]
pub(super) struct Dropped {
    /// Where they are, and before that where they were: a move can be undone,
    /// or wait for a yes. The newest is last.
    places: Vec<Vec<PathBuf>>,
    since: Instant,
    asks: usize,
    /// What it says was the last thing asked about, so the next question may
    /// be about that too, without an "it".
    read: bool,
    /// The line of theirs that it came with, counted like `asked_so_far`.
    came_with: usize,
}

/// What to do with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// With an app, in their words, or the usual one.
    Open(Option<String>),
    /// Where to, in their words.
    Move(Option<String>),
    Copy(Option<String>),
    Rename(Option<String>),
    Trash,
    Pack,
    Unpack,
    /// How big, how old, what kind.
    Details,
    /// What is in a folder.
    Inside,
    Wallpaper,
    /// A question about what it says.
    Read,
    /// Leave it.
    Nothing,
    /// Anything else, for the model.
    Else,
}

const POINTS: &[&str] = &[
    "this",
    "that",
    "it",
    "these",
    "those",
    "them",
    "both",
    "all",
    "everything",
    "its",
    "it's",
    "their",
];
const THINGS: &[&str] = &[
    "file",
    "files",
    "folder",
    "folders",
    "directory",
    "document",
    "documents",
    "doc",
    "docs",
    "picture",
    "pictures",
    "photo",
    "photos",
    "image",
    "images",
    "pic",
    "pics",
    "pdf",
    "pdfs",
    "song",
    "songs",
    "video",
    "videos",
    "thing",
    "things",
    "one",
    "ones",
    "item",
    "items",
    "spreadsheet",
    "text",
    "note",
    "notes",
    "letter",
    "page",
    "script",
    "log",
];
/// Around a verb, and nothing that would make it another request.
const SMALL: &[&str] = &[
    "the", "a", "an", "of", "for", "me", "you", "can", "could", "would", "will", "i", "want", "to",
    "let", "let's", "lets", "go", "ahead", "up", "out", "away", "off", "my", "too", "with", "do",
    "need", "i'd", "like", "again", "first", "here", "dropped", "gave", "right", "together",
    "into", "in", "on", "get", "rid", "don't", "anymore", "any", "more", "and", "be", "just",
    "gone", "over", "computer", "i'll", "we", "us", "real", "quick", "think", "i'm", "done",
    "have", "each", "two", "three", "whole",
];

/// Whether one of the words points at what lies here. "All birds", "this week"
/// and "is it true that" have the same words in them and mean something else.
fn points_at_it(words: &[&str]) -> bool {
    const NOT_A_FILE: &[&str] = &[
        "week",
        "weekend",
        "month",
        "year",
        "morning",
        "afternoon",
        "evening",
        "night",
        "summer",
        "winter",
        "spring",
        "fall",
        "time",
        "moment",
        "way",
        "kind",
        "sort",
        "world",
        "country",
        "city",
        "town",
        "planet",
        "computer",
        "pc",
        "laptop",
        "machine",
        "desktop",
        "app",
        "program",
        "chat",
        "conversation",
        "window",
        "how",
        "why",
        "what",
        "when",
        "where",
        "who",
    ];
    const SAYS: &[&str] = &[
        "think", "believe", "know", "say", "said", "hope", "sure", "true", "feel", "wish", "guess",
        "possible", "heard", "mean",
    ];
    const WEATHER: &[&str] = &[
        "rain", "raining", "snow", "snowing", "cold", "warm", "hot", "sunny", "windy", "dark",
        "late", "early", "freezing", "cloudy",
    ];
    let at = |i: usize| words.get(i).copied().unwrap_or_default();
    let ours = |w: &str| w.is_empty() || POINTS.contains(&w) || THINGS.contains(&w);
    let points = |i: usize| {
        let (before, next) = (i.checked_sub(1).map_or("", at), at(i + 1));
        // "Is it rude to call", "how long does it take to".
        let leads_on = || {
            let rest = &words[(i + 1).min(words.len())..];
            let then = rest.iter().position(|w| ["to", "that", "if"].contains(w));
            then.is_some_and(|at| (1..=2).contains(&at)) && next != "going" && next != "have"
        };
        let asks_when = || {
            ["what", "which"].contains(&words[0])
                && ["day", "time", "date", "month", "year"].contains(&at(1))
        };
        match words[i] {
            "all" | "both" | "everything" => {
                ours(next) || next == "of" && ours(at(i + 2)) || next == "the" && ours(at(i + 2))
            }
            "that" if SAYS.contains(&before) => false,
            "this" | "that" | "these" | "those" if NOT_A_FILE.contains(&next) => false,
            // Those over there, and not what was just brought here.
            "these" | "those" if ["all", "of"].contains(&before) => ours(next),
            "it" | "it's" => {
                let weather = words[i + 1..].iter().any(|w| WEATHER.contains(w));
                !weather && !leads_on() && !asks_when()
            }
            "there" => ["in", "inside"].contains(&before),
            word => POINTS.contains(&word),
        }
    };
    (0..words.len()).any(points)
}

fn words_of(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '~' && c != '/')
                .to_lowercase()
                .replace('\u{2019}', "'")
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// What is asked for, when it can be about what lies here. `folder` when it is
/// one folder.
pub fn read(text: &str, folder: bool) -> Option<Deed> {
    let typed: Vec<&str> = text.split_whitespace().collect();
    let all = words_of(text);
    let words: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|w| !CHATTER.contains(w))
        .collect();
    if words.is_empty() || words.len() > 40 {
        return None;
    }
    let joined = format!(" {} ", words.join(" "));
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let says = |any: &[&str]| any.iter().any(|s| joined.contains(&format!(" {s} ")));
    let named = |i: usize| {
        THINGS.contains(&words[i])
            && i > 0
            && (["the", "this", "that", "these", "those", "both", "all"].contains(&words[i - 1]))
    };
    let points = points_at_it(&words) || (0..words.len()).any(named);
    // What is left without the words for the deed itself.
    let left = |deed: &[&str]| {
        words
            .iter()
            .filter(|w| {
                !deed.contains(w)
                    && !SMALL.contains(w)
                    && !POINTS.contains(w)
                    && !(points && THINGS.contains(w))
            })
            .count()
    };
    if [
        "nothing",
        "never mind",
        "nevermind",
        "forget it",
        "leave it",
        "leave it alone",
        "leave them alone",
        "leave them",
        "leave it there",
        "nothing for now",
        "nothing yet",
        "not now",
        "wrong file",
        "wrong one",
    ]
    .contains(&words.join(" ").as_str())
    {
        return Some(Deed::Nothing);
    }
    let after = |any: &[&str]| -> Option<String> {
        // In their own letters.
        let at = typed.iter().rposition(|w| {
            any.contains(
                &w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
                    .as_str(),
            )
        })?;
        let mut rest: Vec<&str> = typed[at + 1..].to_vec();
        while rest.last().is_some_and(|w| {
            let w = w.to_lowercase();
            let w = w.trim_end_matches(['.', '!', '?', ',']);
            [
                "please", "instead", "now", "thanks", "ok", "for", "me", "again",
            ]
            .contains(&w)
        }) {
            rest.pop();
        }
        let rest = rest.join(" ");
        let rest = rest.trim_end_matches(['.', '!', '?', ',']);
        (!rest.is_empty()).then(|| rest.trim_matches(['"', '\'']).to_string())
    };
    // "Every picture in this folder", "the pages of this" is about a part.
    let asks = [
        "what", "whats", "what's", "who", "who's", "when", "where", "why", "how", "is", "are",
        "does", "did", "do", "which", "was", "were", "has", "anything",
    ]
    .contains(&words[0])
        || text.trim_end().ends_with('?');
    if points && says(&["name", "rename", "call", "title"])
        || words[0] == "rename"
        || words[0] == "retitle"
    {
        let verb = [
            "rename", "retitle", "call", "name", "title", "change", "give",
        ];
        if verb.contains(&words[0]) || says(&["rename", "to be called", "should be called"]) {
            let name = after(&["to", "as", "into"]).or_else(|| {
                let direct = ["call", "name", "called", "rename"];
                after(&["it", "this", "that", "file", "folder", "called"])
                    .filter(|_| has(&direct))
                    .filter(|name| !name.eq_ignore_ascii_case("something else"))
            });
            let better = says(&["better name", "proper name", "sensible name", "good name"]);
            if !better {
                return Some(Deed::Rename(name));
            }
        }
    }
    let unpacks = ["unzip", "extract", "unpack", "uncompress", "decompress"];
    if has(&unpacks) && !asks && left(&unpacks) == 0 {
        return Some(Deed::Unpack);
    }
    let packs = [
        "zip", "compress", "pack", "archive", "bundle", "make", "single", "one", "turn", "put",
        "zipped", "zipfile",
    ];
    if has(&[
        "zip", "zipped", "zipfile", "archive", "bundle", "compress", "pack",
    ]) && !asks
        && left(&packs) == 0
    {
        return Some(Deed::Pack);
    }
    let bins = [
        "delete", "trash", "remove", "erase", "bin", "toss", "chuck", "throw", "dump", "scrap",
        "garbage", "recycle", "rubbish", "put", "move", "send",
    ];
    if !asks
        && (has(&[
            "delete", "trash", "remove", "erase", "bin", "toss", "chuck", "scrap", "garbage",
            "recycle", "rubbish", "dump",
        ]) || says(&["throw", "get rid"]))
        && left(&bins) == 0
    {
        return Some(Deed::Trash);
    }
    let wall = says(&[
        "wallpaper",
        "background",
        "desktop picture",
        "desktop background",
    ]);
    if wall && points && has(&["make", "use", "set", "put", "as", "want"]) {
        let around = [
            "make",
            "use",
            "set",
            "put",
            "as",
            "wallpaper",
            "background",
            "desktop",
            "new",
            "is",
        ];
        if left(&around) == 0 {
            return Some(Deed::Wallpaper);
        }
    }
    let places = ["in", "into", "to", "onto", "on", "under", "inside", "over"];
    let copies = has(&["copy", "duplicate"]);
    let moves = has(&[
        "move", "put", "stick", "drop", "keep", "store", "save", "file", "shove", "throw", "send",
        "goes", "belongs", "belong",
    ]) && !has(&["file's"]);
    if (copies || moves) && !asks {
        let verb_first = words.iter().position(|w| {
            [
                "copy",
                "duplicate",
                "move",
                "put",
                "stick",
                "drop",
                "keep",
                "store",
                "save",
                "file",
                "shove",
                "throw",
                "send",
                "goes",
                "belongs",
                "belong",
            ]
            .contains(w)
        });
        // "I'm asking you to move to the other one" moves nothing, and says
        // more than where a file goes.
        let place_at = words.iter().rposition(|w| places.contains(w));
        let around = |w: &&str| {
            SMALL.contains(w)
                || POINTS.contains(w)
                || THINGS.contains(w)
                || verb_first.is_some_and(|at| words[at] == *w)
                || ["copy", "make", "another"].contains(w)
        };
        let about_it = points || verb_first == Some(0);
        let only_that = words[..place_at.unwrap_or(words.len())].iter().all(around);
        // "Put a border on this" puts something else.
        let straight = verb_first.is_some_and(|at| {
            words.get(at + 1).is_none_or(|w| {
                POINTS.contains(w)
                    || places.contains(w)
                    || ["the", "a"].contains(w)
                        && words.get(at + 2).is_some_and(|w| THINGS.contains(w))
                    || copies
            }) || ["goes", "belongs", "belong"].contains(&words[at])
        });
        if straight && about_it && only_that {
            let place = after(&places).filter(|place| {
                let low = place.to_lowercase();
                !["pdf", "one", "order", "bold", "it", "this", "that"].contains(&low.as_str())
                    && place.split_whitespace().count() <= 6
            });
            let bare = ["copy", "duplicate", "move", "make", "another"];
            if place.is_some() || left(&bare) == 0 {
                return Some(match copies {
                    true => Deed::Copy(place),
                    false => Deed::Move(place),
                });
            }
        }
    }
    let details = says(&[
        "how big",
        "how large",
        "how heavy",
        "how old",
        "what size",
        "file size",
        "what kind",
        "what type",
        "what sort",
        "which kind",
        "what format",
        "the size of",
        "size",
        "properties",
        "details",
        "where is it",
        "where is this",
        "where are they",
        "where are these",
        "where did it come from",
        "which folder",
        "when was it made",
        "when was this made",
        "when was it changed",
        "when was this changed",
        "last changed",
        "last modified",
        "last saved",
        "how much space",
        "how much room",
    ]);
    if details && (points || left(&["how", "big", "what", "size", "details", "show"]) == 0) {
        let changes = [
            "reduce", "make", "smaller", "shrink", "change", "bigger", "to",
        ];
        if !has(&changes) {
            return Some(Deed::Details);
        }
    }
    let inside = says(&[
        "what's in",
        "whats in",
        "what is in",
        "what's inside",
        "whats inside",
        "what is inside",
        "list",
        "show me what's in",
        "how many files",
        "contents",
    ]);
    if folder && inside && (points || words.len() <= 3) {
        return Some(Deed::Inside);
    }
    let opens = [
        "open", "launch", "view", "start", "play", "display", "pull", "bring", "show", "see",
    ];
    let first = words.iter().find(|w| !SMALL.contains(w)).copied();
    if first.is_some_and(|w| opens.contains(&w)) && !asks {
        if left(&opens) == 0 {
            return Some(Deed::Open(None));
        }
        let with = after(&["with", "in", "using"]);
        if let Some(app) = with.filter(|app| app.split_whitespace().count() <= 4) {
            if points && ["open", "launch", "view", "play", "pull", "show"].contains(&first?) {
                return Some(Deed::Open(Some(app)));
            }
        }
    }
    let reads = says(&[
        "read",
        "summarize",
        "summarise",
        "summary",
        "sum up",
        "sum it up",
        "explain",
        "tell me about",
        "tell me what",
        "what does it say",
        "what does this say",
        "what do they say",
        "translate",
        "tldr",
        "the gist",
        "gist",
        "main points",
        "key points",
        "check",
        "proofread",
        "look at",
        "look over",
        "go over",
        "compare",
    ]);
    if reads && (points || left(&["read", "summarize", "summarise", "summary", "explain"]) == 0) {
        return Some(Deed::Read);
    }
    if !points {
        return None;
    }
    Some(match asks {
        true => Deed::Read,
        false => Deed::Else,
    })
}

/// A file from another program comes as an address.
pub(super) fn place_of(said: &str) -> Option<PathBuf> {
    let said = said.trim();
    let Some(rest) = said.strip_prefix("file://") else {
        return said.starts_with('/').then(|| PathBuf::from(said));
    };
    let path = &rest[rest.find('/')?..];
    let mut bytes = Vec::with_capacity(path.len());
    let mut left = path.bytes();
    while let Some(byte) = left.next() {
        bytes.push(match byte {
            b'%' => {
                let two = [left.next()?, left.next()?];
                u8::from_str_radix(std::str::from_utf8(&two).ok()?, 16).ok()?
            }
            other => other,
        });
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| shorten(&name.to_string_lossy(), 60),
    )
}

/// "a.txt, b.txt and 4 more"
pub(super) fn names_of(files: &[PathBuf]) -> String {
    let mut names: Vec<String> = files.iter().map(|p| name_of(p)).collect();
    if names.len() > 4 {
        let more = names.len() - 3;
        names.truncate(3);
        names.push(t!("dropped.more", count = more));
    }
    everyday::together(&names)
}

fn ends_with(path: &Path, any: &[&str]) -> bool {
    path.extension()
        .is_some_and(|e| any.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

fn is_a_picture(path: &Path) -> bool {
    ends_with(
        path,
        &[
            "jpg", "jpeg", "png", "webp", "avif", "heic", "jxl", "svg", "bmp",
        ],
    )
}

fn is_packed(path: &Path) -> bool {
    ends_with(
        path,
        &["zip", "tar", "gz", "tgz", "xz", "bz2", "zst", "7z", "rar"],
    )
}

fn has_words(path: &Path) -> bool {
    const DOCUMENTS: &[&str] = &[
        "pdf", "docx", "odt", "pptx", "odp", "xlsx", "ods", "epub", "txt", "md", "csv", "log",
        "json", "html", "xml", "py", "rs", "sh", "js", "c", "toml", "yaml", "yml", "ini", "conf",
        "rtf", "tex", "srt",
    ];
    ends_with(path, DOCUMENTS)
}

/// "Install it", of an app that lies here.
fn wants_it_in(text: &str) -> bool {
    let all = words_of(text);
    let words: Vec<&str> = all.iter().map(String::as_str).collect();
    let puts_in = |w: &&str| ["install", "installed", "setup", "run", "start", "add"].contains(w);
    let set_up = words.windows(2).any(|w| w == ["set", "up"]) || words.contains(&"set");
    let one = |w: &&str| ["file", "app", "program", "package", "one"].contains(w);
    (words.iter().any(puts_in) || set_up)
        && words.len() < 9
        && words.iter().all(|w| {
            puts_in(w)
                || one(w)
                || SMALL.contains(w)
                || POINTS.contains(w)
                || CHATTER.contains(w)
                || *w == "set"
        })
}

/// Runs over many files in one go, and no line gets too long for Bash.
fn over_all(files: &[PathBuf], command: impl Fn(&str) -> String) -> Vec<String> {
    files
        .chunks(200)
        .map(|part| {
            let names: Vec<String> = part.iter().map(|p| quote(&p.to_string_lossy())).collect();
            command(&names.join(" "))
        })
        .collect()
}

/// What the chat shows for them.
pub fn shown(said: &[String]) -> String {
    let files: Vec<PathBuf> = said.iter().filter_map(|one| place_of(one)).collect();
    names_of(&files)
}

/// When they are pictures and nothing else: these stand above the typing line
/// until something is said with them.
pub fn all_pictures(said: &[String]) -> Option<Vec<super::reply::InSight>> {
    let files: Vec<PathBuf> = said.iter().filter_map(|one| place_of(one)).collect();
    let fits = |path: &PathBuf| pictures::is_one(path) && path.is_file();
    let few = !files.is_empty() && files.len() <= AT_MOST_AT_ONCE;
    (few && files.iter().all(fits)).then(|| {
        let shown = files.iter().map(|path| super::reply::InSight {
            path: path.to_string_lossy().into_owned(),
            what: match crate::core::boxes::was_pasted(path) {
                true => t!("pictures.yours_pasted").to_string(),
                false => name_of(path),
            },
        });
        shown.collect()
    })
}

/// While they are held over the window: which ones, and what letting go does.
pub fn held(said: &[String]) -> (String, &'static str) {
    let files: Vec<PathBuf> = said.iter().filter_map(|one| place_of(one)).collect();
    let [one] = files.as_slice() else {
        return match files.len() {
            0 if said.is_empty() => (t!("dropped.let_go_here").into(), ""),
            0 => (
                t!("dropped.nothing_to_take").into(),
                t!("dropped.only_files"),
            ),
            count => (
                t!("dropped.let_these_go", count = count),
                t!("dropped.they_stay_there"),
            ),
        };
    };
    let what = match has_words(one) || is_a_picture(one) || is_packed(one) || one.is_dir() {
        true => t!("dropped.it_stays_there"),
        false => t!("dropped.not_what_is_in_it"),
    };
    (t!("dropped.let_it_go", name = name_of(one)), what)
}

impl Assistant {
    /// The one file that "it" would be now.
    pub(super) fn the_file_at_hand(&self) -> Option<PathBuf> {
        let dropped = self.dropped.as_ref().and_then(|d| d.places.last());
        match dropped.map(Vec::as_slice) {
            Some([one]) => Some(one.clone()),
            Some(_) => None,
            None => self.at_hand.newest(Path::is_file),
        }
    }

    /// Something was let go over the window or over the taco.
    pub fn is_here(&mut self, session: &mut Session, said: &[String]) -> Reply {
        let found: Vec<PathBuf> = said
            .iter()
            .filter_map(|one| place_of(one))
            .filter(|path| path.exists())
            .take(AT_MOST)
            .collect();
        session.pending = None;
        session.choices.clear();
        let reply = match found.as_slice() {
            // There is only one thing to do with it, so that is asked at once.
            [one] if is_an_installer(one) => {
                let one = one.clone();
                self.install_this(session, &one, &mut |_| {})
            }
            [one] if what_it_is::is_in_disguise(one) => what_it_is::a_warning(&name_of(one)),
            _ => self.say_it_is_here(&found),
        };
        if !found.is_empty() {
            let shown = names_of(&found);
            self.remember("user", &shown, false);
            self.remember("assistant", &reply.text, false);
            for path in found.iter().rev() {
                self.at_hand.note(path);
            }
            self.at_hand.is_new();
            self.lies_here(found, self.asked_so_far + 1);
        }
        let reply = self.with_ways_to_save(reply);
        session.choices = reply.choices.clone();
        // Words that follow are about it, and no answer to a list.
        session.asked_to_pick = false;
        reply
    }

    /// From here on "it" is this. `came_with` is the line of theirs that it
    /// belongs to: the one that is answered now, or the next one.
    pub(super) fn lies_here(&mut self, files: Vec<PathBuf>, came_with: usize) {
        self.dropped = Some(Dropped {
            places: vec![files],
            since: Instant::now(),
            asks: 0,
            read: false,
            came_with,
        });
    }

    /// Where they are, for the one who answers. The chat only has their names,
    /// and there can be more than one file with that name.
    pub(super) fn where_it_lies(&self) -> String {
        let fresh = self.dropped.as_ref();
        let fresh = fresh.filter(|one| one.since.elapsed() < FADES);
        let Some(files) = fresh.and_then(|one| one.places.last()) else {
            return String::new();
        };
        let all: Vec<String> = files.iter().map(|one| paths::friendly(one)).collect();
        let is_new = fresh.is_some_and(|one| one.came_with >= self.asked_so_far);
        // Whoever sees the picture is asked about what is on it. That holds for
        // the line it came with. Later "it" is mostly something else, like the
        // window that was opened last, and only the place stays good to know.
        match self.brain.can_see() && files.iter().all(|one| is_a_picture(one)) {
            true if is_new => t!("tools.lies_here_and_is_seen", files = all.join(", ")),
            true => all
                .iter()
                .map(|file| t!("tools.lay_here", file = file))
                .collect(),
            false => t!("tools.lies_here", files = all.join(", ")),
        }
    }

    fn say_it_is_here(&self, found: &[PathBuf]) -> Reply {
        let [one] = found else {
            if found.is_empty() {
                return Reply::sorry(t!("dropped.only_files"));
            }
            return Reply::say(t!(
                "dropped.these_are_here",
                count = found.len(),
                names = names_of(found)
            ))
            .choice(t!("dropped.open_them"), "open them")
            .choice(t!("dropped.pack_them"), "zip them")
            .choice(t!("dropped.to_the_trash"), "put them in the trash");
        };
        let name = name_of(one);
        if one.is_dir() {
            return Reply::say(t!("dropped.folder_is_here", name = name))
                .choice(t!("dropped.whats_in_it"), "what's in it?")
                .choice(t!("dropped.open_it"), "open it")
                .choice(t!("dropped.how_big"), "how big is it?");
        }
        let reply = Reply::say(t!("dropped.is_here", name = name));
        let reply = if is_packed(one) {
            reply.choice(t!("dropped.unpack"), "unpack it")
        } else if is_a_picture(one) {
            let reply = match self.brain.can_see() {
                true => reply.choice(t!("pictures.whats_on_it"), "what's in this picture?"),
                false => reply,
            };
            reply.choice(t!("dropped.wallpaper"), "make it my wallpaper")
        } else if has_words(one) {
            reply.choice(t!("dropped.what_does_it_say"), "what does it say?")
        } else {
            reply.choice(t!("dropped.what_is_it"), "what kind of file is it?")
        };
        reply
            .choice(t!("dropped.open_it"), "open it")
            .choice(t!("dropped.rename_it"), "rename it")
    }

    /// The picture that was dropped or looked at just now, if there are eyes
    /// for it and not more than so many other things were asked since.
    pub(super) fn pictures_in_view(&self, asks: usize) -> Option<Vec<PathBuf>> {
        let lies_here = self.dropped.as_ref()?;
        let all = lies_here.places.last()?;
        let now = lies_here.asks <= asks && lies_here.since.elapsed() < IN_VIEW;
        let seen = |one: &PathBuf| pictures::is_one(one) && one.is_file();
        let few = (1..=AT_MOST_AT_ONCE).contains(&all.len());
        (now && few && all.iter().all(seen) && self.brain.can_see()).then(|| all.clone())
    }

    /// "Move it to Documents", right after something was dropped. `None` when
    /// it is about something else.
    pub(super) fn about_what_was_dropped(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let lies_here = self.dropped.clone()?;
        let there = |files: &&Vec<PathBuf>| files.iter().any(|p| p.exists());
        let files = lies_here.places.iter().rev().find(there);
        let files: Vec<PathBuf> = files
            .into_iter()
            .flatten()
            .filter(|p| p.exists())
            .cloned()
            .collect();
        if files.is_empty() || lies_here.since.elapsed() > FADES || lies_here.asks >= FADES_AFTER {
            self.dropped = None;
            return None;
        }
        let folder = matches!(files.as_slice(), [one] if one.is_dir());
        if let [one] = files.as_slice() {
            if is_an_installer(one) && wants_it_in(text) {
                let one = one.clone();
                return Some(self.install_this(session, &one, progress));
            }
        }
        let deed = read(text, folder).or_else(|| {
            let goes_on = lies_here.read && lies_here.asks == 0 && !self.knows(text);
            let there = |p: &PathBuf| Some(documents::answers(&self.words_in(p)?, text));
            (goes_on && files.iter().filter_map(there).any(|yes| yes)).then_some(Deed::Read)
        });
        // "My heating letter, what does it say" names another one.
        let deed =
            deed.filter(|deed| *deed != Deed::Read || self.a_paper_they_mean(text).is_none());
        let Some(deed) = deed else {
            if let Some(lies_here) = &mut self.dropped {
                lies_here.asks += 1;
            }
            return None;
        };
        if let Some(lies_here) = &mut self.dropped {
            lies_here.asks = 0;
            lies_here.read = deed == Deed::Read;
            lies_here.since = Instant::now();
        }
        self.do_with(session, deed, files, text, progress)
    }

    fn do_with(
        &mut self,
        session: &mut Session,
        deed: Deed,
        files: Vec<PathBuf>,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let shown = names_of(&files);
        let one = match files.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        match deed {
            Deed::Nothing => {
                self.dropped = None;
                Some(Reply::say(t!("dropped.left_alone", names = shown)))
            }
            Deed::Open(app) => self.open_dropped(&files, app.as_deref()),
            Deed::Move(None) | Deed::Copy(None) => {
                let copy = matches!(deed, Deed::Copy(_));
                let says = match copy {
                    true => t!("dropped.where_should_the_copy_go", names = shown),
                    false => t!("dropped.where_should_it_go", names = shown),
                };
                let verb = if copy { "copy" } else { "move" };
                let it = if one.is_some() { "it" } else { "them" };
                let mut reply = Reply::say(says);
                for place in ["Documents", "Desktop", "Downloads"] {
                    if self
                        .folder(place)
                        .is_some_and(|p| Some(p.as_path()) != files[0].parent())
                    {
                        reply = reply.choice(place, [verb, it, "to", place].join(" "));
                    }
                }
                Some(reply)
            }
            Deed::Move(Some(place)) => self.bring(session, &files, &place, false),
            Deed::Copy(Some(place)) => self.bring(session, &files, &place, true),
            Deed::Rename(name) => {
                let Some(from) = one else {
                    return Some(Reply::sorry(t!("dropped.one_name_for_several")));
                };
                Some(self.rename_dropped(session, &from, name))
            }
            Deed::Trash => {
                if files.iter().any(|p| self.is_the_whole_home(p)) {
                    return Some(Reply::sorry(t!("engine.thats_your_whole_home_folder_i")));
                }
                let commands = over_all(&files, |names| format!("gio trash -- {names}"));
                let undo = files.iter().map(|p| out_of_the_trash(p)).collect();
                let mut plan = Plan::new(t!("dropped.trash", names = shown), commands)
                    .with_undo(t!("dropped.trashed", names = shown), undo);
                plan.show_first = files.len() > 20;
                Some(self.propose(session, plan, &mut |_| {}))
            }
            Deed::Pack => Some(self.pack(session, &files)),
            Deed::Unpack => {
                let one = one.filter(|p| p.is_file())?;
                Some(self.unpack(session, &one))
            }
            Deed::Details => Some(self.details_of(&files)),
            Deed::Inside => {
                let folder = one?.to_string_lossy().into_owned();
                let list = super::intent::Intent::Files(super::intent::FileChange::List(folder));
                Some(self.act(session, list, progress))
            }
            Deed::Wallpaper => match one.filter(|p| is_a_picture(p)) {
                Some(picture) => Some(self.use_picture(&picture)),
                None => Some(Reply::sorry(t!("dropped.no_picture", names = shown))),
            },
            Deed::Read | Deed::Else
                if files.iter().all(|p| pictures::is_one(p))
                    && (deed == Deed::Read || pictures::wants_a_look(text)) =>
            {
                Some(self.look_at(session, &files, text, progress))
            }
            Deed::Read => Some(self.read_dropped(session, &files, text, progress)),
            Deed::Else => None,
        }
    }

    fn open_dropped(&mut self, files: &[PathBuf], app: Option<&str>) -> Option<Reply> {
        // Twenty windows at once are never what someone wants.
        if files.len() > 10 {
            return Some(Reply::sorry(t!(
                "dropped.too_many_to_open",
                count = files.len()
            )));
        }
        let app = match app {
            Some(name) => match crate::core::desktop::apps::find(&(self.parts.apps)(), name) {
                crate::core::desktop::apps::Found::One(app) => Some(app),
                _ => {
                    return Some(Reply::missed(t!("dropped.no_app_called", name = name)));
                }
            },
            None => None,
        };
        let mut last = None;
        for path in files {
            let target = path.to_string_lossy().into_owned();
            let name = name_of(path);
            last = Some(match &app {
                Some(app) => self.launch_in(&name, app, &target),
                None => self.launch_target(&name, &target),
            });
            if last.as_ref().is_some_and(|reply| !reply.ok) {
                return last;
            }
        }
        last.map(|reply| match files.len() {
            1 => reply,
            _ => Reply {
                text: t!("dropped.are_open", names = names_of(files)),
                ..reply
            },
        })
    }

    /// Move or copy all of them to one folder, and never over something that is
    /// there.
    fn bring(
        &mut self,
        session: &mut Session,
        files: &[PathBuf],
        place: &str,
        copy: bool,
    ) -> Option<Reply> {
        let low = place.to_lowercase();
        let name = ["my ", "the ", "a "]
            .iter()
            .find_map(|w| low.starts_with(w).then(|| &place[w.len()..]))
            .unwrap_or(place);
        let bare = name.strip_suffix(" folder").unwrap_or(name);
        if ["trash", "bin", "garbage", "recycle bin", "rubbish bin"]
            .contains(&bare.to_lowercase().as_str())
        {
            return self.do_with(session, Deed::Trash, files.to_vec(), "", &mut |_| {});
        }
        let Some(to) = self.folder(bare).or_else(|| self.media_place(bare)) else {
            return Some(Reply::missed(t!(
                "at_hand.i_cant_find_a_folder_called",
                name = bare
            )));
        };
        let shown = names_of(files);
        let landed = |p: &PathBuf| to.join(p.file_name().unwrap_or_default());
        if files.iter().any(|p| to.starts_with(p)) {
            return Some(Reply::sorry(t!("dropped.not_into_itself", names = shown)));
        }
        if files.iter().all(|p| p.parent() == Some(to.as_path())) {
            return Some(Reply::say(t!(
                "dropped.already_there",
                names = shown,
                place = paths::friendly(&to)
            )));
        }
        let clash: Vec<PathBuf> = files
            .iter()
            .filter(|p| landed(p).exists())
            .cloned()
            .collect();
        if !clash.is_empty() {
            return Some(Reply::sorry(t!(
                "dropped.has_that_already",
                names = names_of(&clash),
                place = paths::friendly(&to)
            )));
        }
        let into = quote(&to.to_string_lossy());
        let commands = over_all(files, |names| match copy {
            true => format!("cp -a -t {into} -- {names}"),
            false => format!("mv -n -t {into} -- {names}"),
        });
        let place = paths::friendly(&to);
        let (does, done) = match copy {
            true => (
                t!("dropped.copy", names = shown, place = place),
                t!("dropped.copied", names = shown, place = place),
            ),
            false => (
                t!("dropped.move", names = shown, place = place),
                t!("dropped.moved", names = shown, place = place),
            ),
        };
        let new: Vec<PathBuf> = files.iter().map(landed).collect();
        let undo = match copy {
            true => over_all(&new, |names| format!("gio trash -- {names}")),
            false => files
                .iter()
                .zip(&new)
                .map(|(old, new)| super::engine::back_again(new, old))
                .collect(),
        };
        let plan = Plan::new(does, commands).with_undo(done, undo);
        let mut reply = self.propose(session, plan, &mut |_| {});
        if !copy {
            self.are_now(&new);
        }
        if reply.ok && !reply.asks {
            let open = format!("open {}", paths::friendly(&to));
            reply = reply.choice(t!("dropped.show_the_folder"), open);
        }
        Some(reply)
    }

    /// Where they are after they were moved, or will be after a yes.
    fn are_now(&mut self, new: &[PathBuf]) {
        for path in new.iter().rev() {
            self.at_hand.note(path);
        }
        if let Some(lies_here) = &mut self.dropped {
            lies_here.places.push(new.to_vec());
        }
    }

    fn rename_dropped(
        &mut self,
        session: &mut Session,
        from: &Path,
        name: Option<String>,
    ) -> Reply {
        let old = name_of(from);
        let Some(name) = name else {
            session.pending = Some(super::engine::Pending::Blank(
                t!("dropped.rename_it_to").into(),
            ));
            return Reply::ask_back(t!("at_hand.what_should_be_called", shown = old));
        };
        if name.contains('/') || name == ".." {
            return Reply::sorry(t!("at_hand.a_name_cant_have_a_slash"));
        }
        // It stays the kind of file it is.
        let ending = from.extension().filter(|_| from.is_file());
        let name = match ending {
            Some(ending) if Path::new(&name).extension() != Some(ending) => {
                let ending = ending.to_string_lossy();
                match name.contains('.') {
                    true => name,
                    false => format!("{name}.{ending}"),
                }
            }
            _ => name,
        };
        let to = from.with_file_name(&name);
        if to.exists() {
            let shown = paths::friendly(&to);
            return Reply::sorry(t!("engine.theres_already_a", target = shown));
        }
        let command = format!(
            "mv -n -- {} {}",
            quote(&from.to_string_lossy()),
            quote(&to.to_string_lossy())
        );
        let plan = Plan::new(t!("dropped.rename", old = old, name = name), vec![command])
            .with_undo(
                t!("engine.renamed_to", source = old, name = name),
                vec![super::engine::back_again(&to, from)],
            );
        let reply = self.propose(session, plan, &mut |_| {});
        self.are_now(&[to]);
        reply
    }

    fn pack(&mut self, session: &mut Session, files: &[PathBuf]) -> Reply {
        let Some(folder) = files[0].parent() else {
            return Reply::sorry(t!("engine.thats_your_whole_home_folder_i"));
        };
        let name = match files {
            [one] => one.file_stem().map(|s| s.to_string_lossy().into_owned()),
            _ => folder.file_name().map(|s| s.to_string_lossy().into_owned()),
        }
        .unwrap_or_else(|| "files".into());
        // Never over one that is there.
        let free = (1..)
            .map(|n| match n {
                1 => folder.join(format!("{name}.zip")),
                n => folder.join(format!("{name} {n}.zip")),
            })
            .find(|p| !p.exists());
        let Some(zip) = free else {
            return Reply::sorry(t!("engine.thats_your_whole_home_folder_i"));
        };
        let place = quote(&zip.to_string_lossy());
        let names: Vec<String> = files.iter().map(|p| quote(&p.to_string_lossy())).collect();
        let command = format!("python3 -I -m zipfile -c {place} {}", names.join(" "));
        let shown = names_of(files);
        let zip_name = name_of(&zip);
        let plan = Plan::new(
            t!("dropped.pack", names = shown, zip = zip_name),
            vec![command],
        )
        .with_undo(
            t!("dropped.packed", names = shown, zip = zip_name),
            vec![format!("if [ -e {place} ]; then gio trash -- {place}; fi")],
        );
        self.at_hand.note(&zip);
        self.propose(session, plan, &mut |_| {})
    }

    /// Into a folder of its own beside it, so nothing gets mixed up.
    pub(super) fn unpack(&mut self, session: &mut Session, one: &Path) -> Reply {
        let name = name_of(one);
        let stem = [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz"]
            .iter()
            .find_map(|end| name.strip_suffix(end))
            .or_else(|| name.rsplit_once('.').map(|(stem, _)| stem))
            .unwrap_or(&name);
        let free = (1..1000)
            .map(|n| match n {
                1 => one.with_file_name(stem),
                n => one.with_file_name(format!("{stem} {n}")),
            })
            .find(|p| !p.exists());
        let Some(folder) = free else {
            return Reply::sorry(t!("dropped.cant_unpack", name = name));
        };
        let (from, to) = (
            quote(&one.to_string_lossy()),
            quote(&folder.to_string_lossy()),
        );
        let command = if ends_with(one, &["zip"]) {
            format!("mkdir -- {to} && python3 -I -m zipfile -e {from} {to}")
        } else if name.contains(".tar") || ends_with(one, &["tgz"]) {
            format!("mkdir -- {to} && tar --force-local -xf {from} -C {to}")
        } else {
            return Reply::sorry(t!("dropped.cant_unpack", name = name))
                .choice(t!("dropped.open_it"), "open it");
        };
        let shown = paths::friendly(&folder);
        let plan = Plan::new(
            t!("dropped.unpack_to", name = name, place = shown),
            vec![command],
        )
        .with_undo(
            t!("dropped.unpacked", name = name, place = shown),
            vec![format!("if [ -e {to} ]; then gio trash -- {to}; fi")],
        );
        self.at_hand.note(&folder);
        self.propose(session, plan, &mut |_| {})
            .choice(t!("dropped.show_the_folder"), format!("open {shown}"))
    }

    /// Kind, size, place and when it was changed, without reading it.
    fn details_of(&mut self, files: &[PathBuf]) -> Reply {
        let names = over_all(files, |names| {
            format!("du -scb -- {names} 2>/dev/null | tail -n 1")
        });
        let size: u64 = names
            .iter()
            .filter_map(|command| {
                let said = self.look_up(command).stdout;
                said.split_whitespace().next()?.parse::<u64>().ok()
            })
            .sum();
        let size = crate::core::files::find::human_size(size);
        let place = files[0].parent().map_or(String::new(), paths::friendly);
        let [one] = files else {
            return Reply::say(t!(
                "dropped.together",
                count = files.len(),
                size = size,
                place = place
            ));
        };
        let path = quote(&one.to_string_lossy());
        let kind = match one.is_dir() {
            true => t!("dropped.a_folder").to_string(),
            false => {
                let said = self
                    .look_up(&format!("file -b -- {path} | cut -c1-120"))
                    .stdout;
                let said = said.lines().next().unwrap_or_default().trim().to_string();
                match said.is_empty() {
                    true => t!("dropped.a_file").to_string(),
                    false => said,
                }
            }
        };
        let changed = std::fs::metadata(one)
            .and_then(|m| m.modified())
            .map(|at| {
                let at: chrono::DateTime<chrono::Local> = at.into();
                super::said_at::beside(at.timestamp(), super::said_at::now(), self.counts_to_24)
            })
            .unwrap_or_default();
        Reply::say(t!(
            "dropped.details",
            name = name_of(one),
            size = size,
            place = place,
            changed = changed,
            kind = kind
        ))
    }

    /// The words in a file, whatever wrote it.
    pub(super) fn words_in(&self, path: &Path) -> Option<String> {
        if looks_secret(path) || !path.is_file() {
            return None;
        }
        if let Some(text) = readable(path) {
            return Some(text).filter(|text| !text.trim().is_empty());
        }
        let name = quote(&path.to_string_lossy());
        let command = if ends_with(path, &["pdf"]) {
            format!("pdftotext -layout -l 40 -- {name} - | head -c 200000")
        } else if ends_with(path, &["docx", "odt", "pptx", "odp", "xlsx", "ods", "epub"]) {
            let script = quote(WORDS_IN_A_DOCUMENT);
            format!("python3 -I -c {script} {name} | head -c 200000")
        } else {
            format!("file -b --mime-type -- {name} | grep -q ^text/ && head -c 200000 -- {name}")
        };
        let said = self.look_up(&command);
        Some(said.stdout).filter(|text| !text.trim().is_empty())
    }

    /// Whether nothing is in it at all. A page with only a picture isn't empty.
    pub(super) fn is_empty(&self, path: &Path) -> bool {
        if std::fs::metadata(path).is_ok_and(|about| about.len() == 0) {
            return true;
        }
        if !ends_with(path, &["docx", "odt", "pptx", "odp", "xlsx", "ods"]) {
            return false;
        }
        let name = quote(&path.to_string_lossy());
        let inside = self.look_up(&format!("unzip -l -- {name}")).stdout;
        inside.contains("ontent") && !["media/", "Pictures/"].iter().any(|p| inside.contains(p))
    }

    /// A question about what it says, answered from what it says.
    fn read_dropped(
        &mut self,
        session: &mut Session,
        files: &[PathBuf],
        text: &str,
        progress: OnProgress,
    ) -> Reply {
        if let [one] = files {
            if one.is_dir() {
                return self
                    .details_of(files)
                    .choice(t!("dropped.whats_in_it"), "what's in it?");
            }
        }
        if let Some(secret) = files.iter().find(|p| looks_secret(p)) {
            return Reply::sorry(t!("dropped.looks_secret", name = name_of(secret)));
        }
        let evidence: Vec<Evidence> = files
            .iter()
            .take(READ_AT_ONCE)
            .filter_map(|p| Some(Evidence::new(paths::friendly(p), self.words_in(p)?)))
            .collect();
        if evidence.is_empty() {
            let known = self.details_of(files);
            let text = match files.iter().all(|p| self.is_empty(p)) {
                true if files.len() == 1 => t!("dropped.its_empty").to_string(),
                true => t!("dropped.theyre_empty").to_string(),
                false => t!("dropped.no_words_in_it", known = known.text),
            };
            return Reply { text, ..known }.choice(
                t!("dropped.open_it"),
                if files.len() == 1 {
                    "open it"
                } else {
                    "open them"
                },
            );
        }
        session.results = evidence.clone();
        self.read_documents(session, text, evidence, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written before the rule was. Says how many are right.
    #[test]
    fn some_words_only_look_like_pointing() {
        for said in [
            "are all people equal",
            "what happened this year",
            "is it raining",
            "no I asked you to move to the other view, I want to go to desktop 2",
        ] {
            assert_eq!(read(said, false), None, "{said}");
        }
        for said in [
            "delete all of them",
            "what's in there",
            "are all of these paid",
        ] {
            assert!(read(said, false).is_some(), "{said}");
        }
    }

    #[test]
    fn only_what_is_about_the_file_goes_to_it() {
        let all = include_str!("../../../tests/people/dropped_or_not_unseen.tsv");
        let (mut lines, mut missed, mut caught) = (0, 0, 0);
        for line in all.lines().filter(|line| !line.starts_with('#')) {
            let (said, about) = line.split_once('\t').unwrap();
            let taken = read(said, false).is_some();
            lines += 1;
            missed += i32::from(about == "FILE" && !taken);
            caught += i32::from(about == "OTHER" && taken);
        }
        println!("of {lines}: {missed} missed the file, {caught} were caught by it");
        assert!(missed <= 2 && caught <= 2);
    }

    fn right_of(cases: &str) -> (usize, Vec<String>) {
        let cases: Vec<&str> = cases.lines().filter(|l| !l.starts_with('#')).collect();
        let wrong = cases.iter().filter_map(|line| {
            let mut parts = line.split('\t');
            let (said, wanted) = (parts.next()?, parts.next()?);
            let with = parts.next().unwrap_or_default();
            let (deed, got) = match read(said, false) {
                None => ("NONE", None),
                Some(Deed::Open(app)) => ("OPEN", app),
                Some(Deed::Move(to)) => ("MOVE", to),
                Some(Deed::Copy(to)) => ("COPY", to),
                Some(Deed::Rename(to)) => ("RENAME", to),
                Some(Deed::Trash) => ("TRASH", None),
                Some(Deed::Pack) => ("PACK", None),
                Some(Deed::Unpack) => ("UNPACK", None),
                Some(Deed::Details) => ("DETAILS", None),
                Some(Deed::Inside) => ("INSIDE", None),
                Some(Deed::Wallpaper) => ("WALLPAPER", None),
                Some(Deed::Read) => ("READ", None),
                Some(Deed::Nothing) => ("NOTHING", None),
                Some(Deed::Else) => ("ELSE", None),
            };
            let got = got.unwrap_or_default();
            (deed != wanted || got != with).then(|| format!("{said}: {deed} {got}"))
        });
        (cases.len(), wrong.collect())
    }

    #[test]
    fn it_says_what_letting_go_does() {
        let one = |name: &str| held(&[format!("file:///home/sam/{name}")]);
        assert_eq!(one("Bus%20times.txt").0, "Drop Bus times.txt here");
        assert!(one("Bus%20times.txt").1.starts_with("It stays"));
        assert!(one("game.iso").1.starts_with("I can't read"));
        assert_eq!(held(&[]).0, "Drop it here");
        let two = ["file:///a.txt".to_string(), "file:///b.txt".to_string()];
        assert_eq!(held(&two).0, "Drop these 2 here");
        assert!(held(&["https://example.org".to_string()])
            .1
            .contains("only"));
    }

    #[test]
    fn what_to_do_with_it_is_said_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/dropped.tsv"));
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Only the number, so that nobody works towards these.
        let (all, wrong) = right_of(include_str!("../../../tests/people/dropped_unseen.tsv"));
        println!("{} of {all} that nobody looked at", all - wrong.len());
        assert!(
            (all - wrong.len()) * 4 >= all * 3,
            "{} of {all}",
            all - wrong.len()
        );
    }

    #[test]
    fn an_address_becomes_a_place() {
        let place = |said: &str| place_of(said).map(|p| p.display().to_string());
        assert_eq!(
            place("file:///home/ana/My%20Trip/caf%C3%A9.txt\r").as_deref(),
            Some("/home/ana/My Trip/café.txt")
        );
        assert_eq!(place("file://laptop/tmp/a").as_deref(), Some("/tmp/a"));
        assert_eq!(place("/tmp/a b").as_deref(), Some("/tmp/a b"));
        assert_eq!(place("https://example.org/a.png"), None);
        assert_eq!(place("file:///tmp/%zz"), None);
    }

    #[test]
    fn many_names_stay_short() {
        let files: Vec<PathBuf> = (1..=7).map(|n| format!("/tmp/{n}.txt").into()).collect();
        assert_eq!(names_of(&files), "1.txt, 2.txt, 3.txt and 4 more");
        assert_eq!(names_of(&files[..2]), "1.txt and 2.txt");
    }
}
