//! One yes is one job, and one job asks for the password once.
//!
//! `sudo` remembers who typed it for one terminal and one session, and each
//! command here gets a terminal of its own. So the commands of a job that need
//! `sudo` run one after the other in a session that they share, which is there
//! from the first of them to the end of the job. The password itself is kept
//! nowhere. When the job is over, `sudo` is told to forget it, so nothing that
//! goes on afterwards can use it.
//!
//! Or it stays open for a while, when that is what they want: see [`Kept`].

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, PipeReader, Read};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

use super::answers::{From as Source, Screen, Terminal};
use super::{keeper, lock, only_sudo};

thread_local! {
    static DEEP: Cell<usize> = const { Cell::new(0) };
    static SESSION: RefCell<Option<Arc<Session>>> = const { RefCell::new(None) };
    static WHAT_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The one that may stay open when the job is over.
    static OPEN: RefCell<Option<Arc<Session>>> = const { RefCell::new(None) };
    /// It is wanted that one stays open.
    static STAYS: Cell<bool> = const { Cell::new(false) };
    /// These very lines came from the person's own hand.
    static BY_HAND: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// A folder with a pretend `sudo` in it.
    pub(super) static PRETEND: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Everything that runs in here belongs to one yes.
pub fn as_one_job<T>(work: impl FnOnce() -> T) -> T {
    /// Also when the work ends in a panic.
    struct Ends;
    impl Drop for Ends {
        fn drop(&mut self) {
            DEEP.set(DEEP.get() - 1);
            if DEEP.get() == 0 {
                drop(SESSION.take());
            }
        }
    }
    DEEP.set(DEEP.get() + 1);
    let _ends = Ends;
    work()
}

/// What a password is asked for while this runs, in a few words.
pub fn what_for<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let before = WHAT_FOR.replace(Some(what.to_string()));
    let done = work();
    WHAT_FOR.set(before);
    done
}

pub(super) fn is_for() -> Option<String> {
    WHAT_FOR.with_borrow(Clone::clone)
}

/// Every session that stays open, so that one press closes them all.
static STAYING: Mutex<Vec<Weak<Session>>> = Mutex::new(Vec::new());
/// Makes sure that somebody looks out for the lock screen and for sleep, and
/// closes them then. Without it nothing stays open.
static LOOKS_OUT: OnceLock<fn() -> bool> = OnceLock::new();
/// Goes up each time that all were closed.
static CLOSED: AtomicU64 = AtomicU64::new(0);
/// For as long as they like.
pub const UNTIL_LOCKED: u64 = u64::MAX;

/// What a password opened, for one window and no one else.
///
/// It is a time and not a password: that is kept nowhere. `sudo` itself
/// remembers that somebody typed it, for one terminal and the process that
/// began it, and here both stay a while longer. Everything else on this
/// computer has another terminal, and is asked there. When the window goes,
/// this goes.
#[derive(Default)]
pub struct Kept(Option<Arc<Session>>);

impl Kept {
    /// Do a job, with what is open from before. When a password was typed for
    /// it, that stays open for so many seconds, or not at all.
    pub fn through<T>(&mut self, seconds: Option<u64>, work: impl FnOnce() -> T) -> (T, bool) {
        if DEEP.get() > 0 {
            return (work(), false);
        }
        let seconds = seconds.filter(|_| LOOKS_OUT.get().is_some());
        let before = self.0.take().filter(|open| open.seconds_left().is_some());
        let had_one = before.is_some();
        let closed = CLOSED.load(Ordering::SeqCst);
        OPEN.set(before);
        STAYS.set(seconds.is_some());
        let done = as_one_job(work);
        STAYS.set(false);
        let Some(session) = OPEN.take() else {
            return (done, false);
        };
        let stays = match (had_one, seconds) {
            (true, _) => session.seconds_left().is_some(),
            // The screen was locked while the job went on.
            (false, Some(seconds)) if CLOSED.load(Ordering::SeqCst) == closed => {
                session.stay_open(seconds)
            }
            (false, _) => false,
        };
        self.0 = stays.then_some(session);
        (done, stays && !had_one)
    }
}

/// For a program that can tell when all has to be closed. The answer is
/// whether it does from now on.
pub fn is_watched_by(looks_out: fn() -> bool) {
    let _ = LOOKS_OUT.set(looks_out);
}

fn staying() -> Vec<Arc<Session>> {
    let mut all = STAYING.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|one| one.upgrade().is_some_and(|s| s.seconds_left().is_some()));
    all.iter().filter_map(Weak::upgrade).collect()
}

/// The next command is asked for a password again. What runs is finished.
pub fn close_all() {
    CLOSED.fetch_add(1, Ordering::SeqCst);
    for session in staying() {
        session.let_go_after(0);
    }
}

