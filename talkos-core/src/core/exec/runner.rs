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
use super::door::{self, Checked};
use super::floor;
use super::one_bar;
#[cfg(unix)]
use super::one_job;
use super::packages::without_noise;
use crate::t;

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

/// Whether a look may read one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    Yes,
    /// It is told that it may not, as it would be anywhere else.
    No,
    /// What it says is for nobody else, so the look ends there.
    NoSecrets,
}

/// What came of trying a command as a look.
#[derive(Debug, Clone, PartialEq)]
pub enum Looked {
    /// It changed nothing, and this is what it said.
    Only(Outcome),
    /// It was about to do this, and didn't.
    StoppedAt(String),
    /// It was about to read this, and didn't.
    Secret(PathBuf),
    /// It couldn't be tried here.
    Untried,
}

pub type MayRead<'a> = &'a dyn Fn(&Path) -> Reads;

/// Runs commands. The assistant only knows this trait, so tests exercise
/// shutdowns and deletions without any of them happening.
pub trait Runner: Send + Sync {
    fn run(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome;

    /// The same, for what the user asked for. It may ask them something, and
    /// [`answers`](super::answers) brings it what they say.
    fn run_for_someone(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        self.run(command, cwd, timeout)
    }

    /// Tries it where it can't change anything.
    fn look(&self, _command: &str, _cwd: &Path, _may: MayRead) -> Looked {
        Looked::Untried
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

/// It was told to stop, and a package is being finished first.
static FINISHING: AtomicBool = AtomicBool::new(false);

pub fn finishes_a_package() -> bool {
    FINISHING.load(Ordering::Relaxed)
}

/// Told to stop in the middle of a package.
#[cfg(unix)]
#[derive(Default)]
struct HalfAPackage {
    /// What had come in, and since when nothing new did.
    seen: Option<(u64, Instant)>,
    question: Option<u64>,
}

#[cfg(unix)]
impl HalfAPackage {
    /// This long without a word is long for a package, and no proof of
    /// anything. That's why it is only a question.
    const QUIET: Duration = Duration::from_secs(5 * 60);

    /// Whether they said to stop it anyway.
    fn is_given_up(&mut self, screen: &Mutex<Screen>) -> bool {
        FINISHING.store(true, Ordering::Relaxed);
        let changes = screen.lock().unwrap_or_else(|e| e.into_inner()).changes;
        let since = match self.seen {
            Some((seen, since)) if seen == changes => since,
            _ => {
                let now = Instant::now();
                self.seen = Some((changes, now));
                if let Some(id) = self.question.take() {
                    super::answers::never_mind(id);
                }
                now
            }
        };
        if let Some(id) = self.question {
            match super::answers::said_to(id).as_deref() {
                Some("stop") => return true,
                Some(_) => {
                    self.question = None;
                    self.seen = Some((changes, Instant::now()));
                }
                None => {}
            }
        } else if since.elapsed() > Self::QUIET {
            self.question = super::answers::ask_about_it(
                t!("runner.a_package_hangs").to_string(),
                vec![
                    (t!("runner.keep_waiting").to_string(), "wait".into()),
                    (t!("runner.stop_it_anyway").to_string(), "stop".into()),
                ],
            );
        }
        false
    }
}

#[cfg(unix)]
impl Drop for HalfAPackage {
    fn drop(&mut self) {
        FINISHING.store(false, Ordering::Relaxed);
        if let Some(id) = self.question {
            super::answers::never_mind(id);
        }
    }
}

/// Stop what is running for the user, from any thread. It stays stopped until
/// [`carry_on`], so the next step of a job doesn't start either.
pub fn stop() {
    *STOPPED_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    STOP.store(true, Ordering::Relaxed);
}

/// When that was last asked for.
static STOPPED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// A request came in, and may have to wait for its turn on this thread.
pub fn a_request_came() {
    CAME.set(Some(Instant::now()));
}

/// Its turn. A stop from before it was asked was for something else, and one
/// that came while it waited is for this one.
pub fn begin() {
    let stopped = *STOPPED_AT.lock().unwrap_or_else(|e| e.into_inner());
    let is_for_this = CAME
        .take()
        .zip(stopped)
        .is_some_and(|(came, stopped)| stopped >= came);
    if !is_for_this {
        carry_on();
    }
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
    static CAME: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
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

/// Whether what this thread runs is shown to somebody.
pub(super) fn someone_waits() -> bool {
    !ON_MY_OWN.get() && !UNSHOWN.get()
}

/// Looks something up without showing it to whoever waits. Esc still ends it.
pub fn without_showing<T>(look: impl FnOnce() -> T) -> T {
    let before = UNSHOWN.replace(true);
    let found = look();
    UNSHOWN.set(before);
    found
}

/// Goes on after a request. Returns whether it was stopped.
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
    /// What the bar of the whole job shows.
    pub bar: Option<f32>,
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
    let share = packages.share().or_else(|| percentage(&line));
    Some(Live {
        command: running.command.clone(),
        share,
        bar: one_bar::shows(share),
        line: packages
            .in_words()
            .unwrap_or_else(|| line.chars().take(120).collect()),
        output: without_noise(&screen.last(LINES_LIVE)),
    })
}

/// All that the running command has printed, as far as it is kept.
pub fn printed_so_far() -> String {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(running) = live.as_ref() else {
        return String::new();
    };
    let screen = running.screen.lock().unwrap_or_else(|e| e.into_inner());
    without_noise(&screen.last(usize::MAX))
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

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ))]
    fn look(&self, command: &str, cwd: &Path, may: MayRead) -> Looked {
        let looked = super::only_looking::try_it(command, cwd, may);
        if let Looked::StoppedAt(what) = &looked {
            log::info!("no look, it was stopped at {what}");
        }
        looked
    }

