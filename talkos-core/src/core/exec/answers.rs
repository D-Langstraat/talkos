//! Lets the person answer what a running command asks: their password, a yes
//! or a no, or anything else.
//!
//! A command gets a terminal of its own to read from, like it would have in a
//! terminal window. What it prints still goes through pipes, so the output
//! stays plain text. When the command waits at that terminal, there is a
//! [`Question`], and the window or the command line hands over the answer with
//! [`answer`]. The answer goes to the command and nowhere else: not into its
//! output, not into the journal, not into the chat.

use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::packages;
use crate::core::keys::Secret;

/// Something a running command waits for.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Question {
    pub id: u64,
    /// What to ask, in a few words.
    pub text: String,
    /// The answer must not be shown while it is typed.
    pub hidden: bool,
    /// The user's own password, asked by `sudo`.
    pub password: bool,
    /// What the command is for, in a few words.
    #[serde(default)]
    pub what_for: Option<String>,
    /// The answers to press, with what each one types. Empty for free text.
    pub choices: Vec<(String, String)>,
}

struct Asked {
    question: Question,
    answer: Option<Secret>,
    since: Instant,
}

static ASKED: Mutex<Option<Asked>> = Mutex::new(None);
static NUMBER: AtomicU64 = AtomicU64::new(1);
static LOOKED: Mutex<Option<Instant>> = Mutex::new(None);

fn asked() -> std::sync::MutexGuard<'static, Option<Asked>> {
    ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a command waits for right now. Whoever calls this shows it.
pub fn question() -> Option<Question> {
    *LOOKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let asked = asked();
    let open = asked.as_ref().filter(|a| a.answer.is_none())?;
    Some(open.question.clone())
}

/// Hand over the answer to a question. False when nobody waits for it any
/// more, and then it is dropped.
pub fn answer(id: u64, text: &Secret) -> bool {
    match asked().as_mut() {
        Some(asked) if asked.question.id == id && asked.answer.is_none() => {
            asked.answer = Some(text.clone());
            true
        }
        _ => false,
    }
}

/// A question about the command that runs, which the command itself doesn't
/// ask. Nothing when another one is open: that goes first.
pub(super) fn ask_about_it(text: String, choices: Vec<(String, String)>) -> Option<u64> {
    let mut asked = asked();
    if asked.is_some() {
        return None;
    }
    let id = NUMBER.fetch_add(1, Ordering::Relaxed);
    *asked = Some(Asked {
        question: Question {
            id,
            text,
            choices,
            ..Question::default()
        },
        answer: None,
        since: Instant::now(),
    });
    Some(id)
}

/// What they said to [`ask_about_it`]. It's closed after that.
pub(super) fn said_to(id: u64) -> Option<String> {
    let mut asked = asked();
    let one = asked.as_mut().filter(|a| a.question.id == id)?;
    let said = one.answer.take()?;
    *asked = None;
    Some(said.reveal().to_string())
}

pub(super) fn never_mind(id: u64) {
    let mut asked = asked();
    if asked.as_ref().is_some_and(|a| a.question.id == id) {
        *asked = None;
    }
}

/// How long a question has been open that no window shows.
pub fn unseen_for() -> Option<(Question, Duration)> {
    let asked = asked();
    let open = asked.as_ref().filter(|a| a.answer.is_none())?;
    let looked = *LOOKED.lock().unwrap_or_else(|e| e.into_inner());
    let since = looked.map_or(open.since, |looked| looked.max(open.since));
    Some((open.question.clone(), since.elapsed()))
}

/// What a command has printed, line by line, the way a terminal shows it.
#[derive(Debug, Default)]
pub(super) struct Screen {
    /// How far an install is, when this is one.
    pub packages: packages::Progress,
    done: VecDeque<String>,
    /// The line that each source is still writing. They arrive in any order,
    /// so what one says must not end up in the middle of the other's.
    open: [Line; 3],
    /// Which of them wrote last.
    last: usize,
    /// Counts what came in.
    pub changes: u64,
    /// Given as a hidden answer, so it never shows, whatever a program does.
    pub hide: Vec<Secret>,
}

