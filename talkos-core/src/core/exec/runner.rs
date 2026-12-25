//! Runs one Bash command line and reports exactly what happened.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(unix)]
use super::answers::{is_changing_packages, Conversation, Terminal};
use super::answers::{From, Screen};
use super::floor;
use super::packages::without_noise;

/// Output beyond this is dropped, so a runaway command cannot fill memory.
const OUTPUT_LIMIT: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// `None` when the command was killed or never started.
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub duration_ms: u64,
    /// The user stopped it.
    pub stopped: bool,
    /// It was stopped while `sudo` waited for the password.
    pub waited_for_password: bool,
    /// What Bash started, in order, when it was asked to keep track.
    pub trace: Vec<String>,
}

impl Outcome {
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Runs commands. The assistant only knows this trait, so tests exercise
/// shutdowns and deletions without any of them happening.
pub trait Runner: Send + Sync {
    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome;

    /// The same, for what the user asked for. It may ask them something, and
    /// [`answers`](super::answers) brings it what they say.
    fn run_for_someone(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        self.run(command, cwd, timeout)
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

/// Stop what is running for the user, from any thread. It stays stopped until
/// [`carry_on`], so the next step of a job doesn't start either.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

pub fn stopping() -> bool {
    if QUIETLY.get() {
        return SOMEONE_CAME.load(Ordering::Relaxed);
    }
    !ON_MY_OWN.get() && STOP.load(Ordering::Relaxed)
}

static SOMEONE_CAME: AtomicBool = AtomicBool::new(false);

/// Work for a moment when nobody waits. It ends as soon as somebody does.
pub fn quietly<T>(work: impl FnOnce() -> T) -> T {
    SOMEONE_CAME.store(false, Ordering::Relaxed);
    QUIETLY.set(true);
    let done = work();
    QUIETLY.set(false);
    done
}

/// This is quiet work, and somebody came.
pub fn gives_way() -> bool {
    QUIETLY.get() && SOMEONE_CAME.load(Ordering::Relaxed)
}

/// Somebody is here, so quiet work gives way.
pub fn someone_came() {
    SOMEONE_CAME.store(true, Ordering::Relaxed);
}

thread_local! {
    static ON_MY_OWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static QUIETLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static UNSHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static OVER_THE_FLOOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This thread works in the background, so stopping what the user is waiting
/// for leaves it alone.
pub fn on_my_own() {
    ON_MY_OWN.set(true);
}

/// They typed a command that takes a folder away which everything needs, and
/// said yes to that. Nothing else gets past [`floor`].
pub(super) fn over_the_floor<T>(yes: bool, run: impl FnOnce() -> T) -> T {
    let before = OVER_THE_FLOOR.replace(yes);
    let outcome = run();
    OVER_THE_FLOOR.set(before);
    outcome
}

/// Looks something up without showing it to whoever waits. Esc still ends it.
pub fn without_showing<T>(look: impl FnOnce() -> T) -> T {
    let before = UNSHOWN.replace(true);
    let found = look();
    UNSHOWN.set(before);
    found
}

/// A new request begins. Returns whether the last one was stopped.
pub fn carry_on() -> bool {
    STOP.swap(false, Ordering::Relaxed)
}

/// What the command that the user waits for is printing right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    /// The command itself.
    pub command: String,
    /// Its last line.
    pub line: String,
    /// Its last lines, as they came in.
    pub output: String,
    /// From 0 to 1, when the last line has a percentage in it.
    pub share: Option<f32>,
}

struct Running {
    since: Instant,
    command: String,
    screen: Arc<Mutex<Screen>>,
}

static LIVE: Mutex<Option<Running>> = Mutex::new(None);
/// Of the output, this many lines are shown while a command runs.
const LINES_LIVE: usize = 8;

/// `None` when nothing runs, or only since a moment ago.
pub fn live() -> Option<Live> {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let running = live
        .as_ref()
        .filter(|running| running.since.elapsed() > Duration::from_millis(600))?;
    let screen = running.screen.lock().unwrap_or_else(|e| e.into_inner());
    let line = screen.newest();
    let packages = &screen.packages;
    Some(Live {
        command: running.command.clone(),
        share: packages.share().or_else(|| percentage(&line)),
        line: packages
            .in_words()
            .unwrap_or_else(|| line.chars().take(120).collect()),
        output: without_noise(&screen.last(LINES_LIVE)),
    })
}

/// Whether a command runs that the user started.
pub fn is_running() -> bool {
    LIVE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

fn set_live(live: Option<Running>) {
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = live;
}

/// The last "42%" or "42.5 %" in a line.
fn percentage(line: &str) -> Option<f32> {
    let before = line[..line.rfind('%')?].trim_end();
    let start = before
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
    let number: f32 = before[start..].parse().ok()?;
    (0.0..=100.0).contains(&number).then_some(number / 100.0)
}

/// The real thing.
#[derive(Debug, Default, Clone, Copy)]
pub struct BashRunner;

impl Runner for BashRunner {
    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        run(command, cwd, timeout, None)
    }

    #[cfg(unix)]
    fn run_for_someone(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        match Terminal::open() {
            Ok((terminal, theirs)) => run(command, cwd, timeout, Some((terminal, theirs))),
            Err(e) => {
                log::warn!("no terminal for a command: {e}");
                self.run(command, cwd, timeout)
            }
        }
    }
}

#[cfg(unix)]
type Ends = (Terminal, std::os::fd::OwnedFd);
#[cfg(not(unix))]
type Ends = std::convert::Infallible;

/// Bash writes down here what it starts.
const TRACE: i32 = 9;
/// How long a program has to end by itself after Ctrl+C.
const TO_END: Duration = Duration::from_secs(2);
/// How long a question may stay open that no window shows.
const UNSEEN: Duration = Duration::from_secs(15 * 60);

#[cfg_attr(not(unix), allow(unused_variables))]
fn run(command: &str, cwd: &Path, timeout: Duration, ends: Option<Ends>) -> Outcome {
    if !OVER_THE_FLOOR.get() {
        if let Some(fallen) = floor::under(command, cwd, &crate::core::paths::home_dir()) {
            log::warn!("refused: it takes {} away", fallen.path.display());
            return floor::refused(&fallen);
        }
    }
    let started = Instant::now();
    let mut bash = Command::new("bash");
    bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c"])
        .current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    let (terminal, trace) = {
        use std::os::fd::AsRawFd;
        use std::os::unix::process::CommandExt;
        match ends {
            // Nobody is there to answer a prompt: fail instead of hanging. Its
            // own process group, so a timeout reaches the whole pipeline.
            None => {
                bash.arg(command).stdin(Stdio::null()).process_group(0);
                (None, None)
            }
            Some((terminal, theirs)) => {
                let trace = std::io::pipe().ok();
                let writes = trace.as_ref().map(|(_, writes)| writes.as_raw_fd());
                match writes {
                    // On the same line, so an error still names line 1.
                    Some(_) => bash.arg(format!("BASH_XTRACEFD={TRACE}; set -x; {command}")),
                    None => bash.arg(command),
                };
                // The output isn't a terminal, and nothing should act as if
                // it could draw on one.
                bash.stdin(Stdio::from(theirs)).env("TERM", "dumb");
                // SAFETY: only system calls that are allowed between fork and
                // exec, on descriptors that are open at that point.
                unsafe {
                    bash.pre_exec(move || {
                        // A session of its own, with this as its terminal, so
                        // Ctrl+C reaches all of it.
                        if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        // What it leaves running goes on after it.
                        libc::signal(libc::SIGHUP, libc::SIG_IGN);
                        // When it is that number already, dup2 does nothing and
                        // it would close at the start of Bash.
                        let kept = match writes {
                            Some(TRACE) => libc::fcntl(TRACE, libc::F_SETFD, 0),
                            Some(fd) => libc::dup2(fd, TRACE),
                            None => 0,
                        };
                        if kept < 0 {
                            return Err(std::io::Error::last_os_error());
                        }
                        Ok(())
                    });
                }
                (Some(terminal), trace)
            }
        }
    };
    #[cfg(not(unix))]
    bash.arg(command).stdin(Stdio::null());

    let mut child = match bash.spawn() {
        Ok(child) => child,
        Err(e) => {
            return Outcome {
                stderr: format!("could not start bash: {e}"),
                ..Outcome::default()
            }
        }
    };
    // Holds the other end of the terminal until now.
    drop(bash);
    let screen = Arc::new(Mutex::new(Screen::default()));
    let watched = !ON_MY_OWN.get() && !UNSHOWN.get();
    if watched {
        set_live(Some(Running {
            since: started,
            command: command.to_string(),
            screen: Arc::clone(&screen),
        }));
    }
    let shown = |from| {
        Some(Shown {
            screen: Arc::clone(&screen),
            from,
        })
    };
    let stdout = collect(child.stdout.take(), shown(From::Output));
    let stderr = collect(child.stderr.take(), shown(From::Errors));
    #[cfg(unix)]
    let trace = trace.map(|(reads, writes)| {
        drop(writes);
        collect(Some(reads), None)
    });
    #[cfg(unix)]
    if let Some(reader) = terminal.as_ref().and_then(|t| t.reader().ok()) {
        // Only for the window. Programs show here what belongs on no paper.
        drop(collect_all(reader, shown(From::Terminal)));
    }
    #[cfg(unix)]
    let mut talk = Conversation::new();

    let deadline = started + timeout;
    let mut pause = Duration::from_millis(2);
    let mut interrupted: Option<Instant> = None;
    let mut stopped = false;
    let mut waited_for_password = false;
    let (exit_code, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // sudo itself gives up when nobody answers.
                #[cfg(unix)]
                if !status.success() {
                    waited_for_password |= talk.is_at_the_password();
                }
                break (status.code(), false);
            }
            Ok(None) => {}
            Err(_) => break (None, false),
        }
        let late = Instant::now() >= deadline;
        #[cfg(unix)]
        if let Some(terminal) = &terminal {
            talk.go_on(terminal, &screen, child.id());
            stopped |= stopping() || super::answers::unseen_for().is_some_and(|(_, t)| t > UNSEEN);
            if stopped || late {
                waited_for_password |= talk.is_at_the_password();
                talk.close();
                match interrupted {
                    // The way a terminal does it. It also reaches what runs
                    // as the administrator.
                    None => {
                        terminal.interrupt();
                        interrupted = Some(Instant::now());
                    }
                    Some(at) if at.elapsed() < TO_END => {}
                    // Half a package is worse than waiting a little longer.
                    Some(_) if is_changing_packages(child.id()) => {}
                    Some(_) => {
                        kill_group(&mut child);
                        let _ = child.wait();
                        break (None, late);
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
        }
        if late || stopping() {
            stopped = !late;
            kill_group(&mut child);
            let _ = child.wait();
            break (None, late);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    };
    let _ = interrupted;

    if watched {
        set_live(None);
    }

    // Something the command left in the background may hold the pipes
    // open. Take what has arrived instead of waiting for it.
    let grace = Duration::from_millis(300);
    let (mut stdout, mut stderr) = (finish(stdout, grace), finish(stderr, grace));
    let mut steps = Vec::new();
    #[cfg(unix)]
    {
        if let Some(trace) = trace {
            steps = read_trace(&finish(trace, Duration::from_millis(50)));
        }
        if !talk.given.is_empty() {
            for text in [&mut stdout, &mut stderr].into_iter().chain(&mut steps) {
                *text = super::answers::without(text, &talk.given);
            }
        }
    }
    Outcome {
        exit_code,
        stdout,
        stderr,
        timed_out,
        duration_ms: started.elapsed().as_millis() as u64,
        stopped: stopped && !timed_out,
        waited_for_password,
        trace: steps,
    }
}

/// "+ cp -v a b" for each command, and more plus signs inside a substitution.
fn read_trace(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix("+ "))
        .take(200)
        .map(|line| line.chars().take(200).collect())
        .collect()
}

#[cfg(unix)]
fn kill_group(child: &mut std::process::Child) {
    // SAFETY: plain system call. The child was started as the leader of its
    // own group and has not been waited for, so the id still belongs to it.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill_group(child: &mut std::process::Child) {
    let _ = child.kill();
}

/// Where output shows while it comes in.
struct Shown {
    screen: Arc<Mutex<Screen>>,
    from: From,
}

fn collect<R: Read + Send + 'static>(
    pipe: Option<R>,
    shown: Option<Shown>,
) -> mpsc::Receiver<Vec<u8>> {
    match pipe {
        Some(pipe) => collect_all(pipe, shown),
        None => mpsc::channel().1,
    }
}

fn collect_all<R: Read + Send + 'static>(
    mut pipe: R,
    shown: Option<Shown>,
) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 8192];
        let mut kept = 0;
        // The first bytes of a letter whose rest is still to come.
        let mut half: Vec<u8> = Vec::new();
        let mut wanted = true;
        while let Ok(n) = pipe.read(&mut buffer) {
            if n == 0 {
                break;
            }
            if let Some(shown) = &shown {
                half.extend_from_slice(&buffer[..n]);
                let whole = match std::str::from_utf8(&half) {
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    _ => half.len(),
                };
                let rest = half.split_off(whole);
                let text = String::from_utf8_lossy(&half);
                let mut screen = shown.screen.lock().unwrap_or_else(|e| e.into_inner());
                screen.feed(&text, shown.from);
                drop(screen);
                half = rest;
            }
            // Keep draining past the limit so the command is not blocked.
            let take = n.min(OUTPUT_LIMIT - kept);
            kept += take;
            if wanted && take > 0 {
                wanted = tx.send(buffer[..take].to_vec()).is_ok();
            }
            if !wanted && shown.is_none() {
                break;
            }
        }
    });
    rx
}

