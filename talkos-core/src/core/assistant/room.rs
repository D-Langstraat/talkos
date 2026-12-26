//! "Free up some disk space, but nothing from the last month."
//!
//! Says how much would go and what it is, and waits for one yes. What goes is
//! what a computer collects by itself, and what is in the trash already.
//! People's own files are never on the list.

use crate::t;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::engine::{ask_permission, Assistant, OnProgress, Pending, Session};
use super::reply::{Progress, Reply};
use super::upkeep::CLEAN_UP;
use crate::core::exec::plan::{quote, Plan};
use crate::core::files::find::human_size;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// What a program stored and didn't touch for so many days, it can do without.
const UNTOUCHED: u32 = 30;
/// Less than this isn't worth a line.
const A_LITTLE: u64 = 1024 * 1024;
/// And less than this in all isn't worth a question.
const WORTH_IT: u64 = 50 * A_LITTLE;
/// More names than this make a command nobody can read.
const NAMES: usize = 40;

/// How far back things have to stay, in days, when they said so.
pub type Keep = Option<u32>;

/// Something that can go.
#[derive(Debug, PartialEq)]
struct Goes {
    what: String,
    bytes: u64,
    command: String,
}

/// "my disk is full", "make some room but keep everything from this week"
pub fn understand(said: &str) -> Option<Keep> {
    let words: Vec<&str> = said
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let first = *words.first()?;
    if words.len() > 24 || ["how", "why", "what", "whats", "what's", "is", "did"].contains(&first) {
        return None;
    }
    let room = has(&["space", "room", "storage"]);
    let disk = has(&[
        "disk", "drive", "ssd", "storage", "computer", "laptop", "pc",
    ]);
    // Near it: "I don't need it now, and it's taking up space" asks for none.
    let is = |word: &str, any: &[&str]| any.contains(&word);
    let makes = words.iter().enumerate().any(|(at, word)| {
        let near = &words[at.saturating_sub(4)..words.len().min(at + 7)];
        is(
            word,
            &[
                "free", "make", "clear", "need", "get", "reclaim", "win", "save", "gain",
            ],
        ) && near.iter().any(|w| is(w, &["space", "room", "storage"]))
    });
    // Room between things on the screen is another kind of room.
    let elsewhere = has(&[
        "between",
        "around",
        "meeting",
        "book",
        "line",
        "icons",
        "text",
        "bar",
        "usb",
        "stick",
        "living",
        "key",
        "spacebar",
        "window",
        "windows",
        "desktop",
        "workspace",
    ]);
    let full = disk && has(&["full"]) || room && has(&["out", "low", "short"]) && !makes;
    if elsewhere || !(full || room && makes) {
        return None;
    }
    Some(limit(&words))
}

/// "nothing from the last two weeks" is 14 days, "older than a year" 365.
fn limit(words: &[&str]) -> Keep {
    let at = words.iter().position(|w| {
        [
            "last", "past", "than", "this", "previous", "recent", "newer", "younger",
        ]
        .contains(w)
    })?;
    let mut count = 1;
    for word in &words[at..] {
        count = match *word {
            "two" | "couple" => 2,
            "three" | "few" => 3,
            "four" => 4,
            "six" => 6,
            _ => word.parse().unwrap_or(count),
        };
        let days = match word.trim_end_matches('s') {
            "day" => 1,
            "week" => 7,
            "month" => 30,
            "year" => 365,
            _ => continue,
        };
        return Some(days * count);
    }
    None
}

/// What makes a file old.
#[derive(Clone, Copy, PartialEq)]
enum Since {
    Written,
    /// Neither written nor read.
    Used,
    /// On this disk. A download may say when its maker wrote it.
    Here,
}