/// Where something came from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum From {
    Output,
    Errors,
    /// What a program shows on the terminal itself, past its output.
    Terminal,
}

#[derive(Debug, Default)]
struct Line {
    text: String,
    /// It starts over with the next letter, as progress bars do.
    over: bool,
    escape: Escape,
    /// Stars that were left out and may still be taken back.
    stars: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Escape {
    #[default]
    None,
    Started,
    /// Until a letter.
    Sequence,
    /// Until a bell or the end of the sequence.
    Title,
}

const LINES_KEPT: usize = 60;
const LONGEST: usize = 600;

impl Screen {
    pub fn feed(&mut self, text: &str, from: From) {
        self.last = from as usize;
        let open = &mut self.open[self.last];
        for c in text.chars() {
            match (open.escape, c) {
                (_, '\u{1b}') => open.escape = Escape::Started,
                (Escape::Started, '[') => open.escape = Escape::Sequence,
                (Escape::Started, ']') => open.escape = Escape::Title,
                (Escape::Started, _) => open.escape = Escape::None,
                (Escape::Sequence, c) => {
                    if ('@'..='~').contains(&c) {
                        open.escape = Escape::None;
                    }
                }
                (Escape::Title, '\u{7}') => open.escape = Escape::None,
                (Escape::Title, _) => {}
                (Escape::None, '\n') => {
                    let line = std::mem::take(open).text;
                    self.packages.read(&line);
                    self.done.push_back(line);
                    if self.done.len() > LINES_KEPT {
                        self.done.pop_front();
                    }
                }
                (Escape::None, '\r') => open.over = true,
                // Takes back a star that never got here.
                (Escape::None, '\u{8}') if open.stars > 0 => open.stars -= 1,
                (Escape::None, '\u{8}') => {
                    open.text.pop();
                }
                // How long a password is, is nobody's business. In output, a
                // star is only a star.
                (Escape::None, '*') if from == From::Terminal => open.stars += 1,
                (Escape::None, c) if c.is_control() && c != '\t' => {}
                (Escape::None, c) => {
                    if std::mem::take(&mut open.over) {
                        open.text.clear();
                    }
                    if open.text.len() < LONGEST {
                        open.text.push(c);
                    }
                }
            }
        }
        self.changes += 1;
    }

    /// Someone answered and pressed Enter. What stood there was asked, and a
    /// program that takes its time now doesn't ask it again. The terminal
    /// shows its own lines like that by itself.
    pub fn enter(&mut self) {
        for from in [From::Output, From::Errors] {
            let line = std::mem::take(&mut self.open[from as usize]).text;
            if !line.trim().is_empty() {
                self.done.push_back(line);
            }
        }
    }

    /// The unfinished lines, the newest last.
    fn unfinished(&self) -> impl Iterator<Item = &Line> {
        let others = self.open.iter().enumerate();
        let others = others.filter(|(i, _)| *i != self.last).map(|(_, l)| l);
        let lines = others.chain(std::iter::once(&self.open[self.last]));
        lines.filter(|line| !line.text.trim().is_empty())
    }

    /// Whether this already stands in what came out, or in the name of the
    /// folder that everything of theirs is in.
    fn has_shown(&self, text: &str) -> bool {
        let home = std::env::var("HOME").unwrap_or_default();
        !text.is_empty()
            && (home.contains(text)
                || self.open.iter().any(|line| line.text.contains(text))
                || self.done.iter().any(|line| line.contains(text)))
    }

    /// The newest line with something in it.
    pub fn newest(&self) -> String {
        let done = self.done.iter().rev().map(|line| line.trim());
        let line = self
            .unfinished()
            .last()
            .map(|line| line.text.trim())
            .or_else(|| done.into_iter().find(|line| !line.is_empty()));
        self.without_secrets(line.unwrap_or_default())
    }

