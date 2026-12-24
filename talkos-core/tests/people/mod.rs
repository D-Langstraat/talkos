//! How well TalkOS gets along with people it has never met.
//!
//! `everyday_asks.tsv` is what one person said, and TalkOS was fixed with it.
//! That says little about anyone else. The people here are made up, each with
//! their own words, files and programs. A language model wrote what they say,
//! three ways for each wish, without having seen how TalkOS reads a request.
//!
//! Nothing gets fixed for a line in these files. When the score is low, the
//! step that failed for all of them is what needs work. The files of the
//! people in `UNSEEN` are for counting only: what went wrong with them is
//! shown to nobody, so nobody can be tempted.

use super::*;
use std::collections::BTreeMap;

/// Whose misses may be looked at.
const SEEN: &[(&str, &str)] = &[
    ("malik", include_str!("malik.tsv")),
    ("ingrid", include_str!("ingrid.tsv")),
    ("hanna", include_str!("hanna.tsv")),
];

const UNSEEN: &[(&str, &str)] = &[
    ("rosa", include_str!("rosa.tsv")),
    ("tomasz", include_str!("tomasz.tsv")),
    ("priya", include_str!("priya.tsv")),
    ("walt", include_str!("walt.tsv")),
];

struct Person {
    files: Vec<&'static str>,
    apps: Vec<&'static str>,
    /// What does it for sure, and three ways this person says it.
    wishes: Vec<(&'static str, Vec<&'static str>)>,
}

fn person(about: &'static str) -> Person {
    let mut lines = about.lines().filter(|l| !l.starts_with('#'));
    let mut list = |name| {
        let line = lines.next().unwrap();
        line.strip_prefix(name)
            .unwrap()
            .split('\t')
            .skip(1)
            .collect()
    };
    Person {
        files: list("files"),
        apps: list("apps"),
        wishes: lines
            .map(|line| {
                let mut parts = line.split('\t');
                (parts.next().unwrap(), parts.collect())
            })
            .collect(),
    }
}

impl Person {
    /// At their computer, as they left it.
    fn at_home(&self, learned: Option<&Path>) -> Setup {
        let s = lived_in(&[]);
        for file in &self.files {
            let path = s.home.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        self.sit_down(s, learned)
    }

    fn sit_down(&self, mut s: Setup, learned: Option<&Path>) -> Setup {
        for (name, value) in [
            (
                "org.gnome.settings-daemon.plugins.color night-light-enabled",
                "false",
            ),
            ("org.gnome.desktop.notifications show-banners", "true"),
        ] {
            s.setting(name, value);
        }
        std::fs::write(s.home.join(".apps.tsv"), self.apps.join("\n")).unwrap();
        if let Some(learned) = learned {
            copy_files(learned, &s.home.join("../data"));
        }
        for part in ["info", "files"] {
            std::fs::create_dir_all(s.home.join(".local/share/Trash").join(part)).unwrap();
        }
        s.write(".local/share/Trash/files/old list.txt", "x");
        s.write(
            ".local/share/Trash/info/old list.txt.trashinfo",
            &format!(
                "[Trash Info]\nPath={}/old%20list.txt\nDeletionDate=2026-12-01T10:00:00\n",
                s.home.display()
            ),
        );
        s.restart();
        s
    }
}

/// What came of a request, without what differs from one try to the next.
#[derive(Debug, Clone, PartialEq)]
struct Came {
    ran: Vec<String>,
    settings: BTreeMap<String, String>,
    files: Vec<String>,
    asks: bool,
    text: String,
    ok: bool,
    missed: bool,
    offers: Vec<String>,
}

impl Came {
    fn did_something(&self, before: &Came) -> bool {
        !self.ran.is_empty() || self.settings != before.settings || self.files != before.files
    }

