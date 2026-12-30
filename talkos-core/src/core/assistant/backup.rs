//! A backup of someone's files on another drive: by asking, or by itself once
//! a day while that drive is there.
//!
//! It is plain files, so any computer can open it without TalkOS. What
//! changed or was deleted stays beside it for a while, and bringing something
//! back never writes over what is here now. It is only offered when there is
//! another drive.
//!
//! No model gets near it. A command that it came up with and that would reach
//! a backup is refused, whatever else it does.

use chrono::{DateTime, Local, NaiveDateTime, TimeDelta, TimeZone};
use std::path::{Path, PathBuf};

use super::chats::on_day_and_time;
use super::engine::{Assistant, OnProgress, Session};
use super::everyday::together;
use super::reply::Reply;
use crate::core::exec::floor::{self, Reach};
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::{human_size, search, Query};
use crate::core::stores;
use crate::t;

const TOOL: &str = "/usr/lib/talkos/backup";
/// The same in every language, so that a drive fits every computer.
const FOLDER: &str = concat!("TalkOS", " backup");
/// Said by the buttons.
const ALL: &str = "back up my files";
const BOTH: &str = "back up my files and then back up the system";
pub(super) const BY_ITSELF: &str = "back up by yourself when the drive is here";
/// Once a day, and not at another time each day.
pub(super) const APART: TimeDelta = TimeDelta::hours(20);
/// After one that didn't work.
const AGAIN: TimeDelta = TimeDelta::hours(3);
const BEGAN: &str = "a backup by itself began";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Wish {
    /// The name of the drive, when one was said.
    Now(Option<String>),
    /// "Make a backup", and nothing about what of.
    Unclear,
    Status,
    ByItself(bool),
    /// One file or folder, the way it was called.
    Get(String),
    AllBack,
    Show,
}

/// All of it, and no folder of that name.
const WHOLE: &[&str] = &[
    "everything",
    "all",
    "files",
    "stuff",
    "things",
    "computer",
    "pc",
    "laptop",
    "machine",
    "home",
    "it",
];
/// Says nothing about what goes along.
const FILLER: &[&str] = &[
    "my", "the", "of", "a", "an", "full", "whole", "complete", "entire", "this", "folder", "now",
    "please", "new", "for", "me", "right", "today", "again", "and", "personal", "own", "i", "id",
    "we", "you", "like", "want", "need", "to", "make", "do", "run", "start", "create", "take",
    "lets", "time", "can", "could", "would", "will", "sure", "that", "is", "are", "copy", "save",
    "put", "keep", "get", "have", "should", "paco", "hey", "first", "just", "another", "some",
    "go", "ahead", "its",
];
const DRIVE: &[&str] = &[
    "usb", "stick", "drive", "disk", "external", "hard", "ssd", "hdd", "flash", "thumb", "other",
    "second", "portable", "backup",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let clean = text.trim().trim_end_matches(['.', '!', '?']);
    let low = clean
        .to_lowercase()
        .replace(['\'', '’'], "")
        .replace("back up", "backup")
        .replace("back-up", "backup")
        .replace("backing up", "backup")
        .replace("backed up", "backup")
        .replace("backs up", "backup")
        .replace("backups", "backup");
    let words: Vec<&str> = low.split_whitespace().collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let said = |any: &[&str]| any.iter().any(|part| low.contains(part));
    let mut first = words.first()?;
    if ["please", "can", "could", "would", "will", "paco", "hey"].contains(first) {
        first = words.iter().find(|w| {
            ![
                "please", "can", "could", "would", "will", "paco", "hey", "you", "i", "we",
            ]
            .contains(w)
        })?;
    }
    if words.len() > 18 {
        return None;
    }
    if !has(&["backup"]) {
        return copies_all(&words);
    }
    // The way the system is right now is what a snapshot keeps.
    if said(&["before i", "as it is", "how it is"])
        || has(&["system", "snapshot", "data", "ubuntu", "os"])
    {
        return None;
    }
    let from_it = ["from", "in", "out of", "on"].iter().find_map(|word| {
        ["the", "my", "a", "our", "last"]
            .iter()
            .find_map(|whose| low.find(&["", word, whose, "backup"].join(" ")))
            .or_else(|| low.find(&["", word, "backup"].join(" ")))
    });
    let gets = [
        "get", "bring", "restore", "find", "fetch", "recover", "need", "want", "give", "put",
        "pull", "take", "copy", "look", "search", "return",
    ];
    if let Some(at) = from_it {
        let there = ["is", "are", "do", "whats", "what", "which"].contains(first);
        let what = what_from_it(clean, &low[..at]);
        match what {
            // "What's in the backup?"
            Wish::AllBack if there || has(&["see", "show", "whats", "what"]) => {
                return Some(Wish::Show)
            }
            Wish::Get(_) if ["show", "see"].contains(first) => return Some(Wish::Show),
            what if there && matches!(what, Wish::Get(_)) || has(&gets) => return Some(what),
            _ => {}
        }
    }
    if ["restore", "recover"].contains(first) && words.len() <= 4 {
        return Some(Wish::AllBack);
    }
    let on_its_own = said(&[
        "yourself",
        "itself",
        "automatic",
        "always",
        "every time",
        "whenever",
        "each time",
        "every day",
        "every night",
        "every evening",
        "every morning",
        "every week",
        "nightly",
        "daily",
        "from now on",
        "regularly",
        "when i plug",
        "when the drive",
        "when my drive",
        "when it is plugged",
        "when its plugged",
    ]);
    let stops = has(&["stop", "dont", "never", "off", "disable", "no", "quit"]);
    let asks = [
        "when", "what", "whats", "do", "does", "did", "is", "are", "have", "has", "was", "how",
        "which", "where", "wheres", "whens", "any", "am", "were",
    ]
    .contains(first);
    let stays_so = first == &"keep";
    if (on_its_own || stays_so) && !asks || stops && !asks && (on_its_own || words.len() <= 5) {
        return Some(Wish::ByItself(!stops));
    }
    if ["show", "open", "see", "browse"].contains(first) {
        return Some(Wish::Show);
    }
    if asks {
        // "How do I back up my data" is about what Paco knows, or a how-to.
        let how_to = first == &"how" && said(&["how do", "how can", "how to", "how does"]);
        return (!how_to).then_some(Wish::Status);
    }
    let (what, drive) = apart(&words);
    let whole = what
        .iter()
        .all(|w| *w == "backup" || WHOLE.contains(w) || FILLER.contains(w));
    // "I need a backup of it for the party" says more than that.
    // "My files", "everything" and a drive say what goes there.
    let files = [
        "everything",
        "all",
        "files",
        "stuff",
        "things",
        "home",
        "personal",
        "my",
    ];
    let clear = drive.is_some()
        || what.len() < words.len()
        || stays_so
        || what.iter().any(|w| files.contains(w));
    match clear {
        true => whole.then_some(Wish::Now(drive)),
        false => whole.then_some(Wish::Unclear),
    }
}

