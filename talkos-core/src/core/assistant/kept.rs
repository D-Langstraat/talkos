//! "Where are they saved?", "how big is that?", "what's not in it?", "is it
//! safe if my disk dies?" about something Paco made or keeps: the backups of
//! the system, the backup of the files, a file, a list.
//!
//! All of it is read from the computer at that moment, and no model is asked.
//! A question counts only when all of its words are about that. Said without
//! a name, it is about what the last words were about.

use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeDelta};

use super::again::IT;
use super::chats::on_day_and_time;
use super::engine::{Assistant, Session};
use super::reply::Reply;
use super::subject::Kind;
use super::{backup, snapshots};
use crate::core::files::find::human_size;
use crate::core::paths;
use crate::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kept {
    /// The backups of the system, which are snapshots.
    System,
    /// The backup of the files on another drive.
    Files,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum About {
    Kept(Kept),
    /// "My backups": whichever there are.
    Backups,
    List(String),
    /// "It", "them", or nothing at all.
    It,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ask {
    Where,
    Size,
    When,
    Next,
    /// What is in it, or whether that is.
    Inside(Option<String>),
    /// What stays when the disk doesn't.
    Safe,
    HowBack,
    What,
    /// All of them, or just the last.
    Delete(bool),
    Show,
}

/// Around a question, and no part of what it asks.
const SMALL: &[&str] = &[
    "a", "actually", "all", "also", "an", "and", "are", "be", "been", "but", "by", "can", "could",
    "did", "do", "does", "even", "exactly", "for", "has", "have", "he", "here", "hey", "i", "if",
    "is", "just", "know", "last", "lol", "me", "my", "now", "of", "off", "ok", "okay", "on", "one",
    "ones", "our", "paco", "please", "right", "see", "show", "so", "tell", "the", "then", "there",
    "to", "us", "was", "we", "were", "will", "would", "you", "your", "yours", "about", "at",
    "whole", "any", "get", "gets", "got", "with", "every", "always", "newest", "latest", "ever",
];

struct Words<'a>(Vec<&'a str>);

impl Words<'_> {
    fn has(&self, any: &[&str]) -> bool {
        self.0.iter().any(|w| any.contains(w))
    }

    fn says(&self, two: &[&str]) -> bool {
        self.0.windows(two.len()).any(|w| w == two)
    }

    /// Nothing is left over that says something else.
    fn only(&self, own: &[&str]) -> bool {
        self.left(own).is_empty()
    }

    fn left(&self, own: &[&str]) -> Vec<&str> {
        self.0
            .iter()
            .filter(|w| !SMALL.contains(w) && !IT.contains(w) && !own.contains(w))
            .filter(|w| **w != "they")
            .copied()
            .collect()
    }
}

const DISKS: &[&str] = &[
    "disk", "disks", "drive", "drives", "computer", "laptop", "pc", "machine", "ssd", "hdd",
    "hard", "folder", "place",
];