/// How long the last of them stays open, in seconds.
pub fn open_for() -> Option<u64> {
    staying().iter().filter_map(|s| s.seconds_left()).max()
}

/// Whether these lines would be asked for a password in this window, after a
/// yes.
pub fn asks_for_these(lines: &[String]) -> bool {
    let is_open =
        STAYS.get() && OPEN.with_borrow(|s| s.as_ref().is_some_and(|s| s.seconds_left().is_some()));
    !is_open || !lines.iter().all(|line| only_sudo::is_all_there_is(line))
}

/// Run what the person typed here, or what was shown to them here and got a
/// yes. Only that may use what is open.
pub fn by_hand<T>(it_is: bool, work: impl FnOnce() -> T) -> T {
    let before = BY_HAND.replace(it_is);
    let done = work();
    BY_HAND.set(before);
    done
}

/// The session that this command shares with the rest of its job. `None` for
/// one that doesn't need it.
pub(super) fn session_for(command: &str) -> Option<Arc<Session>> {
    let needs = command
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|word| word == "sudo");
    if !needs || DEEP.get() == 0 {
        return None;
    }
    let of_the_job = SESSION.with_borrow(|s| s.clone().filter(|s| s.is_there()));
    if of_the_job.is_some() {
        return of_the_job;
    }
    let open = OPEN.with_borrow(|s| s.clone().filter(|s| s.is_there()));
    // Anything else in the line would sit in the same terminal, and could ask
    // `sudo` for more.
    if BY_HAND.get() && STAYS.get() && only_sudo::is_all_there_is(command) {
        if let Some(open) = open.filter(|s| s.is_new() || s.seconds_left().is_some()) {
            return Some(open);
        }
        OPEN.set(a_new_one());
        return OPEN.with_borrow(Clone::clone);
    }
    // One password is enough for a job. But then it ends with it.
    let of_the_job = match open.filter(|s| s.is_new()) {
        Some(new) => {
            OPEN.set(None);
            Some(new)
        }
        None => a_new_one(),
    };
    SESSION.set(of_the_job.clone());
    of_the_job
}

fn a_new_one() -> Option<Arc<Session>> {
    Session::open()
        .inspect_err(|e| log::warn!("a job without a session of its own: {e}"))
        .ok()
        .map(Arc::new)
}

pub(super) struct Session {
    keeper: Mutex<Child>,
    pub terminal: Terminal,
    orders: Mutex<UnixStream>,
    news: Mutex<mpsc::Receiver<String>>,
    /// Where it shows what a program writes past its output.
    shows: Arc<Mutex<Option<Arc<Mutex<Screen>>>>>,
    /// When what stays open is over, in seconds since the computer started.
    until: Mutex<Option<u64>>,
}

