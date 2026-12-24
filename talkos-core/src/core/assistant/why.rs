//! What a "why" is about.
//!
//! "Why did the video player crash?" is not about the last command that
//! failed. So the subject comes first: what is left of the question once the
//! asking, the trouble and the small words are gone. A thing with a name needs
//! evidence about that thing. Only a bare "why did it fail?" takes the newest
//! failure. A wrong subject is worse than no answer.

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

use super::engine::{Assistant, Session};
use super::explain::Evidence;
use super::reply::Reply;
use super::said_at;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::exec::journal::Record;
use crate::core::exec::lexer;
use crate::core::exec::safety;
use crate::core::text::shorten;

/// What a question about trouble is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct About {
    /// The words that name it. None for "that" and "it".
    pub words: Vec<String>,
    /// It went away by itself, and didn't just go wrong.
    pub closed: bool,
}

/// Words that say it went away.
const CLOSED: &[&str] = &[
    "abort",
    "aborted",
    "close",
    "closed",
    "closes",
    "closing",
    "crash",
    "crashed",
    "crashes",
    "crashing",
    "die",
    "died",
    "dies",
    "disappear",
    "disappeared",
    "dying",
    "exit",
    "exited",
    "gone",
    "quit",
    "quits",
    "quitting",
    "shut",
    "shutting",
    "vanish",
    "vanished",
];

/// Words that say something went wrong.
const TROUBLE: &[&str] = &[
    "break", "breaking", "broke", "broken", "error", "errors", "fail", "failed", "failing",
    "fails", "failure", "freeze", "freezes", "freezing", "froze", "frozen", "hang", "hanging",
    "hangs", "happen", "happened", "hung", "problem", "stop", "stopped", "stopping", "stops",
    "stuck", "trouble", "work", "worked", "working", "works", "wrong",
];

const ASKS: &[&str] = &[
    "why", "what", "what's", "whats", "how", "reason", "explain", "cause", "caused", "tell", "know",
];

/// Words that name nothing.
const SMALL: &[&str] = &[
    "a",
    "after",
    "again",
    "ago",
    "all",
    "always",
    "am",
    "an",
    "and",
    "any",
    "app",
    "application",
    "are",
    "at",
    "be",
    "because",
    "been",
    "before",
    "but",
    "by",
    "can",
    "can't",
    "come",
    "could",
    "couldn't",
    "did",
    "didn't",
    "do",
    "does",
    "doesn't",
    "don't",
    "down",
    "earlier",
    "for",
    "from",
    "get",
    "gets",
    "getting",
    "go",
    "goes",
    "going",
    "got",
    "had",
    "has",
    "hasn't",
    "have",
    "he",
    "her",
    "here",
    "hey",
    "his",
    "hour",
    "hours",
    "i",
    "in",
    "is",
    "isn't",
    "it",
    "it's",
    "its",
    "itself",
    "just",
    "keep",
    "keeps",
    "last",
    "made",
    "make",
    "makes",
    "me",
    "minute",
    "minutes",
    "morning",
    "my",
    "no",
    "not",
    "now",
    "of",
    "off",
    "on",
    "one",
    "only",
    "or",
    "our",
    "out",
    "own",
    "paco",
    "please",
    "really",
    "right",
    "she",
    "so",
    "something",
    "still",
    "sudden",
    "suddenly",
    "that",
    "that's",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "thing",
    "this",
    "those",
    "times",
    "to",
    "today",
    "tonight",
    "twice",
    "up",
    "us",
    "was",
    "wasn't",
    "we",
    "went",
    "were",
    "when",
    "while",
    "with",
    "won't",
    "would",
    "wouldn't",
    "yesterday",
    "you",
    "your",
];

/// Whatever ran in a terminal can be called that.
const A_COMMAND: &[&str] = &[
    "bash", "code", "command", "commands", "line", "message", "output", "program", "script",
    "terminal",
];

/// What it is about, when someone asks why something went wrong.
pub(super) fn about(text: &str) -> Option<About> {
    let low = text.to_lowercase().replace('’', "'");
    let words: Vec<&str> = low
        .split(|c: char| !(c.is_alphanumeric() || "'-_./+".contains(c)))
        .map(|w| w.trim_matches(['.', '\'', '-']))
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let closed = has(CLOSED);
    if words.len() > 20 || !(closed || has(TROUBLE)) || !has(ASKS) {
        return None;
    }
    let names = |w: &&&str| {
        let known = [ASKS, CLOSED, TROUBLE, SMALL, A_COMMAND];
        !known.iter().any(|list| list.contains(w)) && !w.chars().all(|c| c.is_ascii_digit())
    };
    Some(About {
        words: words.iter().filter(names).map(|w| w.to_string()).collect(),
        closed,
    })
}

impl About {
    pub fn is_bare(&self) -> bool {
        self.words.is_empty()
    }