/// Every file in a folder that is older than this, as bytes. A link counts as
/// itself, never as what it points to.
fn older_than(folder: &Path, age: Duration, since: Since) -> u64 {
    let Some(before) = SystemTime::now().checked_sub(age) else {
        return 0;
    };
    let old = |time: std::io::Result<SystemTime>| time.is_ok_and(|time| time <= before);
    let mut bytes = 0;
    let mut to_see = vec![folder.to_path_buf()];
    while let Some(path) = to_see.pop() {
        let Ok(about) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if about.is_dir() {
            let inside = std::fs::read_dir(&path).into_iter().flatten().flatten();
            to_see.extend(inside.map(|entry| entry.path()));
            continue;
        }
        let is_old = match since {
            Since::Written => old(about.modified()),
            Since::Used => old(about.modified()) && old(about.accessed()),
            Since::Here => {
                let came = u64::try_from(about.ctime()).unwrap_or(0);
                old(Ok(SystemTime::UNIX_EPOCH + Duration::from_secs(came)))
            }
        };
        if about.is_file() && is_old {
            bytes += about.len();
        }
    }
    bytes
}

fn all_in(path: &Path) -> u64 {
    older_than(path, Duration::ZERO, Since::Written)
}

fn from_the_trash(home: &Path, keep: Keep) -> Option<Goes> {
    let trash = home.join(".local/share/Trash");
    let mut names = Vec::new();
    let mut everything = true;
    let mut bytes = 0;
    for entry in std::fs::read_dir(trash.join("files")).ok()?.flatten() {
        // The note beside it was written when it was thrown away.
        let mut note = entry.file_name();
        note.push(".trashinfo");
        let note = trash.join("info").join(note);
        let age = std::fs::metadata(&note)
            .and_then(|about| about.modified())
            .ok()
            .and_then(|when| when.elapsed().ok());
        let old = keep.is_none_or(|days| age.is_some_and(|age| age > DAY * days));
        if !old || names.len() >= NAMES && keep.is_some() {
            everything = false;
            continue;
        }
        bytes += all_in(&entry.path());
        names.push((entry.path(), note));
    }
    if names.is_empty() {
        return None;
    }
    let things = match names.len() {
        1 => "1 thing in the trash".to_string(),
        n => t!("room.things_in_the_trash", count = n),
    };
    let command = if everything {
        // Ubuntu's own command would empty the trash of every drive as well.
        format!(
            "find {} {} -mindepth 1 -delete",
            quote(&trash.join("files").display().to_string()),
            quote(&trash.join("info").display().to_string())
        )
    } else {
        let paths: Vec<String> = names
            .iter()
            .flat_map(|(file, note)| [file, note])
            .map(|path| quote(&path.display().to_string()))
            .collect();
        format!("rm -rf -- {}", paths.join(" "))
    };
    Some(Goes {
        what: things,
        bytes,
        command,
    })
}

fn from_the_cache(home: &Path, keep: Keep) -> Goes {
    let days = keep.unwrap_or(UNTOUCHED).max(UNTOUCHED);
    let cache = home.join(".cache");
    Goes {
        what: "copies that programs made to be faster and no longer use".into(),
        bytes: older_than(&cache, DAY * (days + 1), Since::Used),
        command: format!(
            "find {} -type f -mtime +{days} -atime +{days} -delete",
            quote(&cache.display().to_string())
        ),
    }
}

/// `root` is where the system is, which is only somewhere else in a test.
fn from_the_system(root: &Path, keep: Keep) -> Vec<Goes> {
    let packages = root.join("var/cache/apt/archives");
    let logs = root.join("var/log/journal");
    let days = keep.unwrap_or(UNTOUCHED).max(UNTOUCHED);
    vec![
        Goes {
            what: "installers of programs that are already in".into(),
            bytes: older_than(
                &packages,
                keep.map_or(Duration::ZERO, |d| DAY * (d + 1)),
                Since::Here,
            ),
            command: match keep {
                None => "sudo apt-get clean".into(),
                Some(days) => format!(
                    "sudo find /var/cache/apt/archives -name '*.deb' -ctime +{days} -delete"
                ),
            },
        },
        Goes {
            what: "system logs from longer ago".into(),
            bytes: older_than(&logs, DAY * (days + 1), Since::Written),
            command: format!("sudo journalctl --vacuum-time={days}d"),
        },
    ]
}