    #[cfg(unix)]
    fn run_for_someone(&self, command: &str, cwd: &Path, timeout: Duration) -> Outcome {
        if let Some(session) = one_job::session_for(command) {
            return run(command, cwd, timeout, Some(Ends::Shared(session)));
        }
        match Terminal::open() {
            Ok((terminal, theirs)) => run(command, cwd, timeout, Some(Ends::Own(terminal, theirs))),
            Err(e) => {
                log::warn!("no terminal for a command: {e}");
                self.run(command, cwd, timeout)
            }
        }
    }
}

/// The terminal that a command is given.
#[cfg(unix)]
enum Ends {
    /// Ours, and the end that the command gets.
    Own(Terminal, std::os::fd::OwnedFd),
    /// With the rest of its job.
    Shared(Arc<one_job::Session>),
}
#[cfg(not(unix))]
type Ends = std::convert::Infallible;

/// The Bash that runs a command.
enum Bash {
    Own(std::process::Child),
    #[cfg(unix)]
    Shared(one_job::Started),
}

impl Bash {
    fn id(&self) -> u32 {
        match self {
            Bash::Own(child) => child.id(),
            #[cfg(unix)]
            Bash::Shared(started) => started.pid,
        }
    }

    /// Its exit code, once it ended. There is none when it was killed.
    fn ended(&mut self) -> std::io::Result<Option<Option<i32>>> {
        match self {
            Bash::Own(child) => Ok(child.try_wait()?.map(|status| status.code())),
            #[cfg(unix)]
            Bash::Shared(started) => Ok(started.ended()),
        }
    }

    fn kill(&mut self) {
        match self {
            Bash::Own(child) => {
                kill_group(child);
                let _ = child.wait();
            }
            #[cfg(unix)]
            Bash::Shared(started) => started.kill(),
        }
    }
}

/// Bash writes down here what it starts.
const TRACE: i32 = 9;
/// How long a program has to end by itself after Ctrl+C.
const TO_END: Duration = Duration::from_secs(2);
/// How long a question may stay open that no window shows.
const UNSEEN: Duration = Duration::from_secs(15 * 60);

/// The Bash, where it says what it started, and the terminal it has.
#[cfg(unix)]
type Begun = (Bash, Option<std::io::PipeReader>, Option<Terminal>);
#[cfg(not(unix))]
type Begun = (Bash, Option<std::fs::File>, Option<Ends>);