    fn name(&self) -> String {
        self.words.join(" ")
    }

    /// Whether this command is what they mean: by its name, by what it
    /// touched, or by what it does.
    pub fn fits(&self, record: &Record) -> bool {
        if self.is_bare() {
            return true;
        }
        let does = safety::assess(&record.command).reasons.join(" ");
        let does = match record.command.contains("apt") || record.command.contains("snap") {
            true => format!("{does} install update upgrade package software"),
            false => does,
        };
        let known: Vec<String> = [&record.command, &record.stderr_tail, &does]
            .iter()
            .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
            .filter(|w| w.len() > 1)
            .map(str::to_lowercase)
            .collect();
        self.words.iter().any(|word| {
            word.split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() > 1)
                .any(|word| known.iter().any(|k| alike(word, k)))
        })
    }
}

/// "copy" and "copies", "install" and "installing".
fn alike(one: &str, other: &str) -> bool {
    let same = one
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .count();
    let (short, long) = (
        one.chars().count().min(other.chars().count()),
        one.chars().count().max(other.chars().count()),
    );
    one == other || same >= 3 && same + 1 >= short && long - same <= 3
}

/// A program that went down, as the system wrote it up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Crash {
    /// "/usr/bin/showtime"
    pub program: String,
    pub at: Option<DateTime<Local>>,
    pub signal: u32,
    /// How often by now, when the system counted.
    pub times: usize,
    pub notes: String,
}

/// Reads the first lines of every report. What the program had in its memory
/// is in there too, and stays where it is.
const REPORTS: &str = "for f in /var/crash/*.crash; do [ -r \"$f\" ] && echo \"== $f\" && \
                       head -c 2000000 \"$f\" | grep -aE \
                       '^(CrashCounter|Date|ExecutablePath|Package|Signal|SignalName|Title): ' | \
                       cut -c1-300; done 2>/dev/null; true";

pub(super) fn read(reports: &str) -> Vec<Crash> {
    let mut all: Vec<Crash> = reports
        .split("== ")
        .filter_map(|one| {
            let field = |name: &str| {
                one.lines()
                    .find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
                    .map(str::trim)
            };
            let at = field("Date").and_then(|date| {
                let naive = NaiveDateTime::parse_from_str(date, "%a %b %e %H:%M:%S %Y").ok()?;
                Local.from_local_datetime(&naive).earliest()
            });
            Some(Crash {
                program: field("ExecutablePath")?.to_string(),
                at,
                signal: field("Signal").and_then(|s| s.parse().ok()).unwrap_or(0),
                times: field("CrashCounter")
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(1),
                notes: one.lines().skip(1).collect::<Vec<_>>().join("\n"),
            })
        })
        .collect();
    all.sort_by_key(|crash| crash.at);
    all
}

impl Crash {
    fn short(&self) -> &str {
        self.program.rsplit('/').next().unwrap_or(&self.program)
    }

    fn is(&self, app: &App) -> bool {
        // "org.gnome.Showtime", or "code_code" from a snap.
        let id = app.id.rsplit(['.', '_']).next().unwrap_or_default();
        let short = self.short();
        short == app.program || short.eq_ignore_ascii_case(id)
    }

    /// Why, as far as the way it went down tells.
    fn why(&self) -> &'static str {
        match self.signal {
            // It stopped itself.
            5 | 6 => {
                "It ran into something it wasn't made for, and stopped itself. That's a mistake \
                 in the program, not something you did."
            }
            4 | 7 | 8 | 11 => "That's a mistake in the program, not something you did.",
            9 => "Something else on this computer stopped it. That happens when memory runs out.",
            _ => "I don't know why yet.",
        }
    }
}

/// Past this, nobody means it any more without saying so.
const LATELY_MS: i64 = 10 * 60 * 1000;

impl Assistant {
    fn crashes(&self) -> Vec<Crash> {
        read(&self.run_quietly(REPORTS).stdout)
    }