fn understand(text: &str) -> Option<(About, Ask)> {
    let low = snapshots::by_one_name(&text.to_lowercase())
        .replace("'s", " is")
        .replace("s'", "s")
        .replace("wheres ", "where is ")
        .replace("whats ", "what is ")
        .replace("isn't", "is not")
        .replace("aren't", "are not")
        .replace("doesn't", "does not");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() || words.len() > 16 {
        return None;
    }
    let is_system = |w: &&&str| ["snapshot", "snapshots"].contains(*w);
    let is_backup = |w: &&&str| ["backup", "backups"].contains(*w);
    let about = if words.iter().any(|w| is_system(&w)) {
        About::Kept(Kept::System)
    } else if words.iter().any(|w| is_backup(&w)) {
        let of_files = words.iter().any(|w| ["files", "stuff"].contains(w));
        match of_files {
            true => About::Kept(Kept::Files),
            false => About::Backups,
        }
    } else if let Some(at) = words.iter().position(|w| *w == "list").filter(|at| *at > 0) {
        // "Where is my shopping list", "how long is the to-do list".
        let name: Vec<&str> = words[..at]
            .iter()
            .rev()
            .take_while(|w| !SMALL.contains(w) && !IT.contains(w))
            .copied()
            .collect();
        if name.is_empty() || name.len() > 3 {
            return None;
        }
        About::List(name.into_iter().rev().collect::<Vec<_>>().join(" "))
    } else {
        About::It
    };
    // "What is in my shopping list" shows it already.
    let named: Vec<&str> = match &about {
        About::List(list) => list.split(' ').chain(["list", "lists"]).collect(),
        _ => vec!["snapshot", "snapshots", "backup", "backups"],
    };
    let points = words.iter().any(|w| IT.contains(w) || *w == "they");
    let words = Words(words.into_iter().filter(|w| !named.contains(w)).collect());
    // "Where are you?" and "how old am I?" are about someone.
    let short = words.0.len() <= 5 && !words.has(&["you", "we", "i", "he", "she"]);
    if about == About::It && !points && !short {
        return None;
    }
    // "What if you make one" and the like.
    let first = words.0.first().copied().unwrap_or_default();
    let of_the_files = ["files", "stuff"];
    let own = |more: &[&'static str]| -> Vec<&str> {
        more.iter()
            .chain(DISKS)
            .chain(&of_the_files)
            .copied()
            .collect()
    };

    let kept = [
        "where", "saved", "stored", "kept", "keep", "save", "store", "located", "location", "live",
        "find", "go", "went", "put", "made", "which", "what", "in", "make", "located", "path",
        "sit", "is", "end", "up",
    ];
    let asks_where = words.has(&["where"])
        || words.has(&["which", "what"])
            && words.has(&["folder", "drive", "disk", "path", "place"]);
    let breaks = [
        "dies", "die", "died", "dead", "break", "breaks", "broken", "broke", "fail", "fails",
        "failed", "crash", "crashes", "crashed", "stolen", "lost", "burns", "lose", "gone",
    ];
    if words.has(&["safe"]) || words.has(&breaks) && words.has(&["if", "when"]) {
        let all = [
            &breaks[..],
            &[
                "safe", "happens", "happen", "what", "when", "still", "stays", "stay", "survive",
                "survives", "help", "helps", "too", "in", "case", "gets", "goes", "go", "how",
                "from", "keep", "kept", "saved",
            ],
        ]
        .concat();
        return words.only(&own(&all)).then_some((about, Ask::Safe));
    }
    if asks_where {
        return words.only(&own(&kept)).then_some((about, Ask::Where));
    }
    let big = ["big", "large", "heavy", "space", "room", "gigabytes", "gb"];
    if words.has(&["size"]) || first == "how" && words.has(&big) {
        let all = [
            &big[..],
            &[
                "how", "much", "size", "take", "takes", "taking", "use", "uses", "using", "what",
                "many", "in", "up", "total", "need", "needs",
            ],
        ]
        .concat();
        return words.only(&own(&all)).then_some((about, Ask::Size));
    }
    if words.has(&["next"]) || words.says(&["how", "often"]) {
        let all = [
            "when",
            "next",
            "how",
            "often",
            "make",
            "made",
            "back",
            "up",
            "come",
            "run",
            "happen",
            "happens",
            "automatic",
            "automatically",
            "again",
            "itself",
            "yourself",
            "time",
            "what",
        ];
        return words.only(&own(&all)).then_some((about, Ask::Next));
    }
    if first == "when" || words.says(&["how", "old"]) || words.says(&["how", "recent"]) {
        let all = [
            "when", "how", "old", "recent", "made", "make", "taken", "take", "created", "from",
            "changed", "change", "time", "saved", "day",
        ];
        return words.only(&own(&all)).then_some((about, Ask::When));
    }
    if first == "how"
        && words.has(&["back", "use", "restore", "return", "undo"])
        && !words.has(&["up"])
    {
        let all = [
            "how", "back", "use", "restore", "return", "go", "bring", "undo", "from", "put", "it",
        ];
        return words.only(&own(&all)).then_some((about, Ask::HowBack));
    }
    if ["delete", "remove", "erase", "trash"].contains(&first) || words.says(&["get", "rid"]) {
        let all = ["delete", "remove", "erase", "trash", "rid", "old"];
        let them = words.has(&["them", "these", "those", "all"]) || low.contains("ups");
        return words.only(&all).then_some((about, Ask::Delete(them)));
    }
    if ["open", "show", "list"].contains(&first) {
        return words
            .only(&["open", "show", "list"])
            .then_some((about, Ask::Show));
    }
    let holds = [
        "contain", "contains", "include", "includes", "included", "cover", "covers", "covered",
        "missing", "inside",
    ];
    let in_it = words.0.iter().zip(words.0.iter().skip(1)).any(|(a, b)| {
        *a == "in"
            && (IT.contains(b)
                || *b == "there"
                || about != About::It && ["the", "my", "a"].contains(b))
    }) || words.0.last() == Some(&"in")
        || words.says(&["it", "have"])
        || words.says(&["they", "have"]);
    let asks = [
        "what", "is", "are", "does", "do", "did", "which", "has", "have",
    ]
    .contains(&first);
    if asks && (words.has(&holds) || in_it || words.says(&["part", "of"])) {
        let all = [
            &holds[..],
            &["what", "in", "not", "which", "part", "everything", "too"],
        ]
        .concat();
        let left = words.left(&all);
        if left.len() > 3 {
            return None;
        }
        // "What is in it" about a file is a question for whoever reads files.
        let what = (!left.is_empty()).then(|| left.join(" "));
        return Some((about, Ask::Inside(what)));
    }
    if first == "what" && (points || about != About::It) && !words.has(&["have", "there"]) {
        let all = ["what", "mean", "means", "called", "word"];
        return words.only(&all).then_some((about, Ask::What));
    }
    None
}