#[cfg_attr(not(unix), allow(unused_variables))]
fn start(checked: &Checked, cwd: &Path, ends: Option<Ends>) -> std::io::Result<Begun> {
    let command = checked.command();
    let mut bash = Command::new("bash");
    bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c"])
        .env_remove(crate::core::keys::IN_THE_ENVIRONMENT)
        .current_dir(cwd)
        .env("PATH", super::their_shell::path())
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
            Some(Ends::Shared(session)) => {
                let command = traced(command);
                let started = session.start(&command, cwd)?;
                return Ok((Bash::Shared(started), None, None));
            }
            Some(Ends::Own(terminal, theirs)) => {
                let trace = std::io::pipe().ok();
                let writes = trace.as_ref().map(|(_, writes)| writes.as_raw_fd());
                match writes {
                    // On the same line, so an error still names line 1.
                    Some(_) => bash.arg(traced(command)),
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

    #[cfg(unix)]
    if let Some(rules) = super::lock::wanted() {
        use std::os::unix::process::CommandExt;
        let (name, value) = super::lock::OPEN_LINE;
        bash.env(name, value);
        // SAFETY: only system calls that are allowed between fork and exec.
        unsafe { bash.pre_exec(move || super::lock::enter(&rules)) };
    }
    let child = bash.spawn()?;
    // Holds the other end of the terminal until now.
    drop(bash);
    #[cfg(unix)]
    return Ok((Bash::Own(child), trace.map(|(reads, _)| reads), terminal));
    #[cfg(not(unix))]
    Ok((Bash::Own(child), None, None))
}

#[cfg_attr(not(unix), allow(unused_variables))]
fn run(command: &str, cwd: &Path, timeout: Duration, ends: Option<Ends>) -> Outcome {
    let home = crate::core::paths::home_dir();
    let checked = match door::check(command, cwd, &home, OVER_THE_FLOOR.get()) {
        Ok(checked) => checked,
        Err(fallen) => return floor::refused(&fallen),
    };
    let started = Instant::now();
    let failed = |e: std::io::Error| Outcome {
        stderr: format!("could not start bash: {e}"),
        ..Outcome::default()
    };
    #[cfg(unix)]
    let shared = match &ends {
        Some(Ends::Shared(session)) => Some(Arc::clone(session)),
        _ => None,
    };
    let screen = Arc::new(Mutex::new(Screen::default()));
    // Before it starts: on a busy computer the first question stands there
    // sooner than anything here goes on, and nobody would have read it.
    #[cfg(unix)]
    if let Some(session) = &shared {
        session.show(Some(Arc::clone(&screen)));
    }
    #[cfg_attr(not(unix), allow(unused_variables))]
    let (mut bash, trace, own) = match start(&checked, cwd, ends) {
        Ok(started) => started,
        Err(e) => {
            #[cfg(unix)]
            if let Some(session) = &shared {
                session.show(None);
            }
            return failed(e);
        }
    };
    let watched = someone_waits();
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
    // Only for the window. Programs show at the terminal what belongs on no
    // paper.
    #[cfg(unix)]
    let terminal = match (&own, &shared) {
        (Some(terminal), _) => {
            if let Ok(reader) = terminal.reader() {
                drop(collect_all(reader, shown(From::Terminal)));
            }
            Some(terminal)
        }
        (None, Some(session)) => Some(&session.terminal),
        (None, None) => None,
    };
    #[cfg_attr(not(unix), allow(irrefutable_let_patterns))]
    let (stdout, stderr, trace) = match &mut bash {
        Bash::Own(child) => (
            collect(child.stdout.take(), shown(From::Output)),
            collect(child.stderr.take(), shown(From::Errors)),
            trace.map(|trace| collect(Some(trace), None)),
        ),
        #[cfg(unix)]
        Bash::Shared(started) => {
            let [out, err, trace] = match started.pipes.take() {
                Some(pipes) => pipes.map(Some),
                None => [None, None, None],
            };
            (
                collect(out, shown(From::Output)),
                collect(err, shown(From::Errors)),
                Some(collect(trace, None)),
            )
        }
    };
    #[cfg(unix)]
    let mut talk = Conversation::new();

    let deadline = started + timeout;
    let mut pause = Duration::from_millis(2);
    let mut interrupted: Option<Instant> = None;
    #[cfg(unix)]
    let mut package = HalfAPackage::default();
    let mut stopped = false;
    let mut waited_for_password = false;
    let (exit_code, timed_out) = loop {
        match bash.ended() {
            Ok(Some(code)) => {
                // sudo itself gives up when nobody answers.
                #[cfg(unix)]
                if code != Some(0) {
                    waited_for_password |= talk.is_at_the_password();
                }
                break (code, false);
            }
            Ok(None) => {}
            Err(_) => break (None, false),
        }
        let late = Instant::now() >= deadline;
        #[cfg(unix)]
        if let Some(terminal) = terminal {
            // What a terminal shows for Ctrl+C is no question.
            if interrupted.is_none() {
                talk.go_on(terminal, &screen, bash.id());
            }
            stopped |= stopping() || super::answers::unseen_for().is_some_and(|(_, t)| t > UNSEEN);
            // Half a package leaves a computer that doesn't work. So it is
            // finished first, what it asks can still be answered, and only the
            // person decides otherwise.
            if (stopped || late) && is_changing_packages(bash.id()) {
                if package.is_given_up(&screen) {
                    bash.kill();
                    break (None, late);
                }
                // Between two packages there is only a moment.
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            if stopped || late {
                package = HalfAPackage::default();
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
                    Some(_) => {
                        bash.kill();
                        break (None, late);
                    }
                }
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
        }
        if late || stopping() {
            stopped = !late;
            bash.kill();
            break (None, late);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    };
    let _ = interrupted;
    #[cfg(unix)]
    if let Some(session) = &shared {
        session.show(None);
    }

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
pub(super) struct Shown {
    screen: Arc<Mutex<Screen>>,
    from: From,
}

pub(super) fn collect<R: Read + Send + 'static>(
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

pub(super) fn finish(rx: mpsc::Receiver<Vec<u8>>, grace: Duration) -> String {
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

/// Bash says each command that it runs, on a pipe of its own.
fn traced(command: &str) -> String {
    format!("BASH_XTRACEFD={TRACE}; set -x; {command}")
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
        // Anybody can write these words, so it isn't put as sudo's question.
        assert!(asked[0].hidden && !asked[0].password);
        assert!(asked[0].text.contains("\"bash\" asks"), "{asked:?}");
        assert!(out.stdout.contains("right"), "{out:?}");
        assert!(!format!("{out:?}").contains("sesame"), "{out:?}");
    }

    /// On a busy computer a program may read much later, and that is no reason
    /// to ask for the same again.
    #[cfg(unix)]
    #[test]
    fn an_answer_that_waits_to_be_read_is_not_asked_for_again() {
        let (out, asked) = asks(
            "stty -echo < /dev/tty; printf '[sudo] password for sam: ' > /dev/tty; sleep 5; \
             read -r p < /dev/tty; stty echo < /dev/tty; [ \"$p\" = 'open sesame' ] && echo right",
            &["open sesame"],
        );
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(out.stdout.contains("right"), "{out:?}");
    }

    /// A pretend `sudo` that remembers like the real one: for this terminal,
    /// this session and the one who began it.
    #[cfg(unix)]
    const SUDO: &str = r#"#!/bin/bash
mark="$HOME/tickets/$(ps -o tty=,sid= -p $$ | tr -d ' /')"
mkdir -p "$HOME/tickets"
case "$1" in
  -k) rm -f "$mark"; exit 0;;
  -n) [ -e "$mark" ]; exit;;
esac
for try in 1 2 3; do
  [ -e "$mark" ] && exec "$@"
  stty -echo < /dev/tty
  read -rsp '[sudo] password for sam: ' p < /dev/tty 2> /dev/tty; echo > /dev/tty
  stty echo < /dev/tty
  [ "$p" = sesame ] && touch "$mark" || echo 'Sorry, try again.' > /dev/tty
done
exit 1
"#;

    /// Runs these one after the other as one job, or each on its own.
    #[cfg(unix)]
    fn a_job(together: bool, commands: &[&str], given: &[&str]) -> (Vec<Outcome>, usize, usize) {
        use super::super::answers::{answer, question};
        use crate::core::keys::Secret;
        use std::os::unix::fs::PermissionsExt;
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().unwrap();
        let sudo = home.path().join("sudo");
        std::fs::write(&sudo, SUDO).unwrap();
        std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        let start = format!(
            "export HOME={0} PATH={0}:$PATH; ",
            home.path().to_string_lossy()
        );
        let pretend = home.path().to_path_buf();
        let commands: Vec<String> = commands.iter().map(|c| format!("{start}{c}")).collect();
        let work = std::thread::spawn(move || {
            on_my_own();
            super::super::one_job::PRETEND.set(Some(pretend));
            let all = || -> Vec<Outcome> {
                let run = |c: &String| {
                    let long = Duration::from_secs(20);
                    BashRunner.run_for_someone(c, Path::new("/tmp"), long)
                };
                commands.iter().map(run).collect()
            };
            match together {
                true => super::super::one_job::as_one_job(all),
                false => all(),
            }
        });
        let (mut asked, mut given) = (0, given.iter());
        while !work.is_finished() {
            if let Some(q) = question() {
                asked += 1;
                assert!(answer(
                    q.id,
                    &Secret::new(*given.next().expect("asked once more"))
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let outcomes = work.join().unwrap();
        // What the job leaves behind for whoever comes later.
        let left = std::fs::read_dir(home.path().join("tickets")).map_or(0, Iterator::count);
        (outcomes, asked, left)
    }

    #[cfg(unix)]
    #[test]
    fn one_job_asks_for_the_password_once() {
        let steps = [
            "sudo echo one",
            "sudo echo two >&2; exit 3",
            "cd /usr && sudo pwd",
        ];
        let (out, asked, _) = a_job(false, &steps, &["sesame"; 3]);
        assert_eq!((out.len(), asked), (3, 3), "each on its own");
        let (out, asked, left) = a_job(true, &steps, &["sesame"]);
        assert_eq!((asked, left), (1, 0), "{out:?}");
        assert_eq!(out[0].stdout, "one\n");
        assert_eq!(out[1].stderr, "two\n");
        assert_eq!(out[1].exit_code, Some(3));
        assert_eq!(out[2].stdout, "/usr\n");
        assert!(out[2].trace.contains(&"sudo pwd".to_string()), "{out:?}");
        assert!(!format!("{out:?}").contains("sesame"), "{out:?}");
        // A wrong one is asked for again, and the right one still counts.
        let (out, asked, left) = a_job(true, &steps[..1], &["simsim", "sesame"]);
        assert_eq!((asked, left, out[0].success()), (2, 0, true), "{out:?}");
    }

    /// What a password opened is there for the next job of the same window,
    /// for its own lines and for its time, and for nothing else.
    #[cfg(unix)]
    #[test]
    fn one_password_is_enough_for_a_while() {
        use super::super::answers::{answer, question};
        use super::super::one_job::{by_hand, close_all, is_watched_by, open_for, Kept, PRETEND};
        use crate::core::keys::Secret;
        use std::os::unix::fs::PermissionsExt;
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().unwrap();
        let sudo = home.path().join("sudo");
        std::fs::write(&sudo, SUDO).unwrap();
        std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        let pretend = home.path().to_path_buf();
        let (says, said) = std::sync::mpsc::channel();
        let work = std::thread::spawn(move || {
            on_my_own();
            PRETEND.set(Some(pretend));
            is_watched_by(|| true);
            let (mut mine, mut other) = (Kept::default(), Kept::default());
            let job = |kept: &mut Kept, seconds, hand, line: &str| {
                let long = Duration::from_secs(20);
                let run = || BashRunner.run_for_someone(line, Path::new("/tmp"), long);
                let (done, opened) = kept.through(seconds, || by_hand(hand, run));
                assert!(done.success(), "{line}: {done:?}");
                says.send(opened).unwrap();
                opened
            };
            let minute = Some(60);
            assert!(job(&mut mine, minute, true, "sudo echo 1"), "opened");
            assert!(open_for().is_some_and(|left| left <= 60));
            assert!(!job(&mut mine, minute, true, "sudo echo 2"), "was open");
            // Nobody else has it, and nothing they didn't see here.
            job(&mut other, None, true, "sudo echo 3");
            job(&mut mine, minute, false, "sudo echo 4");
            job(&mut mine, minute, true, "sudo echo 5; echo mine");
            assert!(!job(&mut mine, minute, true, "sudo echo 6"), "still open");
            close_all();
            assert_eq!(open_for(), None);
            assert!(job(&mut mine, Some(3), true, "sudo echo 7"));
            std::thread::sleep(Duration::from_secs(3));
            assert_eq!(open_for(), None);
            assert!(job(&mut mine, minute, true, "sudo echo 8"));
            drop(mine);
            assert_eq!(open_for(), None);
        });
        let (mut asked, mut all, mut texts) = (0, Vec::new(), Vec::new());
        while !work.is_finished() {
            let asks = question();
            // Those that were over before this one was put.
            all.extend(said.try_iter().map(|_| std::mem::take(&mut asked)));
            if let Some(q) = asks {
                asked += 1;
                assert!(answer(q.id, &Secret::new("sesame")));
                texts.push(q);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        work.join().unwrap();
        all.extend(said.try_iter().map(|_| std::mem::take(&mut asked)));
        assert_eq!(all, [1, 0, 1, 1, 1, 0, 1, 1], "asked for each: {texts:?}");
    }

    /// One that is stopped ends its job, and the next one still works.
    #[cfg(unix)]
    #[test]
    fn a_job_that_runs_too_long_is_ended_whole() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let work = std::thread::spawn(|| {
            on_my_own();
            super::super::one_job::as_one_job(|| {
                let run = |c: &str, ms| {
                    BashRunner.run_for_someone(c, Path::new("/tmp"), Duration::from_millis(ms))
                };
                let first = run(": sudo; trap : INT; sleep 60; sleep 60", 500);
                let then = run(": sudo; echo still here", 5000);
                (first, then)
            })
        });
        let (first, then) = work.join().unwrap();
        assert!(first.timed_out && !first.success(), "{first:?}");
        assert_eq!(then.stdout, "still here\n", "{then:?}");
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