    /// "Why did the video player crash?"
    pub(super) fn why_it_went_away(&mut self, session: &mut Session) -> Option<Reply> {
        let about = self.why_about.clone()?;
        let installed = (self.parts.apps)();
        let named = match about.is_bare() {
            true => None,
            false => match apps::find(&installed, &about.name()) {
                Found::One(app) => Some(app),
                _ => None,
            },
        };
        let failed = self.parts.journal.last_failure();
        // A program from the terminal says it best itself.
        if named.is_some()
            && failed
                .as_ref()
                .is_some_and(|r| is_run_of(r, named.as_ref()))
        {
            return None;
        }
        let crash = match (&named, about.closed) {
            (Some(app), _) => self.crashes().into_iter().rfind(|c| c.is(app)),
            (None, true) => self.crashes().into_iter().rfind(|c| {
                let newer = failed
                    .as_ref()
                    .is_none_or(|r| c.at.is_some_and(|at| at.timestamp_millis() > r.time_utc_ms));
                let named = about
                    .words
                    .iter()
                    .any(|w| alike(w, &c.short().to_lowercase()));
                named || about.is_bare() && newer
            }),
            (None, false) => None,
        };
        let Some(crash) = crash else {
            // Its name was said, so nothing else may stand in for it.
            let app = named.filter(|_| about.closed)?;
            return Some(Reply::say(format!(
                "I don't know why. I have nothing here about {} closing by itself.",
                app.name
            )));
        };
        let app = named.or_else(|| installed.iter().find(|app| crash.is(app)).cloned());
        let name = app
            .as_ref()
            .map_or_else(|| crash.short().to_string(), |app| app.name.clone());
        let when = crash.at.map_or(String::new(), |at| {
            let beside = said_at::beside(at.timestamp(), said_at::now(), self.counts_to_24);
            match beside.strip_prefix("Yesterday, ") {
                Some(clock) => format!(" yesterday at {clock}"),
                None if beside.contains(',') => format!(" on {beside}"),
                None => format!(" at {beside}"),
            }
        });
        let often = match crash.times {
            0 | 1 => String::new(),
            n => format!(" That's {n} times by now."),
        };
        session.results = vec![Evidence::new("the system's own report", &crash.notes)];
        let reply = Reply::say(format!("{name} crashed{when}. {}{often}", crash.why()))
            .evidence(vec!["the system's own report".to_string()]);
        Some(match app {
            Some(app) => reply.choice("Open it again", format!("open {}", app.name)),
            None => reply,
        })
    }

    /// A fresh failure, and a question that is about it: by its name, or with
    /// nothing named at all.
    pub(super) fn asks_why_that_failed(&self) -> bool {
        let Some(about) = &self.why_about else {
            return false;
        };
        self.parts.journal.last_failure().is_some_and(|record| {
            let age = said_at::now().timestamp_millis() - record.time_utc_ms;
            age < LATELY_MS && about.fits(&record)
        })
    }

    /// The question names something that no failure here is about.
    pub(super) fn why_about_something_else(&self, record: Option<&Record>) -> Option<Reply> {
        let about = self.why_about.as_ref().filter(|about| !about.is_bare())?;
        if record.is_some_and(|record| about.fits(record)) {
            return None;
        }
        Some(
            Reply::say(format!(
                "I don't know. Nothing that went wrong here is about {}, as far as I can see.",
                about.name()
            ))
            .choice("What went wrong last?", "what went wrong"),
        )
    }

    /// Which failure this is, when it isn't fresh any more.
    pub(super) fn which_failure(&self, record: &Record) -> String {
        let age = said_at::now().timestamp_millis() - record.time_utc_ms;
        if age < LATELY_MS {
            return String::new();
        }
        format!(
            "The last thing that failed was \"{}\", {}. ",
            shorten(&record.command, 60),
            self.when_in_a_sentence(record)
        )
    }
}

fn is_run_of(record: &Record, app: Option<&App>) -> bool {
    let ran = lexer::parse(&record.command).ok();
    let name = ran
        .as_ref()
        .and_then(|script| script.commands.first())
        .and_then(lexer::Command::name);
    app.zip(name).is_some_and(|(app, name)| app.program == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_question_is_about() {
        for (text, words) in [
            ("why did the video player crash?", "video player"),
            ("why did it fail", ""),
            ("what went wrong", ""),
            ("why did that command fail", ""),
            ("how come my printer stopped working", "printer"),
            (
                "what happened to the spreadsheet, it just closed",
                "spreadsheet",
            ),
            ("explain why chess keeps crashing on me", "chess"),
            ("why did the copy fail", "copy"),
        ] {
            let found = about(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(found.words.join(" "), words, "{text}");
        }
        for text in [
            "why is the sky blue",
            "close the video player",
            "open firefox",
            "stop the music",
        ] {
            assert_eq!(about(text), None, "{text}");
        }
    }

    #[test]
    fn reads_the_systems_own_reports() {
        let all = read(
            "== /var/crash/_usr_bin_showtime.1000.crash\n\
             Date: Thu Dec 24 07:52:01 2026\n\
             ExecutablePath: /usr/bin/showtime\n\
             Package: showtime 50.0-0ubuntu1\n\
             Signal: 6\n\
             SignalName: SIGABRT\n\
             == /var/crash/_usr_bin_chess.1000.crash\n\
             CrashCounter: 3\n\
             Date: Wed Dec  2 21:10:44 2026\n\
             ExecutablePath: /usr/bin/chess\n\
             Signal: 11\n",
        );
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].short(), all[0].times, all[0].signal),
            ("chess", 3, 11)
        );
        assert_eq!(all[1].at.unwrap().format("%H:%M").to_string(), "07:52");
        assert!(read("").is_empty());
    }
}
