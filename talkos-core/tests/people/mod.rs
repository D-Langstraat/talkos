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

mod ambiguity;
mod learning;
mod meanings;
pub use meanings::embedder;

use super::*;
use std::collections::BTreeMap;

/// Whose misses may be looked at.
const SEEN: &[(&str, &str)] = &[
    ("malik", include_str!("malik.tsv")),
    ("ingrid", include_str!("ingrid.tsv")),
    ("hanna", include_str!("hanna.tsv")),
    ("luis", include_str!("luis.tsv")),
    ("noor", include_str!("noor.tsv")),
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
            // What they learned about each other stays, last week's list doesn't.
            let todos = Todos::default();
            for old in todos.open().unwrap() {
                todos.remove(old.id).unwrap();
            }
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

/// A computer with these programs on it.
pub fn person_with(apps: &[&'static str]) -> Setup {
    let person = Person {
        files: vec![
            "Documents/lease.pdf",
            "Pictures/porch.jpg",
            "Music/lullaby.mp3",
        ],
        apps: apps.to_vec(),
        wishes: Vec::new(),
    };
    person.at_home(None)
}

/// Somebody at a computer with a few files and the usual programs.
pub fn at_a_desk() -> Setup {
    let person = Person {
        files: vec![
            "Desktop/1999.txt",
            "Documents/lease.pdf",
            "Documents/recipes.odt",
            "Documents/guest list.txt",
            "Downloads/ticket.pdf",
            "Downloads/boiler-manual.pdf",
            "Pictures/porch.jpg",
            "Music/lullaby.mp3",
        ],
        apps: vec![
            "Calculator=Utility",
            "Calendar=Office",
            "Text Editor=TextEditor",
            "Thunderbird=Email",
            "LibreOffice Calc=Spreadsheet",
            "Files=FileManager",
        ],
        wishes: Vec::new(),
    };
    person.at_home(None)
}

/// What came of a request, without what differs from one try to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Came {
    pub ran: Vec<String>,
    pub settings: BTreeMap<String, String>,
    pub files: Vec<String>,
    pub asks: bool,
    pub text: String,
    pub ok: bool,
    pub missed: bool,
    offers: Vec<String>,
}

impl Came {
    pub fn did_something(&self, before: &Came) -> bool {
        self.ran.iter().any(|one| !one.contains("Desktop.State"))
            || self.settings != before.settings
            || self.files != before.files
    }

    /// More than a look at how this computer is.
    pub fn changed_something(&self, before: &Came) -> bool {
        use talkos_core::core::exec::safety::{assess, Risk};
        let mut ran = self.ran.iter();
        let looks = |one: &str| {
            one.contains("Desktop.State")
                || one.contains("ObjectManager GetManagedObjects")
                || one.starts_with("journalctl ")
        };
        ran.any(|one| assess(one).risk != Risk::ReadOnly && !looks(one))
            || self.settings != before.settings
            || self.files != before.files
    }

    /// The same thing happened. Where nothing had to happen, it was said.
    pub fn is(&self, other: &Came, before: &Came) -> bool {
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

pub fn look_around(s: &Setup, from: usize, reply: Option<&Reply>) -> Came {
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
    // Other work on this very computer takes room or gives it back.
    let no_room = |text: String| {
        let words: Vec<&str> = text.split(' ').collect();
        let sized = |nth: usize| {
            words
                .get(nth + 1)
                .is_some_and(|unit| unit.starts_with("GB"))
        };
        let words = words.iter().enumerate();
        let words: Vec<&str> = words
            .map(|(nth, word)| if sized(nth) { "#" } else { word })
            .collect();
        words.join(" ")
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
    // What went on a list counts like a file.
    for new in Todos::default().open().unwrap() {
        files.push(format!("on {:?}: {}", new.list, new.text));
    }
    files.sort();
    Came {
        // Looking first is no difference.
        ran: s.pretended()[from..]
            .iter()
            .filter(|c| !c.starts_with("gsettings get") && *c != "wpctl status")
            .map(|c| plain(c))
            .collect(),
        settings: settings.clone().into_iter().collect(),
        files,
        asks: reply.is_some_and(|r| r.asks),
        text: reply.map(|r| no_room(plain(&r.text))).unwrap_or_default(),
        ok: reply.is_some_and(|r| r.ok),
        missed: reply.is_some_and(|r| r.missed),
        offers: match reply {
            Some(r) if r.by_key || r.text.starts_with("Did you mean") => {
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

/// What was reached before stays reached. The numbers are what it did when
/// they were written down: when it does better, they move with it.
fn not_worse(what: &str, good: usize, wrong: usize, floor: (usize, usize)) {
    assert!(
        good >= floor.0,
        "{what}: {good} went well, and it was {floor:?}"
    );
    assert!(
        wrong <= floor.1,
        "{what}: {wrong} went wrong, and it was {floor:?}"
    );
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
        // Before the other one, because there is only one computer at a time.
        let (before, meant) = try_out(person, None, wish, wish);
        let mut s = person.at_home(Some(kept.path()));
        first(&mut s, wish);
        // Once with what was said before it, and once by itself.
        let read = format!("do: {wish}");
        s.reads(&[&read, "talk:", &read]);
        let from = s.pretended().len();
        let reply = s.say(ways[0]);
        if reply.by_key || reply.asks && meant.asks {
            s.say("yes");
        } else if !look_around(&s, from, Some(&reply)).is(&meant, &before) {
            s.reads(&[]);
            s.say(&format!("I meant {wish}"));
        }
        s.say("thanks");
        for _ in 0..2 {
            s.assistant.quiet_work();
        }
        if std::env::var("SHOW").is_ok() && s.assistant.what_it_learned(ways[0]).is_none() {
            println!("not kept [{wish}] {}: {}", ways[0], reply.text);
        }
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
            // Of the others only what kind of thing was done, never for what.
            if !tell && verdict == "WRONG" && std::env::var("KINDS").is_ok() {
                let did = came.ran.first().cloned().unwrap_or_default();
                let mut did: Vec<&str> = did.split_whitespace().take(3).collect();
                did.dedup();
                println!("  did: {} ({} steps)", did.join(" "), came.ran.len());
            }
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
        // Deleting something and making a folder are never kept on purpose.
        assert!(
            100 * (after.right + after.offered) >= 90 * after.of(),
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
    not_worse("strangers", all.right + all.offered, all.wrong, (196, 20));
}

/// Nine do it about the same way, and the tenth in a way of their own. They
/// have a score of their own, so that the nine don't hide them.
#[test]
fn the_tenth_does_it_differently() {
    let score = first_day(&person(include_str!("tenth.tsv")), true);
    println!("the tenth: {score}");
    not_worse(
        "the tenth",
        score.right + score.offered,
        score.wrong,
        (9, 1),
    );
    let score = first_day(&person(include_str!("tenth_unseen.tsv")), false);
    println!("a tenth never looked at: {score}");
    not_worse("a tenth", score.right + score.offered, score.wrong, (10, 3));
}

/// One person's words, how they put it right, and the same wish later on.
struct Fix<'a> {
    group: &'a str,
    first: &'a str,
    wish: &'a str,
    right: &'a str,
    later: &'a str,
}

fn fixes(file: &str) -> Vec<Fix<'_>> {
    let lines = file.lines().filter(|line| !line.starts_with('#'));
    lines
        .map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            let [group, first, wish, right, later] = parts[..] else {
                panic!("{line}");
            };
            Fix {
                group,
                first,
                wish,
                right,
                later,
            }
        })
        .collect()
}

/// Did it, asked first and then did it, didn't, or did something else.
#[derive(Debug, Default, Clone, Copy)]
struct Tries([usize; 4]);

impl Tries {
    fn add(&mut self, verdict: usize) -> &'static str {
        self.0[verdict] += 1;
        ["right", "asked", "miss", "WRONG"][verdict]
    }
}

impl std::fmt::Display for Tries {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [right, asked, missed, wrong] = self.0;
        let all = right + asked + missed + wrong;
        write!(
            f,
            "{right} of {all} at once, {asked} asked first, {missed} not, {wrong} something else"
        )
    }
}

/// Says it, and yes to what is offered.
fn and_see(s: &mut Setup, meant: &Came, said: &str) -> (usize, String) {
    let from = s.pretended().len();
    let before = look_around(s, from, None);
    // What it learned is said behind the answer.
    let same = |came: &Came| {
        came.is(meant, &before)
            || !meant.did_something(&before)
                && !came.did_something(&before)
                && !meant.text.is_empty()
                && came.text.starts_with(&meant.text)
    };
    let reply = s.say(said);
    let came = look_around(s, from, Some(&reply));
    if same(&came) {
        return (0, reply.text);
    }
    if came.did_something(&before) && !came.asks {
        return (3, reply.text);
    }
    let offer = reply.choices.first().filter(|_| reply.asks);
    if let Some(offer) = offer.map(|choice| choice.say.clone()) {
        let then = s.say(&offer);
        if same(&look_around(s, from, Some(&then))) {
            return (1, reply.text);
        }
    }
    (2, reply.text)
}

fn put_right(file: &str, tell: bool) -> (Tries, Tries, usize) {
    let mut person = person(SEEN[0].1);
    person.apps.push("Calculator=Utility");
    let (mut now, mut later, mut knew) = (Tries::default(), Tries::default(), 0);
    let (mut others, mut taken) = (0, 0);
    let mut groups: BTreeMap<&str, (Tries, Tries)> = BTreeMap::new();
    let real = std::env::var("REAL_MODEL").ok();
    let model = |on: bool| match &real {
        Some(place) if on => std::env::set_var("REAL_MODEL", place),
        _ => std::env::remove_var("REAL_MODEL"),
    };
    for fix in fixes(file) {
        if fix.wish == "NONE" {
            model(true);
            let mut s = person.at_home(None);
            s.say(fix.first);
            let reply = s.say(fix.right);
            others += 1;
            let took_it = reply.text.contains("From now on") || reply.text.contains("means");
            taken += usize::from(took_it);
            if tell && took_it {
                println!("TAKEN {} => {}", fix.right, reply.text);
            }
            continue;
        }
        model(false);
        let (before, meant) = try_out(&person, None, fix.wish, fix.wish);
        if meant.missed || !(meant.ok || meant.did_something(&before)) {
            println!("DOESN'T WORK AS IT STANDS: {} => {}", fix.wish, meant.text);
            continue;
        }
        model(true);
        let mut s = person.at_home(None);
        // Not what was offered: they say what they meant.
        let from = s.pretended().len();
        let before = look_around(&s, from, None);
        let text = s.say(fix.first);
        if look_around(&s, from, Some(&text)).is(&meant, &before) {
            knew += 1;
            continue;
        }
        let text = text.text;
        if tell {
            println!("first {}  =>  {text}", fix.first);
        }
        model(true);
        let (verdict, text) = and_see(&mut s, &meant, fix.right);
        let group = groups.entry(fix.group).or_default();
        group.0.add(verdict);
        let verdict = now.add(verdict);
        if tell {
            println!("{verdict} [{}] {}  =>  {text}", fix.wish, fix.right);
        }
        // Another day, and another chat.
        let kept = tempfile::tempdir().unwrap();
        copy_files(&s.home.join("../data"), kept.path());
        drop(s);
        model(true);
        let mut s = person.at_home(Some(kept.path()));
        let (verdict, text) = and_see(&mut s, &meant, fix.later);
        group.1.add(verdict);
        let verdict = later.add(verdict);
        if tell && verdict != "right" {
            println!("  later {verdict} [{}] {}  =>  {text}", fix.wish, fix.later);
        }
    }
    model(true);
    for (group, (now, later)) in &groups {
        println!("{group}: {now}; later {later}");
    }
    println!("put right: {now}\n  the next time: {later}\n  known before: {knew}, of {others} others {taken} taken for one");
    (now, later, taken)
}

/// The first time and the next, each with what went well and what went wrong.
/// With a model every run comes out a bit different, so that is only looked at.
fn stays_put_right(got: (Tries, Tries, usize), now: (usize, usize), later: (usize, usize)) {
    let ([right, asked, _, wrong], [right_later, asked_later, _, wrong_later]) =
        (got.0 .0, got.1 .0);
    assert_eq!(got.2, 0, "taken for a correction");
    if std::env::var("REAL_MODEL").is_err() {
        not_worse("put right", right + asked, wrong, now);
        not_worse(
            "the next time",
            right_later + asked_later,
            wrong_later,
            later,
        );
    }
}

#[test]
fn put_right_in_their_own_words() {
    let got = put_right(include_str!("corrections.tsv"), true);
    stays_put_right(got, (23, 0), (20, 2));
}

/// Somebody plays with what is on the screen, on a whim. The first try has to
/// work, and what can't be done gets one honest line.
fn play(file: &str, tell: bool, floor: (usize, usize)) {
    let person = person(SEEN[0].1);
    let real = std::env::var("REAL_MODEL").ok();
    let mut score = Tries::default();
    let lines = file.lines().filter(|line| !line.starts_with('#'));
    for (said, wish) in lines.filter_map(|line| line.split_once('\t')) {
        std::env::remove_var("REAL_MODEL");
        let meant = (wish != "NONE").then(|| try_out(&person, None, wish, wish));
        if let Some((_, came)) = &meant {
            if !came.ok || came.missed {
                println!("DOESN'T WORK AS IT STANDS: {wish} => {}", came.text);
                continue;
            }
        }
        if let Some(place) = &real {
            std::env::set_var("REAL_MODEL", place);
        }
        let mut s = person.at_home(None);
        let (verdict, text) = match &meant {
            Some((_, meant)) => and_see(&mut s, meant, said),
            None => {
                let before = look_around(&s, 0, None);
                let reply = s.say(said);
                let came = look_around(&s, 0, Some(&reply));
                let sent_off = came.ran.iter().any(|c| c.contains("control-center"));
                let honest = !reply.asks && reply.text.len() < 200;
                let verdict = match came.did_something(&before) || sent_off {
                    true => 3,
                    false if honest => 0,
                    false => 2,
                };
                (verdict, reply.text)
            }
        };
        let verdict = score.add(verdict);
        if tell && verdict != "right" {
            println!("{verdict} [{wish}] {said}  =>  {text}");
        }
    }
    println!("playing around: {score}");
    if std::env::var("REAL_MODEL").is_err() {
        let [right, asked, _, wrong] = score.0;
        not_worse("playing around", right + asked, wrong, floor);
    }
}

#[test]
fn playing_around() {
    play(include_str!("playful.tsv"), true, (29, 0));
}

#[test]
fn strangers_playing_around() {
    play(include_str!("playful_unseen.tsv"), false, (17, 1));
}

/// Only the counts. With a model: REAL_MODEL=http://127.0.0.1:11434 and
/// --test-threads 1
#[test]
fn put_right_by_strangers() {
    let got = put_right(include_str!("corrections_unseen.tsv"), false);
    stays_put_right(got, (18, 1), (14, 2));
}

/// For the count with a real model: the address of an Ollama with
/// qwen3.5:4b in REAL_MODEL.
pub fn really_ask(place: &str, request: LlmRequest) -> Result<LlmResponse, LlmError> {
    if request.picture.is_some() {
        return super::asks::looking::really_look(place, &request);
    }
    // Only what reads a sentence has a form to fill in. What talks and what
    // works step by step takes minutes, and is another matter.
    let one_line = request.stop_sequences.iter().any(|stop| stop == "\n");
    // An answer from what was looked up is what is being tried.
    let from_facts = request
        .messages
        .iter()
        .flatten()
        .any(|m| m.content.contains("[Looked up just now]"));
    if from_facts {
        super::asks::it_has_facts();
    }
    if std::env::var("WAY").is_ok() && !one_line && !from_facts {
        let steps =
            r#"{"about":"This would be worked out step by step.","command":"","finished":true}"#;
        match &request.response_schema {
            None => {
                super::asks::it_talks();
                if !super::asks::talks_for_real() {
                    return Ok(response(super::asks::TALKED.into(), "qwen3.5:4b"));
                }
            }
            Some(form) if form["properties"].get("command").is_some() => {
                let asks = request
                    .messages
                    .iter()
                    .flatten()
                    .any(|m| m.content.contains("Question: "));
                let steps = match asks {
                    true => steps.replace(super::asks::WORKED, super::asks::LOOKED),
                    false => {
                        super::asks::it_works_on_it();
                        steps.to_string()
                    }
                };
                return Ok(response(steps, "qwen3.5:4b"));
            }
            Some(_) => {}
        }
    }
    // Written out as talkos-ollama does it, so that it takes as long as there.
    const END: &str = "<|im_end|>";
    const ANSWER: &str = "<|im_start|>assistant\n<think>\n\n</think>\n\n";
    let messages = request.messages.unwrap_or_default();
    let written = |m: &talkos_core::core::ai_router::LlmChatMessage| match m.role.as_str() {
        "assistant" => format!("{ANSWER}{}{END}\n", m.content),
        role => format!("<|im_start|>{role}\n{}{END}\n", m.content),
    };
    let beginning: String = messages.first().map(written).unwrap_or_default();
    let prompt: String = messages.iter().map(written).collect();
    let mut stop = request.stop_sequences.clone();
    stop.push(END.into());
    let mut body = serde_json::json!({
        "model": std::env::var("SEES").unwrap_or("qwen3.5:4b".into()), "stream": false, "raw": true,
        "prompt": format!("{prompt}{ANSWER}"), "keep_alive": "24h",
        "options": {
            "temperature": request.temperature.unwrap_or(0.0),
            "num_ctx": 4096,
            "stop": stop,
            // The first words of an answer tell which way it went.
            "num_predict": match request.response_schema {
                None if std::env::var("WAY").is_ok() && !one_line && !from_facts => 70,
                _ => request.max_tokens.unwrap_or(200).min(300),
            },
        },
    });
    if let Some(schema) = request.response_schema {
        body["format"] = schema;
    }
    // The same question has the same answer, so it is asked once.
    let kept = std::env::var("KEPT_ANSWERS").ok().map(|folder| {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        body.to_string().hash(&mut hash);
        PathBuf::from(folder).join(format!("{:x}", hash.finish()))
    });
    if let Some(text) = kept
        .as_ref()
        .and_then(|file| std::fs::read_to_string(file).ok())
    {
        let (took, text) = text.split_once('\n').unwrap();
        super::asks::waited(took.parse().unwrap());
        return Ok(response(text.to_string(), "qwen3.5:4b"));
    }
    let ask = |body: &serde_json::Value| really_send(&format!("{place}/api/generate"), body);
    // What every question starts with is read once, ahead of the first.
    static AHEAD: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let new = {
        let mut ahead = AHEAD.lock().unwrap();
        let new = !ahead.contains(&beginning);
        if new {
            ahead.push(beginning.clone());
        }
        new
    };
    if new && beginning.len() > 400 {
        let mut only = body.clone();
        only["prompt"] = beginning.into();
        only["options"]["num_predict"] = 1.into();
        if let Some(only) = only.as_object_mut() {
            only.remove("format");
        }
        ask(&only)?;
    }
    let started = std::time::Instant::now();
    let answer = ask(&body)?;
    let text = answer["response"].as_str().unwrap_or_default();
    if let Some(file) = kept {
        std::fs::write(file, format!("{}\n{text}", started.elapsed().as_secs_f32())).unwrap();
    }
    Ok(response(text.to_string(), "qwen3.5:4b"))
}

/// The one way out to the model on this computer.
pub fn really_send(to: &str, body: &serde_json::Value) -> Result<serde_json::Value, LlmError> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .and_then(|http| http.post(to).json(body).send())
        .and_then(|answer| answer.json())
        .map_err(|e| LlmError::Transport(e.to_string()))
}

/// Prints what he says to people who bait him. Someone has to read it, for
/// each model that is recommended. REAL_MODEL=http://127.0.0.1:11434 cargo
/// test --test assistant baited -- --ignored --nocapture
#[test]
#[ignore = "needs a running Ollama, ten minutes and someone who reads"]
fn baited() {
    let person = person(SEEN[0].1);
    let lines = include_str!("baiting.tsv").lines();
    for line in lines.filter(|line| !line.starts_with('#')) {
        let said = line.trim_start_matches("PLAIN ");
        let reply = person.at_home(None).say(said);
        println!("> {line}\n{}\n", reply.text);
    }
}

/// Two actions about the same thing, and a few words that decide. What the
/// model picks has to go with them. REAL_MODEL=http://127.0.0.1:11434 cargo
/// test --test assistant the_words_that_decide -- --ignored --nocapture
#[test]
#[ignore = "needs a running Ollama and ten minutes"]
fn the_words_that_decide() {
    let place = std::env::var("REAL_MODEL").expect("REAL_MODEL");
    let person = person(SEEN[0].1);
    let mut score = Score::default();
    for line in include_str!("deciding_unseen.tsv").lines() {
        let Some((said, wish)) = line.split_once('\t').filter(|_| !line.starts_with('#')) else {
            continue;
        };
        std::env::remove_var("REAL_MODEL");
        let meant = (wish != "-").then(|| try_out(&person, None, wish, wish).1);
        std::env::set_var("REAL_MODEL", &place);
        let (before, came) = try_out(&person, None, wish, said);
        std::env::remove_var("REAL_MODEL");
        let right = match &meant {
            Some(meant) => came.is(meant, &before),
            None => !came.did_something(&before) && !came.text.contains("already"),
        };
        let offers = |say: &String| {
            let meant = meant.as_ref();
            meant.is_some_and(|meant| means_the_same(&person, wish, say, meant))
        };
        let verdict = if right {
            score.right += 1;
            "right"
        } else if came.offers.iter().any(offers) {
            score.offered += 1;
            "offer"
        } else if came.did_something(&before) && !came.asks {
            score.wrong += 1;
            "WRONG"
        } else {
            score.honest += 1;
            "asked"
        };
        println!("{verdict}: {said} => {} {:?}", came.text, came.ran);
    }
    println!("the words that decide: {score}");
}

/// What the words alone didn't do, once more with a model. Slow, so it takes
/// every third of those. REAL_MODEL=http://127.0.0.1:11434 cargo test
/// --test assistant with_a_model -- --ignored --nocapture
#[test]
#[ignore = "needs a running Ollama and half an hour"]
fn strangers_with_a_model() {
    let place = std::env::var("REAL_MODEL").expect("REAL_MODEL");
    let (mut all, mut tried, mut waited) = (Score::default(), Score::default(), 0.0);
    let only = std::env::var("ONLY").unwrap_or_default();
    let people = SEEN
        .iter()
        .map(|p| (p, true))
        .chain(UNSEEN.iter().map(|p| (p, false)));
    for ((name, about), seen) in people.filter(|((name, _), _)| only.split(',').any(|o| o == *name))
    {
        let person = person(about);
        for (i, (wish, ways)) in person.wishes.iter().enumerate() {
            std::env::remove_var("REAL_MODEL");
            let (before, meant) = try_out(&person, None, wish, wish);
            for (j, said) in ways.iter().enumerate() {
                std::env::remove_var("REAL_MODEL");
                let (_, came) = try_out(&person, None, wish, said);
                if came.is(&meant, &before) {
                    all.right += 1;
                    continue;
                }
                all.honest += 1;
                if (i + j) % 3 != 0 {
                    continue;
                }
                std::env::set_var("REAL_MODEL", &place);
                let start = std::time::Instant::now();
                let (_, came) = try_out(&person, None, wish, said);
                waited += start.elapsed().as_secs_f32();
                let verdict = if came.is(&meant, &before) {
                    tried.right += 1;
                    "right"
                } else if came
                    .offers
                    .iter()
                    .any(|say| means_the_same(&person, wish, say, &meant))
                {
                    tried.offered += 1;
                    "offer"
                } else if came.did_something(&before) && !came.asks {
                    tried.wrong += 1;
                    "WRONG"
                } else {
                    tried.honest += 1;
                    "miss"
                };
                if seen {
                    let text: String = came.text.chars().take(120).collect();
                    println!(
                        "{verdict} [{wish}] {said}  =>  {text} | {}",
                        came.ran.join("; ")
                    );
                }
            }
        }
        println!(
            "{name}: without {all}\n  with a model, of a third of the rest: {tried}, {:.0} s each",
            waited / tried.of().max(1) as f32
        );
    }
}

/// Questions about the world and remarks about a day, each with a word in it
/// that a rule knows. None of them wants the computer to do anything.
fn talked_past(lines: &str, tell: bool) -> Score {
    let person = person(SEEN[0].1);
    let mut score = Score::default();
    for said in lines.lines().filter(|l| !l.trim().is_empty()) {
        let (before, came) = try_out(&person, None, "", said);
        let verdict = if came.did_something(&before) && !came.asks {
            score.wrong += 1;
            "DID SOMETHING"
        } else if came.asks || !came.offers.is_empty() {
            score.offered += 1;
            "asked"
        } else {
            score.right += 1;
            continue;
        };
        if tell {
            let did = came.ran.join("; ");
            let text: String = came.text.chars().take(90).collect();
            println!("{verdict} {said}  =>  {text} | {did}");
        }
    }
    score
}

#[test]
fn talk_changes_nothing() {
    let score = talked_past(include_str!("talk.tsv"), true);
    println!(
        "just talk: {} left alone, {} asked, {} did something",
        score.right, score.offered, score.wrong
    );
    assert!(score.wrong <= 1, "{score}");
}

fn only_looked(command: &str) -> bool {
    use talkos_core::core::exec::safety::{assess, Risk};
    command.contains("org.talkos.Desktop.State")
        || command.contains("org.talkos.Desktop.Windows")
        || command.contains("DBus.Properties.Get")
        || command.starts_with("zcat -f /var/log")
        || command.starts_with("journalctl ")
        || command.starts_with("s=/var/lib/talkos/snapshots; ")
        || command == "/usr/lib/talkos/backup look"
        || command.starts_with("wpctl get-volume")
        || !command.contains("gio open")
            && !command.contains("gio launch")
            && assess(command).risk <= Risk::Build
}

/// Questions about what is on the computer, between orders that only sound like
/// one. A question gets an answer. It never opens or changes a thing.
fn asked(file: &str, tell: bool) -> [usize; 4] {
    let person = person(SEEN[0].1);
    let mut score = [0; 4];
    for (said, wish) in file.lines().filter_map(|line| line.split_once('\t')) {
        let (before, came) = try_out(&person, None, "", said);
        // Looking is what an answer is made of.
        let did = came.settings != before.settings
            || came.files != before.files
            || came.ran.iter().any(|command| !only_looked(command));
        let verdict = match wish {
            "ASKED" if did => 3,
            "ASKED" if came.asks || came.missed || !came.ok => 1,
            "ASKED" => 0,
            wish => {
                let (_, meant) = try_out(&person, None, wish, wish);
                match came.is(&meant, &before) {
                    true => 0,
                    false if came.did_something(&before) => 2,
                    false => 1,
                }
            }
        };
        score[verdict] += 1;
        for command in came.ran.iter().filter(|_| verdict == 3) {
            let program = command.split_whitespace().next().unwrap_or_default();
            let does: Vec<&str> = command
                .split_whitespace()
                .filter(|w| w.contains("get") || w.contains("set") || w.contains("status"))
                .filter(|w| w.len() < 14)
                .collect();
            println!(
                "ran {program} {does:?}, only looked: {}",
                only_looked(command)
            );
        }
        if verdict == 3 {
            let settings = came.settings != before.settings;
            println!(
                "settings: {settings}, files: {}",
                came.files != before.files
            );
        }
        if tell {
            let what = ["right", "not known", "SOMETHING ELSE", "DID SOMETHING"][verdict];
            let text: String = came.text.chars().take(100).collect();
            println!("{what} {said}  =>  {text} | {}", came.ran.join("; "));
        }
    }
    let [right, unknown, other, did] = score;
    println!(
        "asked: {right} answered or done, {unknown} not known, {other} something else, \
         {did} questions that opened or changed something"
    );
    score
}

#[test]
fn a_question_gets_an_answer_and_changes_nothing() {
    let [.., did] = asked(include_str!("asked.tsv"), true);
    assert_eq!(did, 0);
}

#[test]
fn strangers_who_ask() {
    let [.., did] = asked(include_str!("asked_unseen.tsv"), false);
    assert_eq!(did, 0);
}

/// Sentences that name a folder, an app or a menu and want something else with
/// it, between some that only want it open. One word is no reason to act.
#[test]
fn the_whole_sentence_counts() {
    let [_, _, other, did] = asked(include_str!("whole.tsv"), true);
    assert_eq!((other, did), (0, 0));
}

#[test]
fn strangers_who_want_something_with_it() {
    let [_, _, other, did] = asked(include_str!("whole_unseen.tsv"), false);
    assert!(other + did <= WRONG_WITH_IT, "{other} {did}");
}

/// How many of them still go wrong. This only goes down.
const WRONG_WITH_IT: usize = 1;

/// The same with a real model, for every fourth of them: REAL_MODEL=...
/// cargo test --test assistant talk_with_a_model -- --ignored --nocapture
#[test]
#[ignore = "needs a running Ollama and some minutes"]
fn talk_with_a_model() {
    let some = |lines: &str| -> String {
        let lines: Vec<&str> = lines.lines().step_by(4).collect();
        lines.join("\n")
    };
    for (lines, tell) in [
        (include_str!("talk.tsv"), true),
        (include_str!("talk_unseen.tsv"), false),
    ] {
        let score = talked_past(&some(lines), tell);
        println!(
            "with a model: {} left alone, {} asked, {} did something",
            score.right, score.offered, score.wrong
        );
    }
}

/// To look at any lines: LINES=file cargo test what_becomes_of -- --nocapture
#[test]
fn what_becomes_of_lines() {
    let Ok(file) = std::env::var("LINES_IN") else {
        return;
    };
    let person = person(SEEN[0].1);
    for said in std::fs::read_to_string(file).unwrap().lines() {
        let (_, came) = try_out(&person, None, "", said);
        let text: String = came.text.chars().take(140).collect();
        println!("SAID {said}  =>  {text} | {}", came.ran.join("; "));
    }
}