/// "Copy all my files to the external drive."
fn copies_all(words: &[&str]) -> Option<Wish> {
    let (what, drive) = apart(words);
    let to_one = what.len() < words.len() && words.iter().any(|w| DRIVE.contains(w));
    let all = what.iter().any(|w| ["all", "everything"].contains(w));
    let only = what.iter().all(|w| WHOLE.contains(w) || FILLER.contains(w));
    let copies = what.iter().any(|w| ["copy", "save"].contains(w));
    (to_one && all && only && copies).then_some(Wish::Now(drive))
}

/// What comes before "to the blue drive", and "blue".
fn apart<'a>(words: &[&'a str]) -> (Vec<&'a str>, Option<String>) {
    // "I want to back up everything" goes nowhere.
    let to = words
        .iter()
        .rposition(|w| ["to", "on", "onto"].contains(w))
        .filter(|at| {
            words[..*at]
                .iter()
                .any(|w| ["backup", "copy", "save"].contains(w))
        });
    let Some(at) = to else {
        return (words.to_vec(), None);
    };
    let name: Vec<&str> = words[at + 1..]
        .iter()
        .filter(|w| !FILLER.contains(w) && !DRIVE.contains(w))
        .copied()
        .collect();
    let name = name.join(" ");
    (words[..at].to_vec(), (!name.is_empty()).then_some(name))
}