impl Session {
    fn open() -> std::io::Result<Self> {
        let (terminal, theirs) = Terminal::open()?;
        let (orders, its) = UnixStream::pair()?;
        #[cfg(test)]
        keeper::tests::set_up();
        let mut keeper = keeper::command()
            .ok_or_else(|| std::io::Error::other("nothing here can keep a session"))?;
        keeper
            .stdin(Stdio::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(test)]
        {
            keeper::tests::mark(&mut keeper);
            if let Some(home) = PRETEND.with_borrow(Clone::clone) {
                let path = std::env::var("PATH").unwrap_or_default();
                keeper
                    .env("HOME", &home)
                    .env("PATH", format!("{}:{path}", home.display()));
            }
        }
        let socket = its.as_raw_fd();
        // SAFETY: only system calls that are allowed between fork and exec, on
        // a descriptor that is open at that point.
        unsafe {
            keeper.pre_exec(move || {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                // What a command leaves running goes on after the session.
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                let there = match socket {
                    keeper::SOCKET => libc::fcntl(socket, libc::F_SETFD, 0),
                    _ => libc::dup2(socket, keeper::SOCKET),
                };
                if there == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                // Nothing else that happens to be open here goes along: what
                // runs in there would have it too.
                libc::syscall(
                    libc::SYS_close_range,
                    keeper::SOCKET as libc::c_uint + 1,
                    libc::c_uint::MAX,
                    libc::CLOSE_RANGE_CLOEXEC,
                );
                Ok(())
            });
        }
        let started = keeper.spawn()?;
        drop(keeper);
        drop(its);
        let news = orders.try_clone()?;
        let (tells, told) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(news).lines().map_while(Result::ok) {
                if tells.send(line).is_err() {
                    break;
                }
            }
        });
        let shows: Arc<Mutex<Option<Arc<Mutex<Screen>>>>> = Arc::default();
        let mut reader = terminal.reader()?;
        let shown = Arc::clone(&shows);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            // Reading fails once nothing has the other end any more.
            while let Ok(n @ 1..) = reader.read(&mut buffer) {
                let now = shown.lock().unwrap_or_else(|e| e.into_inner()).clone();
                if let Some(screen) = now {
                    let mut screen = screen.lock().unwrap_or_else(|e| e.into_inner());
                    screen.feed(&String::from_utf8_lossy(&buffer[..n]), Source::Terminal);
                }
            }
        });
        let session = Self {
            keeper: Mutex::new(started),
            terminal,
            orders: Mutex::new(orders),
            news: Mutex::new(told),
            shows,
            until: Mutex::default(),
        };
        // Nothing goes to it before nobody can look into it any more.
        match session.next_news()?.as_str() {
            "ready" => Ok(session),
            other => Err(std::io::Error::other(format!("it says {other}"))),
        }
    }

    fn next_news(&self) -> std::io::Result<String> {
        let news = self.news.lock().unwrap_or_else(|e| e.into_inner());
        news.recv_timeout(Duration::from_secs(10))
            .map_err(|_| std::io::Error::other("the session says nothing"))
    }

    pub fn show(&self, screen: Option<Arc<Mutex<Screen>>>) {
        *self.shows.lock().unwrap_or_else(|e| e.into_inner()) = screen;
    }

    fn is_there(&self) -> bool {
        let mut keeper = self.keeper.lock().unwrap_or_else(|e| e.into_inner());
        matches!(keeper.try_wait(), Ok(None))
    }

    fn until(&self) -> MutexGuard<'_, Option<u64>> {
        self.until.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// It belongs to the job that goes on now.
    fn is_new(&self) -> bool {
        self.until().is_none()
    }

    /// `None` for one that is over, or that was never to stay.
    fn seconds_left(&self) -> Option<u64> {
        let until = (*self.until())?;
        let left = until.saturating_sub(keeper::since_the_start().as_secs());
        // The very last moment is too late to begin something.
        (left > 1 && self.is_there()).then_some(left)
    }

    /// Whether it does: not when nobody typed a password in it.
    fn stay_open(self: &Arc<Self>, seconds: u64) -> bool {
        {
            let orders = self.orders.lock().unwrap_or_else(|e| e.into_inner());
            if keeper::ask_if_open(&orders).is_err() {
                return false;
            }
        }
        let said = self.next_news();
        if !said.as_ref().is_ok_and(|said| said == "open") {
            log::info!("the password isn't kept open: {said:?}");
            return false;
        }
        let now = keeper::since_the_start().as_secs();
        *self.until() = Some(now.saturating_add(seconds));
        self.let_go_after(seconds);
        let mut all = STAYING.lock().unwrap_or_else(|e| e.into_inner());
        all.push(Arc::downgrade(self));
        drop(all);
        LOOKS_OUT.get().is_some_and(|looks_out| looks_out())
    }

    /// It ends by itself then, whatever becomes of this program.
    fn let_go_after(&self, seconds: u64) {
        let at = keeper::since_the_start().as_secs().saturating_add(seconds);
        let mut until = self.until();
        *until = Some(until.map_or(at, |until| until.min(at)));
        drop(until);
        let orders = self.orders.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = keeper::let_go_after(&orders, seconds) {
            log::warn!("a session doesn't hear that it's over: {e}");
            let _ = orders.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Start one more command in it.
    pub fn start(self: &Arc<Self>, command: &str, cwd: &Path) -> std::io::Result<Started> {
        let (out, its_out) = std::io::pipe()?;
        let (err, its_err) = std::io::pipe()?;
        let (trace, its_trace) = std::io::pipe()?;
        {
            let orders = self.orders.lock().unwrap_or_else(|e| e.into_inner());
            let ends = [&its_out, &its_err, &its_trace].map(AsRawFd::as_raw_fd);
            keeper::order(&orders, command, cwd, ends, lock::is_a_models())?;
        }
        let said = self.next_news()?;
        let pid = said
            .strip_prefix("p ")
            .and_then(|pid| pid.parse().ok())
            .ok_or_else(|| std::io::Error::other(said.trim_start_matches("n ").to_string()))?;
        Ok(Started {
            pid,
            session: Arc::clone(self),
            pipes: Some([out, err, trace]),
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The keeper hears that nobody is there any more, has the password
        // forgotten and goes. What a command left running on purpose stays.
        let orders = self.orders.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = orders.shutdown(std::net::Shutdown::Both);
        let keeper = self.keeper.get_mut().unwrap_or_else(|e| e.into_inner());
        wait_for(keeper);
    }
}

/// Until it has gone by itself. When it takes too long it is ended, and what
/// `sudo` remembers is worth nothing without it.
fn wait_for(keeper: &mut Child) {
    let since = Instant::now();
    while matches!(keeper.try_wait(), Ok(None)) {
        if since.elapsed() > Duration::from_secs(3) {
            let _ = keeper.kill();
            let _ = keeper.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A command at work in the session.
pub(super) struct Started {
    pub pid: u32,
    session: Arc<Session>,
    /// Its output, its errors, and what Bash started.
    pub pipes: Option<[PipeReader; 3]>,
}

impl Started {
    pub fn ended(&self) -> Option<Option<i32>> {
        let news = self.session.news.lock().unwrap_or_else(|e| e.into_inner());
        match news.try_recv() {
            Ok(line) => Some(line.strip_prefix("x ").and_then(|code| code.parse().ok())),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(None),
        }
    }

    /// Nothing helped: it goes, and the session with it.
    pub fn kill(&self) {
        let orders = &self.session.orders;
        let orders = orders.lock().unwrap_or_else(|e| e.into_inner());
        let _ = orders.shutdown(std::net::Shutdown::Both);
        drop(orders);
        let keeper = &self.session.keeper;
        let mut keeper = keeper.lock().unwrap_or_else(|e| e.into_inner());
        let group = keeper.id() as i32;
        // It hasn't been waited for before the end of this, so the number
        // still belongs to it.
        let since = Instant::now();
        while !has_ended(group) && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        // SAFETY: plain system call.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
        let _ = keeper.wait();
    }
}

/// Ended, and only waiting to be noticed.
fn has_ended(pid: i32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|state| state.contains(") Z "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Says each time that it was told to forget.
    const SUDO: &str = "#!/bin/bash\n[ \"$1\" = -k ] && echo forgot >> \"$HOME/told\"\nexit 0\n";

    fn is_running(pid: &str) -> bool {
        std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
            .is_ok_and(|state| !state.contains(") Z "))
    }

    fn a_session(home: &Path) -> Arc<Session> {
        let sudo = home.join("sudo");
        std::fs::write(&sudo, SUDO).unwrap();
        std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        PRETEND.set(Some(home.to_path_buf()));
        let session = Arc::new(Session::open().unwrap());
        PRETEND.set(None);
        session
    }

    /// A command that never ends holds nothing up. The password is taken back,
    /// and what was left running stays.
    #[test]
    fn a_stuck_session_still_forgets_the_password() {
        for from_outside in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let session = a_session(home.path());
            let ask =
                "sleep 60 > /dev/null 2>&1 & echo $! > left; sleep 50 & echo $! > stuck; wait";
            let at_work = session.start(ask, home.path()).unwrap();
            let read = |name: &str| std::fs::read_to_string(home.path().join(name));
            while read("stuck").is_err() {
                std::thread::sleep(Duration::from_millis(10));
            }
            if from_outside {
                at_work.kill();
            }
            drop(at_work);
            drop(session);
            assert!(read("told").unwrap().contains("forgot"));
            for name in ["left", "stuck"] {
                let pid = read(name).unwrap();
                // SAFETY: started right here.
                let there = unsafe { libc::kill(pid.trim().parse().unwrap(), libc::SIGKILL) };
                assert!(from_outside || there == 0, "{name} is gone");
            }
        }
    }

    /// Whoever could give it an order would have what the password opens.
    #[test]
    fn nobody_else_gives_it_orders() {
        let home = tempfile::tempdir().unwrap();
        let session = a_session(home.path());
        let keeper = session.keeper.lock().unwrap().id();
        let socket = format!("/proc/{keeper}/fd/{}", keeper::SOCKET);
        // It takes its place a moment after it was started. By then it is
        // closed to everyone but the administrator, who can still see it.
        let begun = std::time::Instant::now();
        let nothing_there = || {
            let seen = std::fs::symlink_metadata(&socket);
            seen.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        while nothing_there() {
            assert!(begun.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
        let opened = std::fs::OpenOptions::new().write(true).open(&socket);
        assert!(opened.is_err());
        // What it starts doesn't have it either, and it is still well.
        let mut at_work = session
            .start("ls /proc/self/fd; echo $PPID", home.path())
            .unwrap();
        let mut all = String::new();
        let [mut out, ..] = at_work.pipes.take().unwrap();
        out.read_to_string(&mut all).unwrap();
        // `ls` itself has the folder open, as number 3.
        assert_eq!(all, format!("0\n1\n2\n3\n9\n{keeper}\n"));
        assert!(is_running(&keeper.to_string()));
    }
}
