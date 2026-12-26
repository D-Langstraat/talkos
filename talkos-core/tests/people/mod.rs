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
    // What went on a list counts like a file.
    for new in Todos::default().open().unwrap() {
        files.push(format!("on {:?}: {}", new.list, new.text));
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
        // Before the other one, because there is only one computer at a time.
        let (before, meant) = try_out(person, None, wish, wish);
        let mut s = person.at_home(Some(kept.path()));
        first(&mut s, wish);
        let answer = format!(r#"{{"request":"{wish}","action":"chat","target":""}}"#);
        s.model.answers.lock().unwrap().push(answer);
        let from = s.pretended().len();
        let reply = s.say(ways[0]);
        if reply.text.starts_with("Did you mean") {
            s.say("yes");
        } else if !look_around(&s, from, Some(&reply)).is(&meant, &before) {
            s.model.answers.lock().unwrap().clear();
            s.say(&format!("I meant {wish}"));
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
}

/// For the count with a real model: the address of an Ollama with
/// qwen3.5:4b in REAL_MODEL.
pub fn really_ask(place: &str, request: LlmRequest) -> Result<LlmResponse, LlmError> {
    let messages: Vec<_> = request
        .messages
        .unwrap_or_default()
        .iter()
        .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
        .collect();
    let mut body = serde_json::json!({
        "model": "qwen3.5:4b", "stream": false, "think": false, "messages": messages,
        "options": {
            "temperature": request.temperature.unwrap_or(0.0),
            "num_ctx": 6000,
            // So what every question starts with is read only once.
            "num_batch": 128,
            "num_predict": request.max_tokens.unwrap_or(200).min(300),
        },
    });
    if let Some(schema) = request.response_schema {
        body["format"] = schema;
    }
    let answer: serde_json::Value = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .and_then(|http| http.post(format!("{place}/api/chat")).json(&body).send())
        .and_then(|answer| answer.json())
        .map_err(|e| LlmError::Transport(e.to_string()))?;
    let text = answer["message"]["content"].as_str().unwrap_or_default();
    Ok(response(text.to_string(), "qwen3.5:4b"))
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