/// Words for what belongs to a person and not to the system.
fn is_theirs(what: &str) -> bool {
    const THEIRS: &[&str] = &[
        "file",
        "files",
        "document",
        "documents",
        "photo",
        "photos",
        "picture",
        "pictures",
        "image",
        "images",
        "music",
        "song",
        "songs",
        "video",
        "videos",
        "movie",
        "movies",
        "download",
        "downloads",
        "desktop",
        "home",
        "folder",
        "folders",
        "stuff",
        "letters",
        "note",
        "notes",
        "data",
        "personal",
        "own",
        "mail",
        "emails",
    ];
    what.split(' ').any(|w| THEIRS.contains(&w))
}

fn is_of_the_system(what: &str) -> bool {
    const ITS: &[&str] = &[
        "app",
        "apps",
        "program",
        "programs",
        "application",
        "applications",
        "setting",
        "settings",
        "update",
        "updates",
        "ubuntu",
        "driver",
        "drivers",
        "kernel",
        "system",
    ];
    what.split(' ').any(|w| ITS.contains(&w))
}

/// What a backup of the files leaves out, on purpose.
fn stays_here(what: &str) -> bool {
    const OURS: &[&str] = &[
        "chat",
        "chats",
        "conversation",
        "conversations",
        "password",
        "passwords",
        "key",
        "keys",
        "trash",
        "model",
        "models",
        "reminders",
        "list",
        "lists",
        "memory",
    ];
    what.split(' ').any(|w| OURS.contains(&w))
}

/// All that is in a folder. `None` when counting it takes too long.
fn weight_of(folder: &Path, until: Instant) -> Option<u64> {
    let mut sum = 0;
    let mut open = vec![folder.to_path_buf()];
    while let Some(next) = open.pop() {
        for one in std::fs::read_dir(next).into_iter().flatten().flatten() {
            if Instant::now() > until {
                return None;
            }
            match one.metadata() {
                Ok(about) if about.is_dir() => open.push(one.path()),
                Ok(about) => sum += about.len(),
                Err(_) => {}
            }
        }
    }
    Some(sum)
}

impl Assistant {
    /// Keeps in mind what this was about, for "where is it?" after it.
    pub(super) fn is_about_kept(&self, kept: Kept) {
        self.kept_now.set(Some(kept));
    }