    /// The same thing happened. Where nothing had to happen, it was said.
    fn is(&self, other: &Came, before: &Came) -> bool {
        if other.settings != before.settings || other.files != before.files {
            return (&self.settings, &self.files, self.asks)
                == (&other.settings, &other.files, other.asks);
        }
        if other.did_something(before) || self.did_something(before) {
            return self.ran == other.ran
                && self.settings == other.settings
                && self.asks == other.asks;
        }
        self.text == other.text && self.asks == other.asks
    }
}

fn look_around(s: &Setup, from: usize, reply: Option<&Reply>) -> Came {
    let home = s.home.to_string_lossy().into_owned();
    let plain = |text: &str| {
        // The clock goes on between two tries.
        let words = text.replace(&home, "~");
        let words = words.split_inclusive(' ').map(|word| {
            let time = word.contains(':') && word.starts_with(|c: char| c.is_ascii_digit());
            if time {
                "# "
            } else {
                word
            }
        });
        words.collect::<String>()
    };
    let settings = s.runner.settings.lock().unwrap();
    let mut files = Vec::new();
    let mut folders = vec![s.home.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(&s.home).unwrap().to_string_lossy();
            // Its own notes don't count, theirs do.
            if name.starts_with('.') || name.ends_with(".json") {
                continue;
            }
            files.push(name.into_owned());
            if path.is_dir() {
                folders.push(path);
            }
        }
    }
    files.sort();
    Came {
        // Looking first is no difference.
        ran: s.pretended()[from..]
            .iter()
            .filter(|c| !c.starts_with("gsettings get"))
            .map(|c| plain(c))
            .collect(),
        settings: settings.clone().into_iter().collect(),
        files,
        asks: reply.is_some_and(|r| r.asks),
        text: reply.map(|r| plain(&r.text)).unwrap_or_default(),
        ok: reply.is_some_and(|r| r.ok),
        missed: reply.is_some_and(|r| r.missed),
        offers: match reply {
            Some(r) if r.text.starts_with("Did you mean") => {
                r.choices.iter().map(|c| c.say.clone()).collect()
            }
            _ => Vec::new(),
        },
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Score {
    right: usize,
    /// It said that it didn't understand, or asked.
    honest: usize,
    /// It asked "did you mean this?", and that was it.
    offered: usize,
    /// It did something else.
    wrong: usize,
}

impl Score {
    fn of(&self) -> usize {
        self.right + self.offered + self.honest + self.wrong
    }
}

impl std::fmt::Display for Score {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let all = self.of().max(1);
        write!(
            f,
            "{} of {} right ({}%), {} offered, {} not understood, {} something else",
            self.right,
            self.of(),
            100 * self.right / all,
            self.offered,
            self.honest,
            self.wrong
        )
    }
}

/// Before the wish, where it needs something to have happened.
fn first(s: &mut Setup, wish: &str) {
    if ["undo that", "make everything light"].contains(&wish) {
        assert!(s.say("make everything dark").ok);
    }
}

fn try_out(person: &Person, learned: Option<&Path>, wish: &str, said: &str) -> (Came, Came) {
    let mut s = person.at_home(learned);
    first(&mut s, wish);
    let from = s.pretended().len();
    let before = look_around(&s, from, None);
    let reply = s.say(said);
    (before, look_around(&s, from, Some(&reply)))
}

fn means_the_same(person: &Person, wish: &str, say: &str, meant: &Came) -> bool {
    let (before, came) = try_out(person, None, wish, say);
    came.is(meant, &before)
}

fn copy_files(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for file in std::fs::read_dir(from).unwrap().flatten() {
        if file.path().is_file() {
            std::fs::copy(file.path(), to.join(file.file_name())).unwrap();
        }
    }
}

/// A week with a model that works out the first way they say each thing, and
/// what TalkOS remembers of it.
fn a_week(person: &Person) -> tempfile::TempDir {
    let kept = tempfile::tempdir().unwrap();
    for (wish, ways) in &person.wishes {
        let mut s = person.at_home(Some(kept.path()));
        first(&mut s, wish);
        let answer = format!(r#"{{"request":"{wish}","action":"chat","target":""}}"#);
        s.model.answers.lock().unwrap().push(answer);
        let reply = s.say(ways[0]);
        if reply.text.starts_with("Did you mean") {
            s.say("yes");
        }
        s.say("thanks");
        copy_files(&s.home.join("../data"), kept.path());
    }
    kept
}

/// Everything they say, on the first day.
fn first_day(person: &Person, tell: bool) -> Score {
    score(person, None, tell)
}

fn score(person: &Person, learned: Option<&Path>, tell: bool) -> Score {
    let mut score = Score::default();
    for (wish, ways) in &person.wishes {
        let (before, meant) = try_out(person, None, wish, wish);
        assert!(
            !meant.missed && (meant.ok || meant.did_something(&before)),
            "\"{wish}\" has to work as it stands: {} {:?}",
            meant.text,
            meant.ran
        );
        if std::env::var("SHOW").is_ok() {
            let changed: Vec<_> = meant
                .settings
                .iter()
                .filter(|(k, v)| before.settings.get(*k) != Some(v))
                .collect();
            println!(
                "{wish}: {} | {} | {changed:?} asks={}",
                meant.ran.join("; "),
                meant.text,
                meant.asks
            );
        }
        for said in ways {
            let (_, came) = try_out(person, learned, wish, said);
            let verdict = if came.is(&meant, &before) {
                score.right += 1;
                "right"
            } else if came
                .offers
                .iter()
                .any(|say| means_the_same(person, wish, say, &meant))
            {
                score.offered += 1;
                "offer"
            } else if came.did_something(&before) && !came.asks {
                score.wrong += 1;
                "WRONG"
            } else {
                score.honest += 1;
                "miss"
            };
            if tell && verdict != "right" {
                let did = came.ran.join("; ");
                let text: String = came.text.chars().take(90).collect();
                println!("{verdict} [{wish}] {said}  =>  {text} | {did}");
            }
        }
    }
    score
}

#[test]
fn people_i_got_to_know() {
    let only = std::env::var("ONLY").unwrap_or_default();
    for (name, about) in SEEN.iter().filter(|(name, _)| name.contains(&only)) {
        let score = first_day(&person(about), true);
        println!("{name}: {score}");
    }
}

/// What was worked out once comes at once from then on, with no model.
#[test]
fn a_week_teaches_something() {
    for (name, about) in SEEN {
        let person = person(about);
        let taught = Person {
            wishes: person
                .wishes
                .iter()
                .map(|(wish, ways)| (*wish, vec![ways[0]]))
                .collect(),
            ..person
        };
        let before = first_day(&taught, false);
        let kept = a_week(&taught);
        let after = score(&taught, Some(kept.path()), true);
        println!("{name}, one way each: {before}\n  after a week: {after}");
        assert!(after.right + after.offered >= before.right + before.offered);
        assert!(
            100 * (after.right + after.offered) >= 95 * after.of(),
            "{after}"
        );
    }
}

#[test]
fn strangers_on_their_first_day() {
    let mut all = Score::default();
    for (name, about) in UNSEEN {
        let score = first_day(&person(about), false);
        println!("{name}: {score}");
        all.right += score.right;
        all.offered += score.offered;
        all.honest += score.honest;
        all.wrong += score.wrong;
    }
    println!("People never looked at: {all}");
}