fn finish(rx: mpsc::Receiver<Vec<u8>>, grace: Duration) -> String {
    let deadline = Instant::now() + grace;
    let mut bytes = Vec::new();
    while let Ok(part) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        bytes.extend(part);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Records commands instead of running them, for dry runs and tests.
#[derive(Default)]
pub struct DryRunner {
    ran: Mutex<Vec<(String, PathBuf)>>,
    replies: Mutex<Vec<(String, Outcome)>>,
}

impl DryRunner {
    /// Answer commands containing `needle` with `outcome`.
    pub fn reply(self, needle: &str, outcome: Outcome) -> Self {
        self.replies
            .lock()
            .unwrap()
            .push((needle.to_string(), outcome));
        self
    }

    pub fn commands(&self) -> Vec<String> {
        let ran = self.ran.lock().unwrap();
        ran.iter().map(|(command, _)| command.clone()).collect()
    }
}

impl Runner for DryRunner {
    fn run(&self, command: &str, cwd: &Path, _timeout: Duration) -> Outcome {
        self.ran
            .lock()
            .unwrap()
            .push((command.to_string(), cwd.to_path_buf()));
        let replies = self.replies.lock().unwrap();
        replies
            .iter()
            .find(|(needle, _)| command.contains(needle.as_str()))
            .map(|(_, outcome)| outcome.clone())
            .unwrap_or(Outcome {
                exit_code: Some(0),
                ..Outcome::default()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str, timeout_ms: u64) -> Outcome {
        BashRunner.run(command, Path::new("/"), Duration::from_millis(timeout_ms))
    }

    #[test]
    fn reads_how_far_a_program_is() {
        assert_eq!(percentage("######    42.5%"), Some(0.425));
        assert_eq!(
            percentage("pulling 81fb60c7daa8:  7% ▕█   ▏ 230 MB"),
            Some(0.07)
        );
        assert_eq!(percentage("é100%"), Some(1.0));
        assert_eq!(percentage("sure, 250%"), None);
        assert_eq!(percentage("no number %"), None);
    }

    #[test]
    fn reports_output_and_exit_code() {
        let out = run("echo hi; echo oops >&2; exit 3", 5_000);
        assert_eq!(out.stdout, "hi\n");
        assert_eq!(out.stderr, "oops\n");
        assert_eq!(out.exit_code, Some(3));
        assert!(!out.success());
    }

    #[test]
    fn a_failure_inside_a_pipeline_counts() {
        assert!(!run("false | cat", 5_000).success());
    }

    #[test]
    fn input_is_closed_so_prompts_cannot_hang() {
        let out = run("read -r answer || echo none", 5_000);
        assert_eq!(out.stdout, "none\n");
    }

    #[test]
    fn a_timeout_kills_the_whole_pipeline() {
        let out = run("sleep 30 | sleep 30", 150);
        assert!(out.timed_out);
        assert_eq!(out.exit_code, None);
        assert!(out.duration_ms < 5_000);
    }

    #[test]
    fn a_background_process_does_not_hold_up_the_answer() {
        let out = run("sleep 5 & echo started", 4_000);
        assert_eq!(out.stdout, "started\n");
        assert!(out.duration_ms < 3_000);
    }

    #[test]
    fn output_is_capped() {
        let out = run("head -c 2000000 /dev/zero | tr '\\0' x", 10_000);
        assert!(out.success());
        assert_eq!(out.stdout.len(), OUTPUT_LIMIT);
    }

    /// The window shows one question at a time, and so do these tests.
    #[cfg(unix)]
    static ONE: Mutex<()> = Mutex::new(());

    /// Runs a command and gives these answers, in this order. Returns the
    /// questions too.
    #[cfg(unix)]
    fn asks(command: &str, given: &[&str]) -> (Outcome, Vec<super::super::answers::Question>) {
        use super::super::answers::{answer, question};
        use crate::core::keys::Secret;
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let command = command.to_string();
        let work = std::thread::spawn(move || {
            on_my_own();
            BashRunner.run_for_someone(&command, Path::new("/tmp"), Duration::from_secs(20))
        });
        let mut asked = Vec::new();
        let mut given = given.iter();
        while !work.is_finished() {
            if let Some(q) = question() {
                let id = q.id;
                asked.push(q);
                assert!(answer(
                    id,
                    &Secret::new(*given.next().expect("one more question"))
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (work.join().unwrap(), asked)
    }

    #[cfg(unix)]
    #[test]
    fn a_yes_or_no_gets_its_answer() {
        let (out, asked) = asks(
            "printf 'Continue? [Y/n] '; read -r a; sleep 1.5; echo \"got $a\"",
            &["n"],
        );
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].text, "Continue? [Y/n]");
        assert_eq!(asked[0].choices[1].1, "n");
        assert!(!asked[0].hidden);
        assert!(out.stdout.ends_with("got n\n"), "{out:?}");
        assert!(out.success());
    }

    #[cfg(unix)]
    #[test]
    fn a_password_goes_to_the_program_and_nowhere_else() {
        // The way sudo asks: at the terminal, with the echo off. And the
        // worst a program could do: print it.
        let (out, asked) = asks(
            "read -rsp '[sudo] password for sam: ' p < /dev/tty 2> /dev/tty; echo; \
             test \"$p\" = 'open sesame' && echo right; echo \"it was $p\"; echo \"$p\" >&2",
            &["open sesame"],
        );
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].hidden && asked[0].password);
        assert_eq!(asked[0].text, "Your password");
        assert!(out.stdout.contains("right"), "{out:?}");
        assert!(!format!("{out:?}").contains("sesame"), "{out:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_waits_without_a_word_is_noticed() {
        let (out, asked) = asks("read -r a; echo \"<$a>\"", &["hello there"]);
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].text.contains("waits for you"));
        assert!(out.stdout.contains("<hello there>"));
    }

    #[cfg(unix)]
    #[test]
    fn what_never_asks_is_not_held_up() {
        let (out, asked) = asks("echo one; sleep 1; echo two; ls -d /tmp", &[]);
        assert!(asked.is_empty(), "{asked:?}");
        assert_eq!(out.stdout, "one\ntwo\n/tmp\n");
        assert_eq!(out.stderr, "");
        assert_eq!(out.trace, ["echo one", "sleep 1", "echo two", "ls -d /tmp"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_trace_ends_where_it_stopped() {
        let (out, _) = asks("true && ls /nowhere-at-all && echo never", &[]);
        assert!(!out.success());
        assert_eq!(out.trace, ["true", "ls /nowhere-at-all"]);
    }

    #[cfg(unix)]
    #[test]
    fn what_was_started_in_the_background_goes_on() {
        let file = std::env::temp_dir().join(format!("talkos-later-{}", std::process::id()));
        let (out, _) = asks(
            &format!("(sleep 1; echo here > {}) & echo started", file.display()),
            &[],
        );
        assert_eq!(out.stdout, "started\n");
        std::thread::sleep(Duration::from_millis(1800));
        assert_eq!(std::fs::read_to_string(&file).unwrap_or_default(), "here\n");
        let _ = std::fs::remove_file(&file);
    }
}