    pub(super) fn about_what_is_kept(
        &mut self,
        session: &mut Session,
        text: &str,
    ) -> Option<Reply> {
        let (about, ask) = understand(text)?;
        // Said with their name, these have rules of their own.
        let of_the_system = about == About::Kept(Kept::System);
        if about != About::It && ask == Ask::Show || of_the_system && matches!(ask, Ask::Delete(_))
        {
            return None;
        }
        let fresh = self.subject.clone().filter(|s| s.is_fresh());
        let kept = match about {
            About::Kept(kept) => kept,
            About::Backups => {
                let last = fresh.as_ref().and_then(|s| s.kind.kept());
                let files = || self.backup_state().has_one();
                let system = || !self.snapshot_state().is_empty();
                match last {
                    Some(kept) => kept,
                    None if !files() && system() => Kept::System,
                    None => Kept::Files,
                }
            }
            About::List(list) => return self.about_a_list(&list, &ask),
            About::It => {
                let subject = fresh?;
                match subject.kind {
                    Kind::File => return self.about_a_file(&ask),
                    Kind::List => {
                        let list = subject.name.strip_prefix("my ")?.strip_suffix(" list")?;
                        return self.about_a_list(list, &ask);
                    }
                    kind => kind.kept()?,
                }
            }
        };
        let reply = match kept {
            Kept::System => self.about_the_systems(session, &ask),
            Kept::Files => self.about_the_files_backup(session, &ask),
        }?;
        self.is_about_kept(kept);
        Some(reply)
    }

    fn about_the_systems(&mut self, session: &mut Session, ask: &Ask) -> Option<Reply> {
        let state = self.snapshot_state();
        // These have an answer whether there is one or not.
        let make = |reply: Reply| reply.choice(t!("snapshots.make_one_now"), "back up the system");
        let files = |reply: Reply| match self.backup_state().has_one() {
            true => reply,
            false => reply.choice(t!("backup.my_files"), "back up my files"),
        };
        let look = &mut |_| {};
        match ask {
            Ask::What => {
                return Some(self.snapshots(session, snapshots::Wish::What, look));
            }
            Ask::Next => {
                return Some(match state.on {
                    true => Reply::say(t!("kept.before_the_next_update")),
                    false => Reply::say(t!("kept.only_when_you_ask")).choice(
                        t!("snapshots.before_every_update"),
                        snapshots::BEFORE_UPDATES,
                    ),
                });
            }
            Ask::Inside(None) => return Some(files(Reply::say(t!("kept.in_the_system")))),
            Ask::Inside(Some(what)) if is_theirs(what) => {
                return Some(files(Reply::say(t!("kept.your_files_arent"))));
            }
            Ask::Inside(Some(what)) if is_of_the_system(what) => {
                return Some(Reply::say(t!("kept.those_are")));
            }
            Ask::Inside(Some(_)) => return Some(files(Reply::say(t!("kept.in_the_system")))),
            _ => {}
        }
        if state.is_empty() {
            return Some(make(Reply::say(t!("snapshots.none"))));
        }
        let place = self.where_the_system_goes();
        Some(match ask {
            Ask::Where => {
                let mut text = match &place.other {
                    Some(other) => t!("kept.system_elsewhere", drive = other),
                    None => t!("kept.system_here").to_string(),
                };
                if let Some(size) = place.size {
                    text.push(' ');
                    text.push_str(&t!("kept.thats", size = human_size(size)));
                }
                if place.other.is_some() {
                    return Some(Reply::say(text));
                }
                text.push_str("\n\n");
                text.push_str(t!("kept.not_a_broken_disk"));
                files(Reply::say(text))
            }
            Ask::Size => match place.size {
                Some(size) => Reply::say(t!(
                    "kept.system_size",
                    count = state.how_many(),
                    size = human_size(size),
                    free = human_size(state.free())
                )),
                None => Reply::sorry(t!("kept.cant_tell_the_size")),
            },
            Ask::When => {
                let newest = state.newest()?;
                let more = state.how_many() > 1;
                let text = t!("kept.newest", when = newest);
                let reply = Reply::say(text);
                match more {
                    true => reply.choice(t!("snapshots.show_them"), "show my system backups"),
                    false => reply,
                }
            }
            Ask::Safe if place.other.is_some() => Reply::say(t!("kept.system_is_safe")),
            Ask::Safe => files(Reply::say(t!("kept.same_disk"))),
            Ask::HowBack => Reply::say(t!("kept.how_the_system_goes_back")).choice(
                t!("snapshots.go_back_to_the_last"),
                "go back to the last system backup",
            ),
            Ask::Delete(all) => {
                let which = match all {
                    true => snapshots::Which::All,
                    false => snapshots::Which::Last,
                };
                self.snapshots(session, snapshots::Wish::Forget(which), look)
            }
            Ask::Show => self.snapshots(session, snapshots::Wish::List, look),
            Ask::What | Ask::Next | Ask::Inside(_) => return None,
        })
    }