    /// The last lines, for the window.
    pub fn last(&self, count: usize) -> String {
        let done = self.done.iter().map(String::as_str);
        let open = self.unfinished().map(|line| line.text.as_str());
        let mut lines: Vec<&str> = done.chain(open).collect();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let from = lines.len().saturating_sub(count);
        self.without_secrets(&lines[from..].join("\n"))
    }

    /// What stands on the line that isn't finished yet.
    pub fn open_line(&self) -> &str {
        let line = self.unfinished().filter(|line| !line.over).last();
        line.map_or("", |line| line.text.trim())
    }

    pub fn without_secrets(&self, text: &str) -> String {
        without(text, &self.hide)
    }
}

/// Text without any of these in it.
pub(super) fn without(text: &str, secrets: &[Secret]) -> String {
    let mut text = text.to_string();
    for secret in secrets.iter().map(Secret::reveal) {
        // One or two letters are in every text, and no password.
        if secret.len() > 2 && text.contains(secret) {
            text = text.replace(secret, "••••••");
        }
    }
    text
}

/// Whether a line that a program stopped at looks like a question.
fn is_a_question(line: &str) -> bool {
    let line = line.trim_end();
    choices_in(line).is_some() || line.ends_with('?')
}

/// Lines that end like this often wait for something, but not always.
fn may_be_a_question(line: &str) -> bool {
    let line = line.trim_end();
    line.ends_with([':', '>', ']', ')']) && line.chars().any(char::is_alphabetic)
}

fn asks_for_a_secret(line: &str) -> bool {
    let low = line.to_lowercase();
    ["password", "passphrase", "passcode", "pin code", "pin:"]
        .iter()
        .any(|word| low.contains(word))
        && !low.ends_with('?')
        && choices_in(&low).is_none()
}

/// `[Y/n]`, `(yes/no)` and the like.
fn choices_in(line: &str) -> Option<Vec<(String, String)>> {
    let tail: String = {
        let letters: Vec<char> = line.chars().collect();
        let from = letters.len().saturating_sub(60);
        letters[from..].iter().collect::<String>().to_lowercase()
    };
    let (yes, no) = if tail.contains("yes/no") || tail.contains("yes or no") {
        ("yes", "no")
    } else if tail.contains("y/n") || tail.contains("y|n") || tail.contains("(y or n)") {
        ("y", "n")
    } else {
        return None;
    };
    Some(vec![
        (t!("reply.yes").to_string(), yes.to_string()),
        (t!("reply.no").to_string(), no.to_string()),
    ])
}

const LONGEST_QUESTION: usize = 240;

/// A long line with its middle left out.
fn both_ends(line: &str, most: usize) -> String {
    let letters: Vec<char> = line.chars().collect();
    if letters.len() <= most {
        return line.to_string();
    }
    let first: String = letters[..most / 4].iter().collect();
    let last: String = letters[letters.len() - most * 3 / 4..].iter().collect();
    [first.trim_end(), " … ", last.trim_start()].concat()
}

/// Turns the prompt of a program into a question from Paco.
fn in_words(line: &str, hidden: bool, again: bool) -> Question {
    let line = line.trim();
    let low = line.to_lowercase();
    let password = hidden && low.starts_with("[sudo") && low.contains("password");
    let text = if password && again {
        t!("answers.that_wasnt_it_try_your_password").to_string()
    } else if password {
        t!("answers.your_password").to_string()
    } else if line.is_empty() && hidden {
        t!("answers.it_wants_something_secret_but_doesnt").to_string()
    } else if line.is_empty() {
        t!("answers.it_waits_for_you_to_type").to_string()
    } else {
        // What the yes is for stands at the end of it.
        both_ends(line, LONGEST_QUESTION)
    };
    Question {
        id: NUMBER.fetch_add(1, Ordering::Relaxed),
        what_for: None,
        text,
        hidden,
        password,
        choices: match hidden {
            true => Vec::new(),
            false => choices_in(line).unwrap_or_default(),
        },
    }
}

#[cfg(unix)]
pub(super) use terminal::{Conversation, Terminal};

#[cfg(unix)]
mod terminal {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    /// The terminal a command reads from. Dropping it hangs up.
    pub(in crate::core::exec) struct Terminal {
        ours: File,
        /// Its name, like /dev/pts/4.
        name: String,
    }