/// Versions of a snap that were replaced and are only kept in case.
fn old_snaps(list: &str, root: &Path, keep: Keep) -> Vec<Goes> {
    let mut found = Vec::new();
    for line in list.lines().filter(|line| line.contains("disabled")) {
        let mut parts = line.split_whitespace();
        let (Some(name), Some(_), Some(revision)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let file = root.join(format!("var/lib/snapd/snaps/{name}_{revision}.snap"));
        let age = keep.map_or(Duration::ZERO, |days| DAY * days);
        let bytes = older_than(&file, age, Since::Written);
        if bytes > 0 {
            found.push(Goes {
                what: format!("the version of {name} before this one"),
                bytes,
                command: format!(
                    "sudo snap remove {} --revision={}",
                    quote(name),
                    quote(revision)
                ),
            });
        }
    }
    found
}

fn in_days(days: u32) -> String {
    match days {
        1 => "last day".into(),
        7 => "last week".into(),
        30 => "last month".into(),
        365 => "last year".into(),
        days => format!("last {days} days"),
    }
}

impl Assistant {
    pub(super) fn make_room(
        &mut self,
        session: &mut Session,
        keep: Keep,
        progress: OnProgress,
    ) -> Reply {
        progress(Progress::Doing(t!("room.looking_what_can_go").into()));
        let home = self.parts.home.clone();
        let root = Path::new("/");
        let mut all: Vec<Goes> = from_the_trash(&home, keep).into_iter().collect();
        all.push(from_the_cache(&home, keep));
        all.extend(from_the_system(root, keep));
        let snaps = self.look_up("snap list --all 2>/dev/null").stdout;
        all.extend(old_snaps(&snaps, root, keep));
        // When these came isn't known, so a limit keeps them.
        if let (None, Ok(left)) = (keep, self.left_over()) {
            if !left.names.is_empty() {
                all.push(Goes {
                    what: t!(
                        "room.that_nothing_needs_anymore",
                        size = left.count_in_words()
                    ),
                    bytes: left.bytes,
                    command: CLEAN_UP.to_string(),
                });
            }
        }
        all.retain(|goes| goes.bytes >= A_LITTLE);
        all.sort_by_key(|goes| std::cmp::Reverse(goes.bytes));
        let bytes: u64 = all.iter().map(|goes| goes.bytes).sum();
        let within = keep.map_or(String::new(), |days| {
            format!(" without touching anything from the {}", in_days(days))
        });
        let more = |reply: Reply| {
            reply
                .choice(t!("room.my_biggest_files"), "show me my biggest files")
                .choice(t!("room.old_downloads"), "delete old downloads")
        };
        if bytes < WORTH_IT {
            let what = match bytes {
                0 => t!("room.theres_nothing_to_clear_away").to_string(),
                _ => t!("room.theres_only_to_clear_away", bytes = human_size(bytes)),
            };
            return more(Reply::say(t!(
                "room.the_room_is_in_your_own",
                what = what,
                within = within
            )));
        }
        let lines: Vec<String> = all
            .iter()
            .map(|goes| format!("- {}: {}", human_size(goes.bytes), goes.what))
            .collect();
        let mut commands: Vec<String> = all.iter().map(|goes| goes.command.clone()).collect();
        // A wrong password stops the rest, so what needs none goes first.
        commands.sort_by_key(|command| command.starts_with("sudo "));
        let plan = Plan::new(t!("room.free", bytes = human_size(bytes)), commands.clone());
        let promise = match keep {
            Some(days) => t!("room.nothing_from_the_goes_and_none", days = in_days(days)),
            None => t!("room.none_of_your_own_files_go").into(),
        };
        session.pending = Some(Pending::Room(plan.clone(), self.room_left()));
        more(
            ask_permission(
                t!(
                    "room.i_can_free_it_cant_be",
                    bytes = human_size(bytes),
                    lines = lines.join("\n"),
                    promise = promise
                ),
                &plan,
                &self.where_i_am(session),
            )
            .details(commands.join("\n")),
        )
    }

    /// Free bytes where the home folder is.
    pub(super) fn room_left(&self) -> u64 {
        let command = format!(
            "df --output=avail -B1 {}",
            quote(&self.parts.home.display().to_string())
        );
        let told = self.look_up(&command).stdout;
        let last = told.lines().last().unwrap_or_default();
        last.trim().parse().unwrap_or(0)
    }

    /// What it really gave, from the disk itself.
    pub(super) fn more_room(&self, before: u64, reply: Reply) -> Reply {
        let now = self.room_left();
        let won = now.saturating_sub(before);
        if !reply.ok {
            return reply;
        }
        let text = if won < A_LITTLE {
            t!("room.it_went_through_but_the_disk", now = human_size(now))
        } else {
            t!(
                "room.done_that_gave_more_and_now",
                won = human_size(won),
                now = human_size(now)
            )
        };
        Reply { text, ..reply }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_is_asked_for_in_many_ways() {
        for (said, keep) in [
            ("free up some space", None),
            ("my disk is full", None),
            ("i'm running out of space", None),
            ("i need more room on my laptop", None),
            ("can you clear some space on this computer", None),
            (
                "free up some disk space without touching anything from the last month",
                Some(30),
            ),
            (
                "make some room but leave everything from the last 2 weeks",
                Some(14),
            ),
            (
                "get me some storage back, only stuff older than a year",
                Some(365),
            ),
            (
                "clear some space, nothing from the past three days",
                Some(3),
            ),
        ] {
            assert_eq!(understand(said), Some(keep), "{said}");
        }
        for said in [
            "how much space is left",
            "make some space between the icons",
            "open disk usage",
            "make a full backup",
            "book a room for monday",
            "what's taking up space",
            "make the window full screen",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }

    fn write(path: &Path, bytes: usize, days_old: u32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![b'x'; bytes]).unwrap();
        let when = SystemTime::now() - DAY * days_old;
        let times = std::fs::FileTimes::new()
            .set_accessed(when)
            .set_modified(when);
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_times(times).unwrap();
    }

    #[test]
    fn a_limit_keeps_what_was_thrown_away_lately() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        assert_eq!(from_the_trash(home, None), None);
        let trash = home.join(".local/share/Trash");
        for (name, thrown) in [("old one", 60), ("new", 3)] {
            // The file itself is old in both cases.
            write(&trash.join("files").join(name), 100, 400);
            write(&trash.join(format!("info/{name}.trashinfo")), 10, thrown);
        }
        let all = from_the_trash(home, None).unwrap();
        assert_eq!(
            (all.bytes, all.what.as_str()),
            (200, "2 things in the trash")
        );
        let some = from_the_trash(home, Some(30)).unwrap();
        assert_eq!(some.bytes, 100);
        assert!(some.command.starts_with("rm -rf -- '"), "{}", some.command);
        assert!(some.command.contains("old one") && !some.command.contains("/new"));
    }

    #[test]
    fn a_program_keeps_the_copies_it_still_uses() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join(".cache/app");
        write(&cache.join("stale"), 100, 90);
        write(&cache.join("fresh"), 7, 2);
        assert_eq!(from_the_cache(dir.path(), None).bytes, 100);
        // A shorter limit asks for more to stay, not for more to go.
        let goes = from_the_cache(dir.path(), Some(7));
        assert!(goes.command.contains("-mtime +30 -atime +30"));
        assert_eq!(from_the_cache(dir.path(), Some(365)).bytes, 0);
        // Reading counts as using.
        let read = std::fs::File::options()
            .write(true)
            .open(cache.join("stale"));
        let now = std::fs::FileTimes::new().set_accessed(SystemTime::now());
        read.unwrap().set_times(now).unwrap();
        assert_eq!(from_the_cache(dir.path(), None).bytes, 0);
    }

    #[test]
    fn the_system_gives_up_what_it_can_do_without() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join("var/cache/apt/archives/a.deb"), 50, 2);
        write(&root.join("var/log/journal/x/old.journal"), 30, 90);
        write(&root.join("var/log/journal/x/now.journal"), 9, 0);
        write(&root.join("var/lib/snapd/snaps/firefox_41.snap"), 70, 40);
        let sizes = |keep| {
            let all = from_the_system(root, keep);
            all.iter().map(|goes| goes.bytes).collect::<Vec<_>>()
        };
        assert_eq!(sizes(None), [50, 30]);
        assert_eq!(sizes(Some(30)), [0, 30]);
        let list = "Name  Version  Rev  Tracking  Publisher  Notes\n\
                    firefox  1.0  41  latest  mozilla  disabled\n\
                    firefox  1.1  42  latest  mozilla  -\n";
        let snaps = old_snaps(list, root, Some(30));
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].command, "sudo snap remove firefox --revision=41");
        assert!(old_snaps(list, root, Some(60)).is_empty());
    }
}