fn what_from_it(clean: &str, before: &str) -> Wish {
    // The name keeps its letters. What was replaced above only comes later.
    let count = before.split_whitespace().count();
    let words: Vec<&str> = clean.split_whitespace().take(count).collect();
    let starts = words.iter().position(|w| {
        let low = w.to_lowercase();
        ![
            "please",
            "can",
            "could",
            "you",
            "i",
            "get",
            "bring",
            "restore",
            "find",
            "fetch",
            "recover",
            "need",
            "want",
            "give",
            "put",
            "pull",
            "take",
            "copy",
            "look",
            "search",
            "return",
            "me",
            "back",
            "my",
            "the",
            "for",
            "to",
            "file",
            "folder",
            "would",
            "like",
            "called",
            "a",
            "of",
            "out",
            "is",
            "are",
            "do",
            "have",
            "there",
            "old",
            "older",
            "version",
            "let",
            "see",
            "show",
            "whats",
            "what's",
            "what",
            "which",
            "files",
            "all",
            "everything",
            "stuff",
        ]
        .contains(&low.as_str())
    });
    let name = words[starts.unwrap_or(words.len())..].join(" ");
    let low = name.to_lowercase();
    let name = low
        .strip_suffix(" back")
        .map_or(name.as_str(), |short| &name[..short.len()]);
    let name = name.trim_matches(['"', '\'']);
    match name.is_empty() || WHOLE.contains(&name.to_lowercase().as_str()) || low == "all my files"
    {
        true => Wish::AllBack,
        false => Wish::Get(name.to_string()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Drive {
    place: PathBuf,
    /// There is a backup of this computer on it.
    has_one: bool,
    /// And it is the very drive that the last one went to.
    is_the_last: bool,
    free: u64,
}

impl Drive {
    fn name(&self) -> String {
        name_of(&self.place)
    }
}

fn name_of(place: &Path) -> String {
    let name = place.file_name().unwrap_or(place.as_os_str());
    name.to_string_lossy().into_owned()
}

#[derive(Debug, Default)]
pub(super) struct State {
    /// What the backup takes on its drive.
    size: Option<u64>,
    drives: Vec<Drive>,
    done: Option<DateTime<Local>>,
    at: Option<PathBuf>,
    /// What tells that drive from every other one. Drives on the network have
    /// nothing like it.
    id: Option<String>,
    /// Files that couldn't be read.
    skipped: usize,
    /// Not in there either: what programs keep for themselves.
    hidden: usize,
    /// The first few of them, from the home folder on.
    missed: Vec<String>,
    /// That kind of drive doesn't take every name.
    names: bool,
    failed: Option<String>,
    working: bool,
    /// The folder on a drive that is for this computer and this person.
    own: String,
}

impl State {
    /// Each line is "name=value", for a drive "has" or "last", KiB and the
    /// folder.
    fn read(said: &str) -> Self {
        let mut state = Self::default();
        for (name, value) in said.lines().filter_map(|line| line.split_once('=')) {
            match name {
                "drive" => {
                    let mut parts = value.splitn(3, '\t');
                    let kind = parts.next();
                    let is_the_last = kind == Some("last");
                    let has_one = is_the_last || kind == Some("has");
                    let free: u64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    if let Some(place) = parts.next() {
                        state.drives.push(Drive {
                            place: place.into(),
                            has_one,
                            is_the_last,
                            free: free * 1024,
                        });
                    }
                }
                "done" => {
                    let time = DateTime::parse_from_rfc3339(value).ok();
                    state.done = time.map(|t| t.with_timezone(&Local));
                }
                "at" => state.at = Some(value.into()),
                "id" => state.id = Some(value.to_string()).filter(|id| !id.is_empty()),
                "skipped" => state.skipped = value.parse().unwrap_or(0),
                "hidden" => state.hidden = value.parse().unwrap_or(0),
                "missed" => state.missed.push(value.to_string()),
                "names" => state.names = true,
                "size" => state.size = value.parse::<u64>().ok().map(|kib| kib * 1024),
                "failed" => state.failed = Some(value.to_string()),
                "working" => state.working = true,
                "own" => state.own = value.to_string(),
                _ => {}
            }
        }
        state
    }

    /// The one that was said, the one with a backup on it, or the only one.
    fn pick(&self, said: Option<&str>) -> Option<&Drive> {
        if let Some(said) = said {
            let low = said.to_lowercase();
            let called = |d: &&Drive| d.name().to_lowercase().contains(&low);
            return self.drives.iter().find(called);
        }
        match self.drives.as_slice() {
            [only] => Some(only),
            all if self.id.is_some() => all.iter().find(|d| d.is_the_last),
            all => {
                let mut used = all.iter().filter(|d| d.has_one);
                used.next().filter(|_| used.next().is_none())
            }
        }
    }

    /// The drive with the backup. When it's known which one that is, no other
    /// takes its place, whatever lies on it: files brought back from there
    /// could be anyone's.
    fn with_one(&self) -> Option<&Drive> {
        if self.id.is_some() {
            return self.drives.iter().find(|d| d.is_the_last);
        }
        let last = self.at.as_ref();
        let same = self
            .drives
            .iter()
            .find(|d| d.has_one && Some(&d.place) == last);
        same.or_else(|| self.drives.iter().find(|d| d.has_one))
    }
}

impl State {
    /// The drive with it is plugged in.
    pub fn is_here(&self) -> bool {
        self.with_one().is_some()
    }

    /// What isn't in it, if anything.
    fn left_out(&self) -> Option<String> {
        if self.skipped == 0 {
            return None;
        }
        let mut names = self.missed.clone();
        if self.skipped > names.len() {
            names.clear();
        }
        let mut text = match names.is_empty() {
            true => t!("backup.couldnt_read", count = self.skipped),
            false => t!("backup.these_couldnt", names = together(&names)),
        };
        if self.skipped > names.len() && !self.missed.is_empty() {
            let few = self.missed.join(", ");
            text = t!("backup.like_these", count = self.skipped, names = few);
        }
        if self.names {
            text.push(' ');
            text.push_str(t!("backup.not_every_name"));
        }
        Some(text)
    }

    /// Where the files are, in the backup of this computer: the way they are
    /// now, then what was changed or deleted, the newest first.
    fn places(&self) -> Vec<PathBuf> {
        let Some(drive) = self.with_one() else {
            return Vec::new();
        };
        let base = drive.place.join(&self.own);
        let files = base.join("Files");
        if !files.is_dir() {
            return Vec::new();
        }
        let older = std::fs::read_dir(base.join("Older"));
        let mut all: Vec<PathBuf> = older
            .into_iter()
            .flatten()
            .flatten()
            .map(|one| one.path())
            .filter(|one| one.is_dir())
            .collect();
        all.sort_by(|a, b| b.cmp(a));
        all.insert(0, files);
        all
    }
}

/// What has that name there, or has all of its words in the name.
fn called(place: &Path, name: &str) -> Vec<PathBuf> {
    let query = Query {
        words: name.split_whitespace().map(str::to_string).collect(),
        ..Query::default()
    };
    let hits = search(place, &query, 60);
    let exact = hits.iter().any(|hit| hit.is_called(name));
    let found: Vec<PathBuf> = hits
        .into_iter()
        .filter(|hit| !exact || hit.is_called(name))
        .map(|hit| hit.path)
        .collect();
    // What is in a folder that is there itself comes along with it.
    let inside = |one: &PathBuf| found.iter().any(|f| one != f && one.starts_with(f));
    found.iter().filter(|one| !inside(one)).cloned().collect()
}

/// When a version was the last one: "2026-12-24 18.05" is the backup that put
/// it aside.
fn until(place: &Path) -> String {
    let name = name_of(place);
    let time = NaiveDateTime::parse_from_str(&name, "%Y-%m-%d %H.%M").ok();
    let time = time.and_then(|t| Local.from_local_datetime(&t).earliest());
    time.map_or(name, on_day_and_time)
}

fn is_a_program(file: &Path) -> bool {
    use std::io::Read;
    let mut start = [0; 4];
    let read = std::fs::File::open(file).and_then(|mut f| f.read(&mut start));
    read.is_ok() && (start.starts_with(b"#!") || start.starts_with(b"\x7fELF"))
}

fn make(place: &Path) -> String {
    [TOOL, "make", &quote(&place.to_string_lossy())].join(" ")
}

/// Whether a command would do something to a backup. Only a person may.
pub(super) fn is_touched_by(reach: &Reach) -> bool {
    // With a variable in it, the text is all there is to go by. A drive from
    // another system takes a name in any case.
    let own = FOLDER.to_lowercase();
    let text = reach.unread.as_deref().unwrap_or_default().to_lowercase();
    let first = own.split(' ').next().unwrap_or(&own);
    let drives = ["/media", "/mnt"].iter().any(|place| text.contains(place));
    let named = text.contains(&own) || drives && text.contains(&["/", first].concat());
    let called = |path: &PathBuf| {
        path.components().any(|part| {
            let part = part.as_os_str().to_string_lossy().to_lowercase();
            let tells = part.chars().any(char::is_alphanumeric);
            tells && floor::wild(&part, &own)
        })
    };
    // The drive it is on, and what is above that.
    named
        || reach.named.iter().chain(&reach.gone).any(called)
        || reach
            .gone
            .iter()
            .flat_map(|path| floor::that_are_there(path))
            .any(|path| called(&path) || path.join(FOLDER).is_dir() || holds_one(&path, 3))
}

fn holds_one(path: &Path, deep: usize) -> bool {
    const PLACES: &[&str] = &["/media", "/run/media", "/mnt"];
    if path.join(FOLDER).is_dir() {
        return true;
    }
    if deep == 0 || !PLACES.iter().any(|place| path.starts_with(place)) {
        return false;
    }
    // Only as far down as drives go.
    let place = |path: &Path| PLACES.contains(&path.to_string_lossy().as_ref());
    // `/media/sam` holds the drives of sam.
    let above = place(path) || path.parent().is_some_and(place);
    above
        && std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .any(|one| {
                one.path().join(FOLDER).is_dir()
                    || std::fs::read_dir(one.path())
                        .into_iter()
                        .flatten()
                        .flatten()
                        .any(|one| one.path().join(FOLDER).is_dir())
            })
}

impl Assistant {
    pub(super) fn backup_state(&self) -> State {
        State::read(&self.look_up(&[TOOL, "look"].join(" ")).stdout)
    }

    pub(super) fn backup(
        &mut self,
        session: &mut Session,
        wish: Wish,
        progress: OnProgress,
    ) -> Reply {
        let state = self.backup_state();
        match wish {
            // Where there is one already, it is that one.
            Wish::Unclear if !state.is_here() => self.which_backup(&state),
            Wish::Unclear => self.back_up_all(session, &state, None, progress),
            Wish::Now(drive) => self.back_up_all(session, &state, drive.as_deref(), progress),
            Wish::Status => self.about_the_backup(&state),
            Wish::ByItself(on) => self.backs_up_by_itself(&state, on),
            Wish::Get(name) => self.get_from_the_backup(session, &state, &name, progress),
            Wish::AllBack => self.all_from_the_backup(session, &state, progress),
            Wish::Show => match state.with_one() {
                Some(drive) => {
                    let folder = drive.place.join(FOLDER);
                    let plan = Plan::new(
                        t!("backup.open_it"),
                        vec![format!("gio open {}", quote(&folder.to_string_lossy()))],
                    );
                    self.propose(session, plan, progress)
                }
                None => self.not_here(&state),
            },
        }
    }

    /// "Make a backup" can mean the files or the system.
    fn which_backup(&self, state: &State) -> Reply {
        let system = (t!("snapshots.make_one"), "back up the system");
        let can = self.snapshot_state().helper;
        match (state.drives.is_empty(), can) {
            (true, true) => Reply::say(t!("backup.only_the_system")).choice(system.0, system.1),
            (true, false) => Reply::sorry(t!("backup.no_drive")),
            (false, true) => Reply::say(t!("backup.files_or_system"))
                .choice(t!("backup.my_files"), ALL)
                .choice(system.0, system.1)
                .choice(t!("backup.both"), BOTH),
            (false, false) => Reply::say(t!("backup.none")).choice(t!("backup.my_files"), ALL),
        }
    }

    /// Asked for something in it, and it can't be reached.
    fn not_here(&self, state: &State) -> Reply {
        match (&state.at, state.done) {
            (Some(at), Some(_)) => Reply::sorry(t!("backup.not_plugged_in", drive = name_of(at))),
            _ => self.none_yet(state),
        }
    }

    fn none_yet(&self, state: &State) -> Reply {
        if state.drives.is_empty() {
            return Reply::say([t!("backup.none"), " ", t!("backup.no_drive")].concat());
        }
        Reply::say(t!("backup.none")).choice(t!("backup.back_up_now"), ALL)
    }

    fn back_up_all(
        &mut self,
        session: &mut Session,
        state: &State,
        said: Option<&str>,
        progress: OnProgress,
    ) -> Reply {
        if state.working {
            return Reply::say(t!("backup.at_it"));
        }
        if state.drives.is_empty() {
            return Reply::sorry(t!("backup.no_drive"));
        }
        let Some(drive) = state.pick(said) else {
            let text = match said {
                Some(said) => t!("backup.no_such_drive", said = said),
                None => t!("backup.which_drive").to_string(),
            };
            return state
                .drives
                .iter()
                .take(8)
                .fold(Reply::say(text), |all, one| {
                    let name = one.name();
                    let label = t!("backup.with_room", name = name, free = human_size(one.free));
                    all.choice(label, [ALL, "to", &name].join(" "))
                });
        };
        let name = drive.name();
        let summary = t!("backup.back_up_to", drive = name);
        let mut plan = Plan::new(summary, vec![make(&drive.place)]);
        // They chose this drive for it before, and ask for it now.
        if drive.has_one {
            return self.run_plan(session, &plan, progress);
        }
        // The first time it says what goes there and what doesn't.
        plan.show_first = true;
        let mut reply = self.propose(session, plan, progress);
        if reply.asks {
            let about = t!(
                "backup.what_goes_there",
                drive = name,
                free = human_size(drive.free)
            );
            let asks = reply.text.replace(t!("safe.i_cant_undo_this_one"), "");
            reply.text = [&about, "\n\n", &asks].concat();
            reply.choices.retain(|choice| choice.say != "always");
        }
        reply
    }

    pub(super) fn last_time_backed_up(&self) -> Option<DateTime<Local>> {
        self.backup_state().done
    }

    fn about_the_backup(&self, state: &State) -> Reply {
        if state.working {
            return Reply::say(t!("backup.at_it"));
        }
        let (Some(done), Some(at)) = (state.done, &state.at) else {
            return self.none_yet(state);
        };
        let mut text = t!(
            "backup.the_last",
            when = on_day_and_time(done),
            drive = name_of(at)
        );
        if let Some(left_out) = state.left_out() {
            text.push(' ');
            text.push_str(&left_out);
        }
        if state.hidden > 0 {
            text.push(' ');
            text.push_str(&t!("backup.hidden_ones", count = state.hidden));
        }
        if let Some(why) = &state.failed {
            text.push(' ');
            text.push_str(&t!("backup.the_last_try", why = why));
        }
        let here = state.with_one().is_some();
        if !here {
            text.push(' ');
            text.push_str(t!("backup.its_not_here"));
        }
        let mut reply = Reply::say(text);
        if here {
            reply = reply.choice(t!("backup.back_up_now"), ALL);
        }
        match self.settings.paco.backs_up {
            true => reply.choice(t!("backup.stop"), "stop backing up by yourself"),
            false => reply.choice(t!("backup.once_a_day"), BY_ITSELF),
        }
    }

    fn backs_up_by_itself(&mut self, state: &State, on: bool) -> Reply {
        let mut settings = self.settings.clone();
        settings.paco.backs_up = on;
        if let Err(e) = settings.save() {
            self.log("WARN", &format!("backing up by itself isn't saved: {e}"));
            return Reply::sorry(t!("housekeeping.not_saved"));
        }
        self.settings = settings;
        if !on {
            return Reply::say(t!("backup.now_off"));
        }
        // Never to a drive that nobody chose.
        if state.done.is_some() || state.with_one().is_some() {
            return Reply::say(t!("backup.now_on"));
        }
        let text = [t!("backup.now_on"), " ", t!("backup.the_first_is_yours")].concat();
        match state.drives.is_empty() {
            true => Reply::say(text),
            false => Reply::say(text).choice(t!("backup.back_up_now"), ALL),
        }
    }

    fn get_from_the_backup(
        &mut self,
        session: &mut Session,
        state: &State,
        name: &str,
        progress: OnProgress,
    ) -> Reply {
        let places = state.places();
        if places.is_empty() {
            return self.not_here(state);
        }
        let exact = Path::new(name);
        if let Some(place) = places.iter().find(|p| exact.starts_with(p)) {
            if exact.exists() {
                return self.bring_from_the_backup(session, place, exact, progress);
            }
        }
        // How it is now first, then the versions from before, newest first.
        let mut same = None;
        for place in &places {
            let found = called(place, name);
            match found.as_slice() {
                [] => {}
                [one] if one.is_file() && self.has_the_same(place, one) => {
                    same = same.or(Some(name_of(one)));
                }
                [one] => {
                    let Some(name) = same else {
                        return self.bring_from_the_backup(session, place, one, progress);
                    };
                    let say = format!("get {} from the backup", one.display());
                    return Reply::say(t!("backup.it_is_the_same", name = name))
                        .choice(t!("backup.an_older_one", when = until(place)), say);
                }
                many => {
                    let text = Reply::say(t!("backup.which_of_them", name = name));
                    return many.iter().take(6).fold(text, |all, one| {
                        let inside = one.strip_prefix(place).unwrap_or(one);
                        all.choice(
                            inside.display().to_string(),
                            format!("get {} from the backup", one.display()),
                        )
                    });
                }
            }
        }
        match same {
            Some(name) => Reply::say(t!("backup.it_is_the_same", name = name)),
            // A model can't know better.
            None => Reply::sorry(t!("backup.not_in_it", name = name))
                .choice(t!("backup.open_it"), "show my backup"),
        }
    }

    fn has_the_same(&self, place: &Path, one: &Path) -> bool {
        let inside = one.strip_prefix(place).unwrap_or(one);
        is_the_same(one, &self.parts.home.join(inside))
    }

    fn bring_from_the_backup(
        &mut self,
        session: &mut Session,
        place: &Path,
        one: &Path,
        progress: OnProgress,
    ) -> Reply {
        let inside = one.strip_prefix(place).unwrap_or(one);
        let shown = name_of(one);
        let mut target = self.parts.home.join(inside);
        let there = target.exists();
        let from = quote(&one.to_string_lossy());
        if one.is_dir() {
            // Only what is missing. What is there stays the way it is now.
            let to = quote(&target.to_string_lossy());
            let copy = format!("rsync -a --ignore-existing {from}/ {to}/");
            let mut plan = Plan::new(
                t!("backup.bring_back", name = shown),
                vec![format!("mkdir -p {to}"), copy],
            );
            plan = match there {
                true => plan,
                false => plan.with_undo(
                    t!("backup.is_back", name = shown),
                    vec![format!("gio trash -- {to}")],
                ),
            };
            return self.propose(session, plan, progress);
        }
        if there {
            if self.has_the_same(place, one) {
                return Reply::say(t!("backup.it_is_the_same", name = shown));
            }
            let stem = one.file_stem().unwrap_or_default().to_string_lossy();
            let ending = one.extension().map(|e| format!(".{}", e.to_string_lossy()));
            let beside = t!("backup.name_beside", name = stem);
            target.set_file_name(beside + &ending.unwrap_or_default());
        }
        let done = match there {
            true => t!("backup.is_beside_it", name = name_of(&target), old = shown),
            false if place.ends_with("Files") => t!("backup.is_back", name = shown),
            false => t!("backup.is_back_from", name = shown, when = until(place)),
        };
        let to = quote(&target.to_string_lossy());
        let above = target.parent().unwrap_or(&self.parts.home);
        // On a drive from Windows every file looks like a program.
        let mode = match is_a_program(one) {
            true => "",
            false => " --no-preserve=mode",
        };
        let mut commands = vec![format!("cp -n --preserve=timestamps{mode} {from} {to}")];
        if !above.is_dir() {
            commands.insert(0, format!("mkdir -p {}", quote(&above.to_string_lossy())));
        }
        let plan = Plan::new(t!("backup.bring_back", name = shown), commands)
            .with_undo(done, vec![format!("gio trash -- {to}")]);
        self.propose(session, plan, progress)
    }

    fn all_from_the_backup(
        &mut self,
        session: &mut Session,
        state: &State,
        progress: OnProgress,
    ) -> Reply {
        let Some(drive) = state.with_one() else {
            return self.not_here(state);
        };
        let place = quote(&drive.place.to_string_lossy());
        let mut plan = Plan::new(
            t!("backup.bring_all_back"),
            vec![[TOOL, "return", &place].join(" ")],
        );
        plan.show_first = true;
        let mut reply = self.propose(session, plan, progress);
        if reply.asks {
            let asks = reply.text.replace(t!("safe.i_cant_undo_this_one"), "");
            reply.text = [t!("backup.only_whats_missing"), "\n\n", &asks].concat();
            reply.choices.retain(|choice| choice.say != "always");
        }
        reply
    }

    /// What to say after a backup was made or not. `None` for anything else.
    pub(super) fn after_a_backup(
        &self,
        plan: &Plan,
        failed: Option<(&str, &str)>,
        output: &str,
    ) -> Option<Reply> {
        let rest = plan.commands.last()?.strip_prefix(TOOL)?.trim();
        if let Some((_, why)) = failed {
            let why = why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
            return Some(Reply::sorry(t!("backup.didnt_work", why = why.trim())));
        }
        if rest.starts_with("return ") {
            let count = output
                .lines()
                .find_map(|line| line.strip_prefix("back=")?.parse::<usize>().ok());
            return Some(Reply::say(match count {
                Some(0) => t!("backup.nothing_was_missing").to_string(),
                Some(count) => t!("backup.all_back", count = count),
                None => t!("backup.done_so").to_string(),
            }));
        }
        let state = self.backup_state();
        let mut text = match &state.at {
            Some(at) => t!("backup.made", drive = name_of(at)),
            None => t!("backup.done_so").to_string(),
        };
        if let Some(left_out) = state.left_out() {
            text.push(' ');
            text.push_str(&left_out);
        }
        let mut reply = Reply::say(text);
        let system = self.snapshot_state();
        if system.helper && !system.on {
            reply = reply.choice(t!("backup.the_system_too"), "back up the system");
        }
        Some(match self.settings.paco.backs_up {
            true => reply,
            false => reply.choice(t!("backup.once_a_day"), BY_ITSELF),
        })
    }

    /// Called now and then. Begins one when that is switched on, a day went
    /// by, and the drive that was chosen for it is there.
    pub fn back_up_when_its_time(&mut self) {
        if !self.settings.paco.backs_up {
            return;
        }
        // Read from the file first, so that nothing starts every half minute.
        let kept = std::fs::read_to_string(stores::at("backup")).unwrap_or_default();
        let now = Local::now();
        let lately = |time: DateTime<Local>, apart| now - time < apart && time <= now;
        if State::read(&kept).done.is_some_and(|d| lately(d, APART)) {
            return;
        }
        let began = self.parts.memory.get_value(BEGAN).ok().flatten();
        let began = began.and_then(|b| DateTime::parse_from_rfc3339(&b).ok());
        if began.is_some_and(|b| lately(b.with_timezone(&Local), AGAIN)) {
            return;
        }
        let state = self.backup_state();
        let Some(drive) = state.with_one().filter(|_| !state.working) else {
            return;
        };
        if self.parts.memory.set(BEGAN, &now.to_rfc3339()).is_err() {
            return;
        }
        // On its own, so an update of TalkOS doesn't cut it off, and behind
        // everything else that wants the computer.
        self.look_up(&format!(
            "systemd-run --user --collect --quiet --unit=talkos-backup --nice=19 \
             -p IOSchedulingClass=idle -p StandardOutput=null {}",
            make(&drive.place)
        ));
    }

    /// Someone who counts on it has to know when it doesn't happen. Once for
    /// each reason.
    pub(super) fn backup_that_failed(&self) -> Option<String> {
        const SAID: &str = "said that a backup failed";
        if !self.settings.paco.backs_up || self.is_private() {
            return None;
        }
        let kept = std::fs::read_to_string(stores::at("backup")).ok()?;
        let why = State::read(&kept).failed?;
        if self.parts.memory.get_value(SAID).ok()?.as_deref() == Some(why.as_str()) {
            return None;
        }
        self.parts.memory.set(SAID, &why).ok()?;
        Some(t!("backup.no_backup_because", why = why))
    }
}

/// Drives from Windows only know every second second.
fn is_the_same(one: &Path, other: &Path) -> bool {
    let (Ok(a), Ok(b)) = (one.metadata(), other.metadata()) else {
        return false;
    };
    let near = match (a.modified(), b.modified()) {
        (Ok(a), Ok(b)) => {
            let apart = a.duration_since(b).unwrap_or_else(|e| e.duration());
            apart.as_secs() <= 2
        }
        _ => false,
    };
    a.len() == b.len() && near
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right_of(all: &str) -> (usize, Vec<String>) {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = match understand(text) {
                Some(Wish::Now(_)) => "now",
                Some(Wish::Unclear) => "which",
                Some(Wish::Status) => "status",
                Some(Wish::ByItself(true)) => "by itself",
                Some(Wish::ByItself(false)) => "not by itself",
                Some(Wish::Get(_)) => "get",
                Some(Wish::AllBack) => "all back",
                Some(Wish::Show) => "show",
                None => "-",
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        (all.lines().count(), wrong)
    }

    #[test]
    fn it_is_asked_for_in_many_ways() {
        let (_, wrong) = right_of(include_str!("../../../tests/people/backup.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn ways_to_say_it_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/backup_unseen.tsv");
        let (many, wrong) = right_of(all);
        println!("{} of {many} right", many - wrong.len());
        assert!(wrong.len() * 4 <= many, "only {} right", many - wrong.len());
    }

    #[test]
    fn names_are_kept_the_way_they_are_written() {
        let get = |name: &str| Some(Wish::Get(name.into()));
        assert_eq!(
            understand("get Notes.txt back from the backup"),
            get("Notes.txt")
        );
        assert_eq!(
            understand("restore my Letters folder from my backup"),
            get("Letters folder")
        );
        let to = |name: &str| Some(Wish::Now(Some(name.into())));
        assert_eq!(understand("back up everything to Blue"), to("blue"));
        assert_eq!(understand("back up my files to the red drive"), to("red"));
        assert_eq!(
            understand("I want to back up everything"),
            Some(Wish::Now(None))
        );
    }

    #[test]
    fn the_right_drive_is_picked() {
        let state = State::read(
            "drive=new\t1000\t/media/sam/My Red\ndrive=has\t2000\t/media/sam/Blue\n\
             done=2026-12-24T10:00:00+00:00\nskipped=2\nat=/media/sam/Blue\nfailed=a=b\n",
        );
        assert_eq!(state.pick(None).unwrap().name(), "Blue");
        assert_eq!(state.pick(Some("red")).unwrap().name(), "My Red");
        assert_eq!(state.pick(Some("green")), None);
        assert_eq!(state.with_one().unwrap().free, 2000 * 1024);
        assert!(state.done.is_some() && !state.working);
        assert_eq!((state.skipped, state.failed.as_deref()), (2, Some("a=b")));
        let two = State::read("drive=new\t1\t/media/sam/A\ndrive=new\t1\t/media/sam/B\n");
        assert_eq!(two.pick(None), None);
        // Another drive with a folder of the same name is another drive.
        let said = |red: &str, blue: &str| {
            let drives =
                format!("drive={red}\t1\t/media/sam/Red\ndrive={blue}\t1\t/media/sam/Blue");
            State::read(
                &[
                    &drives,
                    "\ndone=2026-12-24T10:00:00+00:00\nid=77-A\nat=/media/sam/Blue\n",
                ]
                .concat(),
            )
        };
        let away = said("has", "has");
        assert!(away.with_one().is_none() && away.pick(None).is_none());
        let there = said("last", "has");
        assert_eq!(there.with_one().unwrap().name(), "Red");
        assert_eq!(there.pick(None).unwrap().name(), "Red");
    }

    #[test]
    fn nothing_he_comes_up_with_reaches_a_backup() {
        let touched = |command: &str| {
            let home = Path::new("/home/sam");
            is_touched_by(&Reach::of(&[command.to_string()], home, home))
        };
        for command in [
            "rm -rf '/media/sam/Blue/TalkOS backup'",
            "rm -rf /media/sam/Blue/TalkOS\\ backup/Older",
            "rm -rf /media/sam/Blue/talkos\\ BACKUP",
            "rm -rf /media/sam/Blue/Talk*",
            "rm -rf /media/sam/Blue/'TalkOS'\" backup\"",
            "cd /media/sam/Blue && rm -rf TalkOS*",
            "mv '/media/sam/Blue/TalkOS backup' /tmp",
            "gio trash '/media/sam/Blue/TalkOS backup'",
            "find '/media/sam/Blue/TalkOS backup' -delete",
            "rsync -a --delete ~/x/ '/media/sam/Blue/TalkOS backup/'",
            "echo x > '/media/sam/Blue/TalkOS backup/note'",
            "sudo bash -c \"rm -rf '/media/sam/Blue/TalkOS backup'\"",
            "d='/media/sam/Blue/TalkOS backup'; rm -rf \"$d\"",
        ] {
            assert!(touched(command), "{command}");
        }
        for command in [
            "rm -rf /media/sam/Blue/films",
            "rm ~/talkos.txt",
            "mv ~/a.txt /media/sam/Blue",
        ] {
            assert!(!touched(command), "{command}");
        }
    }
}