    impl Terminal {
        /// Ours, and the end that the command gets.
        pub fn open() -> std::io::Result<(Self, OwnedFd)> {
            let failed = std::io::Error::last_os_error;
            // SAFETY: plain system calls, each checked, on a descriptor that
            // is owned by `ours` as soon as it exists.
            unsafe {
                let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
                if fd < 0 {
                    return Err(failed());
                }
                let ours = File::from_raw_fd(fd);
                if libc::grantpt(fd) != 0 || libc::unlockpt(fd) != 0 {
                    return Err(failed());
                }
                let mut name = [0 as libc::c_char; 128];
                if libc::ptsname_r(fd, name.as_mut_ptr(), name.len()) != 0 {
                    return Err(failed());
                }
                let size = libc::winsize {
                    ws_row: 40,
                    ws_col: 100,
                    ws_xpixel: 0,
                    ws_ypixel: 0,
                };
                libc::ioctl(fd, libc::TIOCSWINSZ, &size);
                let theirs = libc::open(
                    name.as_ptr(),
                    libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
                );
                if theirs < 0 {
                    return Err(failed());
                }
                let name = std::ffi::CStr::from_ptr(name.as_ptr());
                let name = name.to_string_lossy().into_owned();
                Ok((Self { ours, name }, OwnedFd::from_raw_fd(theirs)))
            }
        }

        /// To read what programs write to the terminal itself.
        pub fn reader(&self) -> std::io::Result<File> {
            self.ours.try_clone()
        }

        pub fn type_in(&self, text: &str) {
            let mut ours = &self.ours;
            let _ = ours.write_all(text.as_bytes());
        }

        /// Ctrl+C. It reaches programs that run as the administrator too.
        pub fn interrupt(&self) {
            self.type_in("\u{3}");
        }

        /// Whether something typed in hasn't been read by a program yet.
        fn holds_an_answer(&self) -> bool {
            let theirs = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&self.name);
            let Ok(theirs) = theirs else { return false };
            let mut count: libc::c_int = 0;
            // SAFETY: fills a number that lives on this stack.
            let done = unsafe { libc::ioctl(theirs.as_raw_fd(), libc::FIONREAD, &mut count) };
            done == 0 && count > 0
        }