    fn about_the_files_backup(&mut self, session: &mut Session, ask: &Ask) -> Option<Reply> {
        let state = self.backup_state();
        let daily = self.settings.paco.backs_up;
        let look = &mut |_| {};
        match ask {
            Ask::What => return Some(Reply::say(t!("kept.what_a_backup_is"))),
            Ask::Inside(None) => return Some(Reply::say(t!("kept.in_the_files"))),
            Ask::Inside(Some(what)) if stays_here(what) => {
                return Some(Reply::say(t!("kept.those_stay_here")));
            }
            Ask::Inside(Some(what)) if is_of_the_system(what) => {
                return Some(
                    Reply::say(t!("kept.programs_arent"))
                        .choice(t!("snapshots.make_one"), "back up the system"),
                );
            }
            _ => {}
        }
        let Some((drive, done)) = state.the_last() else {
            return Some(self.backup(session, backup::Wish::Status, look));
        };
        let here = state.is_here();
        Some(match ask {
            Ask::Where => {
                let mut text = t!("kept.files_there", drive = drive);
                if let Some(size) = self.size_of_the_backup(&state) {
                    text.push(' ');
                    text.push_str(&t!("kept.thats", size = human_size(size)));
                }
                if !here {
                    text.push(' ');
                    text.push_str(t!("backup.its_not_here"));
                    return Some(Reply::say(text));
                }
                Reply::say(text).choice(t!("backup.open_it"), "show my backup")
            }
            Ask::Size => match (self.size_of_the_backup(&state), here) {
                (Some(size), _) => Reply::say(t!(
                    "kept.files_size",
                    size = human_size(size),
                    drive = drive
                )),
                (None, true) => Reply::sorry(t!("kept.cant_tell_the_size")),
                (None, false) => Reply::sorry(t!("backup.its_not_here")),
            },
            Ask::When | Ask::Show if *ask == Ask::When || !here => {
                self.backup(session, backup::Wish::Status, look)
            }
            Ask::Next if daily => Reply::say(match here && Local::now() - done > backup::APART {
                true => t!("kept.any_minute").to_string(),
                false => t!("kept.once_a_day", drive = drive),
            }),
            Ask::Next => Reply::say(t!("kept.only_when_you_ask"))
                .choice(t!("backup.once_a_day"), backup::BY_ITSELF),
            Ask::Inside(Some(what)) => match state.holds(what) {
                Some(true) => Reply::say(t!("kept.thats_in_it", when = on_day_and_time(done))),
                Some(false) => Reply::say(t!("backup.not_in_it", name = what)),
                None => Reply::say(t!("kept.in_the_files")),
            },
            Ask::Safe => {
                let mut text = t!("kept.files_are_safe", drive = drive);
                if Local::now() - done > TimeDelta::days(2) {
                    text.push(' ');
                    text.push_str(&t!("kept.not_whats_newer", when = on_day_and_time(done)));
                }
                Reply::say(text)
            }
            Ask::HowBack => Reply::say(t!("kept.how_files_come_back"))
                .choice(t!("backup.open_it"), "show my backup")
                .choice(
                    t!("backup.bring_all_back"),
                    "restore everything from the backup",
                ),
            Ask::Delete(_) => {
                let text = t!("kept.never_deletes_that", drive = drive);
                match here {
                    true => Reply::say(text).choice(t!("backup.open_it"), "show my backup"),
                    false => Reply::say(text),
                }
            }
            Ask::Show | Ask::When => self.backup(session, backup::Wish::Show, look),
            Ask::What | Ask::Inside(None) => return None,
        })
    }

    /// The file or folder that came up last.
    fn about_a_file(&mut self, ask: &Ask) -> Option<Reply> {
        let path = self.at_hand.newest(|_| true)?;
        // Still the one it is about, and not the folder that it is in.
        self.at_hand.note(&path);
        let about = std::fs::metadata(&path).ok()?;
        let name = path.file_name()?.to_string_lossy().into_owned();
        let inside = path.parent().unwrap_or(Path::new("/"));
        Some(match ask {
            Ask::Where => {
                let folder = paths::friendly(inside);
                let text = match inside == self.parts.home {
                    true => t!("kept.file_in_home", name = name),
                    false => t!("kept.file_in", name = name, folder = folder),
                };
                Reply::say(text).choice(t!("kept.show_the_folder"), format!("open {folder}"))
            }
            Ask::Size if about.is_dir() => {
                let size = weight_of(&path, Instant::now() + Duration::from_secs(5))?;
                let things = std::fs::read_dir(&path).ok()?.count();
                Reply::say(t!(
                    "kept.folder_size",
                    name = name,
                    size = human_size(size),
                    count = things
                ))
            }
            Ask::Size => Reply::say(t!(
                "kept.file_size",
                name = name,
                size = human_size(about.len())
            )),
            Ask::When => {
                let changed: DateTime<Local> = about.modified().ok()?.into();
                Reply::say(t!(
                    "kept.last_changed",
                    name = name,
                    when = on_day_and_time(changed)
                ))
            }
            Ask::Safe => {
                let changed: DateTime<Local> = about.modified().ok()?.into();
                match self.backup_state().the_last() {
                    Some((drive, done)) if done > changed => Reply::say(t!(
                        "kept.file_is_there_too",
                        name = name,
                        drive = drive,
                        when = on_day_and_time(done)
                    )),
                    _ => Reply::say(t!("kept.only_here", name = name))
                        .choice(t!("backup.my_files"), "back up my files"),
                }
            }
            _ => return None,
        })
    }

    fn about_a_list(&self, list: &str, ask: &Ask) -> Option<Reply> {
        if !self.parts.todos.has_list(list) {
            return None;
        }
        let show =
            |reply: Reply| reply.choice(t!("kept.show_the_list"), format!("show my {list} list"));
        Some(match ask {
            Ask::Where => show(Reply::say(t!("kept.lists_are_here"))),
            Ask::Size => {
                let count = self.parts.todos.on_list(list).ok()?.len();
                show(Reply::say(t!("kept.things_on_it", count = count)))
            }
            Ask::Safe => Reply::say(t!("kept.lists_only_here")),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong_in(all: &str) -> Vec<String> {
        let mut wrong = Vec::new();
        for line in all.lines() {
            let (text, wanted) = line.split_once('\t').unwrap();
            let got = match understand(text) {
                None => "-".to_string(),
                Some((about, ask)) => {
                    let about = match about {
                        About::Kept(Kept::System) => "system".to_string(),
                        About::Kept(Kept::Files) => "files".to_string(),
                        About::Backups => "backups".to_string(),
                        About::List(list) => list,
                        About::It => "it".to_string(),
                    };
                    let ask = match ask {
                        Ask::Where => "where",
                        Ask::Size => "size",
                        Ask::When => "when",
                        Ask::Next => "next",
                        Ask::Inside(_) => "inside",
                        Ask::Safe => "safe",
                        Ask::HowBack => "how back",
                        Ask::What => "what",
                        Ask::Delete(_) => "delete",
                        Ask::Show => "show",
                    };
                    format!("{about} {ask}")
                }
            };
            if got != wanted {
                wrong.push(format!("{text}: {got}, not {wanted}"));
            }
        }
        wrong
    }

    #[test]
    fn a_question_after_it_was_made() {
        let wrong = wrong_in(include_str!("../../../tests/people/kept.tsv"));
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// Written before the code had seen them, and never looked at one by one.
    #[test]
    fn questions_that_nobody_looked_at() {
        let all = include_str!("../../../tests/people/kept_unseen.tsv");
        let (many, wrong) = (all.lines().count(), wrong_in(all).len());
        println!("{} of {many} right", many - wrong);
        assert!(wrong * 3 <= many, "only {} of {many} right", many - wrong);
    }
}