        /// A program that reads a password turns the echo off. `sudo` does
        /// that too while a command runs, and then passes every key on.
        fn mode(&self) -> Mode {
            // SAFETY: fills a struct that lives on this stack.
            let flags = unsafe {
                let mut now: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(self.ours.as_raw_fd(), &mut now) != 0 {
                    return Mode::Usual;
                }
                now.c_lflag
            };
            if flags & libc::ECHO != 0 {
                Mode::Usual
            } else if flags & libc::ISIG != 0 {
                Mode::Hidden
            } else {
                Mode::PassedOn
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Mode {
        Usual,
        Hidden,
        PassedOn,
    }

    /// Watches one command for questions, and brings it the answers.
    pub(in crate::core::exec) struct Conversation {
        /// What came in when it was looked at last, and since when.
        seen: u64,
        quiet_since: Instant,
        /// The question that is open, and what had come in by then.
        open: Option<(u64, u64)>,
        /// What had come in when the last answer was given.
        answered: Option<(u64, Instant)>,
        looked_closely: Instant,
        waits: bool,
        /// How often `sudo` asked.
        passwords: usize,
        pub given: Vec<Secret>,
    }

    impl Conversation {
        pub fn new() -> Self {
            let now = Instant::now();
            Self {
                seen: 0,
                quiet_since: now,
                open: None,
                answered: None,
                looked_closely: now,
                waits: false,
                passwords: 0,
                given: Vec::new(),
            }
        }

        /// Called every few milliseconds while the command runs.
        pub fn go_on(&mut self, terminal: &Terminal, screen: &Mutex<Screen>, command: u32) {
            let (changes, line) = {
                let screen = screen.lock().unwrap_or_else(|e| e.into_inner());
                (screen.changes, screen.open_line().to_string())
            };
            if changes != self.seen {
                self.seen = changes;
                self.quiet_since = Instant::now();
                self.waits = false;
            }
            let mode = terminal.mode();
            if let Some((id, at)) = self.open {
                let answer = {
                    let mut asked = asked();
                    // Taken away with its answer, or it would stand there
                    // open once more.
                    let done = asked.take_if(|a| a.question.id == id && a.answer.is_some());
                    done.and_then(|a| Some((a.question.hidden, a.answer?)))
                };
                if let Some((hidden, answer)) = answer {
                    // A box that closed in the meantime would show it.
                    if !hidden || mode != Mode::Usual {
                        if hidden {
                            let mut screen = screen.lock().unwrap_or_else(|e| e.into_inner());
                            // A word that stood there before it was typed says
                            // nothing. Taking it out would.
                            if !screen.has_shown(answer.reveal()) {
                                self.given.push(answer.clone());
                                screen.hide.push(answer.clone());
                            }
                        }
                        terminal.type_in(answer.reveal());
                        terminal.type_in("\n");
                        let mut screen = screen.lock().unwrap_or_else(|e| e.into_inner());
                        screen.enter();
                    }
                    self.close();
                    self.answered = Some((changes, Instant::now()));
                } else if changes != at {
                    // It went on by itself.
                    self.close();
                }
                return;
            }
            if self
                .answered
                .is_some_and(|(at, when)| at == changes && when.elapsed() < Duration::from_secs(3))
            {
                return;
            }
            // On a busy computer the last answer may still wait to be read.
            if self.answered.is_some() && terminal.holds_an_answer() {
                self.quiet_since = Instant::now();
                return;
            }
            // It was read, and nothing new came since. What would ask again
            // says so. This one is only slow to go on.
            let same = self.answered.is_some_and(|(at, _)| at == changes);
            if same && self.quiet_since.elapsed() < Duration::from_secs(2) {
                return;
            }
            let quiet = self.quiet_since.elapsed();
            if quiet < Duration::from_millis(200) {
                return;
            }
            let hidden = mode == Mode::Hidden || asks_for_a_secret(&line);
            let long = |ms| quiet >= Duration::from_millis(ms);
            let waits = match mode {
                Mode::Hidden => true,
                _ if hidden || is_a_question(&line) => long(400),
                _ if long(700) => {
                    // Looking at every process is too much for every round.
                    if self.looked_closely.elapsed() > Duration::from_millis(500) {
                        self.looked_closely = Instant::now();
                        self.waits = match waits_at(command, &terminal.name) {
                            Waits::Yes => true,
                            Waits::No => false,
                            Waits::CantTell => may_be_a_question(&line) && long(1500),
                        };
                    }
                    self.waits
                }
                _ => false,
            };
            // It waits, but what it asks may still be on its way here.
            // On a busy computer that takes a while, also for a password.
            let waits = waits && (!line.is_empty() || long(2500));
            // One question at a time. Another command's goes first.
            if !waits || asked().is_some() {
                return;
            }
            let mut question = in_words(&line, hidden, self.passwords > 0);
            let comes_from = match question.password {
                true => is_from_sudo(command),
                false => Ok(()),
            };
            if let Err(who) = comes_from {
                question.password = false;
                question.text = t!("answers.only_looks_like_sudo", who = who);
            }
            question.what_for = crate::core::exec::one_job::is_for();
            if question.password {
                self.passwords += 1;
            }
            self.open = Some((question.id, changes));
            *asked() = Some(Asked {
                question,
                answer: None,
                since: Instant::now(),
            });
        }

        /// Whether `sudo` waits for the password right now.
        pub fn is_at_the_password(&self) -> bool {
            let asked = asked();
            let ours = asked
                .as_ref()
                .filter(|a| Some(a.question.id) == self.open.map(|o| o.0));
            ours.is_some_and(|a| a.question.password)
        }

        /// Nothing is asked any more.
        pub fn close(&mut self) {
            if let Some((id, _)) = self.open.take() {
                let mut asked = asked();
                if asked.as_ref().is_some_and(|a| a.question.id == id) {
                    *asked = None;
                }
            }
        }
    }

    impl Drop for Conversation {
        fn drop(&mut self) {
            self.close();
        }
    }

    enum Waits {
        Yes,
        No,
        /// It runs as someone else, so it can't be looked at.
        CantTell,
    }

    /// Any program can write "[sudo] password". Only the real one works as the
    /// administrator while it asks. Otherwise the name of who asks.
    fn is_from_sudo(command: u32) -> Result<(), String> {
        let mut last = t!("answers.something").to_string();
        for process in family(command) {
            let folder = Path::new("/proc").join(process.to_string());
            let Ok(status) = std::fs::read_to_string(folder.join("status")) else {
                continue;
            };
            let of = |name: &str| {
                let line = status.lines().find_map(|line| line.strip_prefix(name));
                line.unwrap_or_default().split_whitespace()
            };
            let name = of("Name:").next().unwrap_or_default().to_string();
            // The pretend one of the tests is a plain script.
            let is_administrator = of("Uid:").nth(1) == Some("0") || cfg!(test);
            if is_administrator && ["sudo", "sudo-rs"].contains(&name.as_str()) {
                return Ok(());
            }
            if !name.is_empty() {
                last = name;
            }
        }
        Err(last)
    }

    /// Whether a program under this command is reading from its terminal.
    fn waits_at(command: u32, terminal: &str) -> Waits {
        let mut answer = Waits::No;
        for process in family(command) {
            let folder = Path::new("/proc").join(process.to_string());
            let Ok(call) = std::fs::read_to_string(folder.join("syscall")) else {
                answer = Waits::CantTell;
                continue;
            };
            let mut words = call.split_whitespace();
            let number = words.next().and_then(|n| n.parse::<i64>().ok());
            let from = words
                .next()
                .and_then(|fd| i64::from_str_radix(fd.trim_start_matches("0x"), 16).ok());
            if number != Some(libc::SYS_read) {
                continue;
            }
            let file =
                from.and_then(|fd| std::fs::read_link(folder.join("fd").join(fd.to_string())).ok());
            if file.is_some_and(|f| f == Path::new(terminal) || f == Path::new("/dev/tty")) {
                return Waits::Yes;
            }
        }
        answer
    }

    /// A process and everything it started, as far as it can be followed.
    pub(in crate::core::exec) fn family(of: u32) -> Vec<u32> {
        let parents = parents();
        let mut all = vec![of];
        let mut next = 0;
        while next < all.len() {
            let parent = all[next];
            all.extend(
                parents
                    .iter()
                    .filter(|(child, p)| *p == parent && !all.contains(child))
                    .map(|(child, _)| *child)
                    .collect::<Vec<_>>(),
            );
            next += 1;
        }
        all
    }

    fn parents() -> Vec<(u32, u32)> {
        let Ok(all) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        all.flatten()
            .filter_map(|entry| {
                let id: u32 = entry.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                // The name in brackets may hold anything, so count from its end.
                let rest = stat.rsplit_once(')')?.1;
                let parent = rest.split_whitespace().nth(1)?.parse().ok()?;
                Some((id, parent))
            })
            .collect()
    }

    /// Whether packages are being changed right now. Cutting that off leaves
    /// a computer with half of one.
    pub(in crate::core::exec) fn is_changing_packages(command: u32) -> bool {
        family(command).iter().any(|process| {
            std::fs::read_to_string(format!("/proc/{process}/comm"))
                .is_ok_and(|name| name.trim() == "dpkg")
        })
    }
}

#[cfg(unix)]
pub(super) use terminal::is_changing_packages;

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(parts: &[&str]) -> Screen {
        let mut screen = Screen::default();
        for part in parts {
            screen.feed(part, From::Output);
        }
        screen
    }

    #[test]
    fn a_screen_shows_what_a_terminal_would() {
        let screen = shown(&["one\ntwo\r\n", " 10%\r 20%", "\r 30%"]);
        assert_eq!(screen.newest(), "30%");
        assert_eq!(screen.last(10), "one\ntwo\n 30%");
        assert_eq!(screen.last(2), "two\n 30%");
        let screen = shown(&["\u{1b}[1;3", "2mok\u{1b}[0m \u{1b}]0;title\u{7}then\n"]);
        assert_eq!(screen.newest(), "ok then");
        assert_eq!(screen.open_line(), "");
    }

    #[test]
    fn questions_look_like_questions() {
        for line in [
            "Do you want to continue? [Y/n]",
            "Continue? [y/N] ",
            "Are you sure you want to continue connecting (yes/no/[fingerprint])?",
            "rm: remove regular file 'x'?",
        ] {
            assert!(is_a_question(line), "{line}");
        }
        for line in ["Reading package lists...", "42%", "Unpacking (1.2)", ""] {
            assert!(!is_a_question(line), "{line}");
        }
    }

    #[test]
    fn a_long_question_keeps_its_end() {
        let line = [
            "Going through ",
            &"a/b/".repeat(200),
            " and DELETING ALL OF IT? [y/N]",
        ]
        .concat();
        let text = in_words(&line, false, false).text;
        assert!(text.starts_with("Going through") && text.ends_with("DELETING ALL OF IT? [y/N]"));
        assert!(text.chars().count() < 260, "{text}");
    }

    #[test]
    fn a_question_is_put_in_words() {
        for prompt in ["[sudo] password for sam:", "[sudo: authenticate] Password:"] {
            let first = in_words(prompt, true, false);
            assert!(first.password && first.hidden);
            assert_eq!(first.text, "Your password");
            assert!(in_words(prompt, true, true).text.contains("again"));
        }
        let apt = in_words("Continue? [Y/n]", false, false);
        assert_eq!(apt.choices[0], ("Yes".into(), "y".into()));
        assert_eq!(apt.choices[1], ("No".into(), "n".into()));
        let ssh = in_words("continue connecting (yes/no/[fingerprint])?", false, false);
        assert_eq!(ssh.choices[0].1, "yes");
        assert!(in_words("Your name:", false, false).choices.is_empty());
        assert!(asks_for_a_secret("Enter passphrase for key '/home/x':"));
        assert!(!asks_for_a_secret("Reset the password? [y/N]"));
    }

    #[test]
    fn an_answer_nobody_waits_for_is_dropped() {
        assert!(!answer(u64::MAX, &Secret::new("x")));
    }

    #[test]
    fn a_secret_never_shows() {
        let mut screen = shown(&["it was hunter2 all along\n"]);
        screen.hide.push(Secret::new("hunter2"));
        assert_eq!(screen.newest(), "it was •••••• all along");
        let mut screen = Screen::default();
        screen.feed("Password: *******", From::Terminal);
        assert_eq!(screen.newest(), "Password:");
        // The new sudo takes its stars back at the end, one by one.
        screen.feed(
            "\u{8} \u{8}\u{8} \u{8}\u{8} \u{8}\u{8} \u{8}\u{8} \u{8}\u{8} \u{8}\u{8} \u{8}\n",
            From::Terminal,
        );
        assert_eq!(screen.newest(), "Password:");
        // A question on one pipe, and a line that arrives late on the other.
        let mut screen = Screen::default();
        screen.feed("Go on? [y/N] ", From::Errors);
        screen.feed("'a' -> 'b'\n", From::Output);
        assert_eq!(screen.open_line(), "Go on? [y/N]");
        assert_eq!(screen.last(5), "'a' -> 'b'\nGo on? [y/N] ");
        // Who uses their own name as a password shouldn't have it pointed out.
        let screen = shown(&["/home/robin/a -> /tmp/a\n"]);
        assert!(screen.has_shown("robin") && !screen.has_shown("hunter2"));
    }
}
