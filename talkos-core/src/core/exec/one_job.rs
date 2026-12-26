//! One yes is one job, and one job asks for the password once.
//!
//! `sudo` remembers who typed it for one terminal and one session, and each
//! command here gets a terminal of its own. So the commands of a job that need
//! `sudo` run one after the other in a session that they share, which is there
//! from the first of them to the end of the job. The password itself is kept
//! nowhere. When the job is over, `sudo` is told to forget it, so nothing that
//! goes on afterwards can use it.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use super::answers::{From as Source, Screen, Terminal};
use crate::core::paths;

thread_local! {
    static DEEP: Cell<usize> = const { Cell::new(0) };
    static SESSION: RefCell<Option<Arc<Session>>> = const { RefCell::new(None) };
    static WHAT_FOR: RefCell<Option<String>> = const { RefCell::new(None) };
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

/// The session that this command shares with the rest of its job. `None` for
/// one that doesn't need it.
pub(super) fn session_for(command: &str) -> Option<Arc<Session>> {
    let needs = command
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .any(|word| word == "sudo");
    if !needs || DEEP.get() == 0 {
        return None;
    }
    SESSION.with_borrow_mut(|session| {
        if session.as_ref().is_none_or(|s| !s.is_there()) {
            *session = Session::open()
                .inspect_err(|e| log::warn!("a job without a session of its own: {e}"))
                .ok()
                .map(Arc::new);
        }
        session.clone()
    })
}

/// The first in the session. It starts one command after the other, says how
/// each ended, and takes back the password at the end. Ctrl+C is for what it
/// started. While it waits for that, the password would grow old, so it's
/// made new now and then.
const KEEPER: &str = r#"
trap : INT
fresh=
while :; do
  IFS= read -r -u 8 dir || { [ $? -gt 128 ] && continue; break; }
  [ "$dir" = quit ] && break
  if [ -z "$fresh" ]; then
    # Told to end, or left alone, it takes the password back and goes.
    ( trap - INT; exec 7>&- 8<&-
      ends() { sudo -k; exit; }
      trap ends TERM
      count=0
      while sleep 2 & wait $!; do
        kill -0 $$ || ends
        count=$((count + 1))
        [ $((count % 120)) = 0 ] && sudo -n -v
      done ) >/dev/null 2>&1 &
    fresh=$!
    echo "$fresh" > "${dir%/*}/fresh"
  fi
  ( echo "p $BASHPID" >&7; exec 7>&- 8<&-
    trap - INT
    # Each waits for its reader, who begins once the number is there.
    exec > "$dir/out" 2> "$dir/err" 9> "$dir/trace"
    cd -- "$(cat "$dir/cwd")" && exec bash --noprofile --norc -o pipefail -c "$(cat "$dir/run")"
  )
  echo "x $?" >&7
done
[ -n "$fresh" ] && kill "$fresh" 2>/dev/null
sudo -k 2>/dev/null
"#;

pub(super) struct Session {
    keeper: Mutex<Child>,
    pub terminal: Terminal,
    orders: Mutex<File>,
    news: Mutex<mpsc::Receiver<String>>,
    folder: PathBuf,
    /// Where it shows what a program writes past its output.
    shows: Arc<Mutex<Option<Arc<Mutex<Screen>>>>>,
    count: AtomicU64,
}

fn private_folder() -> std::io::Result<PathBuf> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("job-{}-{number}", std::process::id());
    let place = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let place = place
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let folder = place.join("talkos-jobs").join(name);
    if let Some(all) = folder.parent() {
        paths::create_private_dir(all)?;
    }
    paths::create_private_dir(&folder)?;
    Ok(folder)
}

impl Session {
    fn open() -> std::io::Result<Self> {
        let (terminal, theirs) = Terminal::open()?;
        let (reads_orders, orders) = std::io::pipe()?;
        let (news, writes_news) = std::io::pipe()?;
        let folder = private_folder()?;
        let mut bash = Command::new("bash");
        bash.args(["--noprofile", "--norc", "-c", KEEPER])
            .stdin(Stdio::from(theirs))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env("TERM", "dumb");
        #[cfg(test)]
        if let Some(home) = PRETEND.with_borrow(Clone::clone) {
            let path = std::env::var("PATH").unwrap_or_default();
            bash.env("HOME", &home)
                .env("PATH", format!("{}:{path}", home.display()));
        }
        let (orders_fd, news_fd) = (reads_orders.as_raw_fd(), writes_news.as_raw_fd());
        // SAFETY: only system calls that are allowed between fork and exec, on
        // descriptors that are open at that point.
        unsafe {
            bash.pre_exec(move || {
                let failed = std::io::Error::last_os_error;
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                    return Err(failed());
                }
                // What a command leaves running goes on after the session.
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                // Above both numbers first, so that neither covers the other.
                let orders = libc::fcntl(orders_fd, libc::F_DUPFD, 20);
                let news = libc::fcntl(news_fd, libc::F_DUPFD, 20);
                if orders < 0 || news < 0 || libc::dup2(orders, 8) < 0 || libc::dup2(news, 7) < 0 {
                    return Err(failed());
                }
                libc::close(orders);
                libc::close(news);
                Ok(())
            });
        }
        let keeper = bash.spawn()?;
        drop(bash);
        drop((reads_orders, writes_news));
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
        Ok(Self {
            keeper: Mutex::new(keeper),
            terminal,
            orders: Mutex::new(File::from(OwnedFd::from(orders))),
            news: Mutex::new(told),
            folder,
            shows,
            count: AtomicU64::new(0),
        })
    }

    pub fn show(&self, screen: Option<Arc<Mutex<Screen>>>) {
        *self.shows.lock().unwrap_or_else(|e| e.into_inner()) = screen;
    }

    fn is_there(&self) -> bool {
        let mut keeper = self.keeper.lock().unwrap_or_else(|e| e.into_inner());
        matches!(keeper.try_wait(), Ok(None))
    }

    /// Start one more command in it.
    pub fn start(self: &Arc<Self>, command: &str, cwd: &Path) -> std::io::Result<Started> {
        let number = self.count.fetch_add(1, Ordering::Relaxed);
        let folder = self.folder.join(number.to_string());
        paths::create_private_dir(&folder)?;
        std::fs::write(folder.join("run"), command)?;
        std::fs::write(folder.join("cwd"), cwd.to_string_lossy().as_bytes())?;
        let ends = ["out", "err", "trace"].map(|name| folder.join(name));
        for end in &ends {
            let name = std::ffi::CString::new(end.to_string_lossy().as_bytes())?;
            // SAFETY: plain system call on a path that lives until it's back.
            if unsafe { libc::mkfifo(name.as_ptr(), 0o600) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        {
            let mut orders = self.orders.lock().unwrap_or_else(|e| e.into_inner());
            writeln!(orders, "{}", folder.display())?;
        }
        let news = self.news.lock().unwrap_or_else(|e| e.into_inner());
        let first = news.recv_timeout(Duration::from_secs(5));
        drop(news);
        let pid = first
            .ok()
            .and_then(|line| line.strip_prefix("p ")?.parse().ok())
            .ok_or_else(|| std::io::Error::other("the session says nothing"));
        Ok(Started {
            pid: pid?,
            session: Arc::clone(self),
            pipes: ends.map(Late::new),
            folder,
        })
    }
}

impl Session {
    /// The session is about to be ended from outside. What keeps the password
    /// fresh goes first and takes it back, as long as the session that it is
    /// for is still there. What a command left running on purpose stays.
    fn forget_the_password(&self) {
        let fresh = std::fs::read_to_string(self.folder.join("fresh")).ok();
        let Some(pid) = fresh.and_then(|text| text.trim().parse::<i32>().ok()) else {
            return;
        };
        // SAFETY: plain system calls. It is a child of the keeper, which is
        // still there, so the number is its own.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(1) {
            // Gone, or only waiting to be noticed by the keeper.
            let state = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            if state.is_empty() || state.contains(") Z ") {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(orders) = self.orders.get_mut() {
            let _ = writeln!(orders, "quit");
        }
        let keeper = self.keeper.get_mut().unwrap_or_else(|e| e.into_inner());
        let since = Instant::now();
        let mut stuck = false;
        while matches!(keeper.try_wait(), Ok(None)) {
            if since.elapsed() > Duration::from_secs(3) {
                stuck = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if stuck {
            self.forget_the_password();
            let keeper = self.keeper.get_mut().unwrap_or_else(|e| e.into_inner());
            let _ = keeper.kill();
            let _ = keeper.wait();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A command at work in the session.
pub(super) struct Started {
    pub pid: u32,
    session: Arc<Session>,
    /// Its output, its errors, and what Bash started.
    pub pipes: [Late; 3],
    folder: PathBuf,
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
        self.session.forget_the_password();
        let mut keeper = self
            .session
            .keeper
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // SAFETY: plain system call. The keeper leads the group and hasn't
        // been waited for, so the number still belongs to it.
        unsafe {
            libc::kill(-(keeper.id() as i32), libc::SIGKILL);
        }
        let _ = keeper.wait();
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A pipe with a name, opened when it is read. That waits for the other end.
pub(super) enum Late {
    Named(PathBuf),
    Open(File),
}

impl Late {
    fn new(path: PathBuf) -> Self {
        Self::Named(path)
    }

    pub fn take(&mut self) -> Self {
        std::mem::replace(self, Self::Named(PathBuf::new()))
    }
}

impl Read for Late {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if let Self::Named(path) = self {
            *self = Self::Open(File::open(path)?);
        }
        match self {
            Self::Open(file) => file.read(buffer),
            Self::Named(_) => Ok(0),
        }
    }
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

    /// A command that never ends holds the session up. It is ended all the
    /// same, the password is taken back, and what was left running stays.
    #[test]
    fn a_stuck_session_still_forgets_the_password() {
        for ends_by_itself in [true, false] {
            let home = tempfile::tempdir().unwrap();
            let sudo = home.path().join("sudo");
            std::fs::write(&sudo, SUDO).unwrap();
            std::fs::set_permissions(&sudo, std::fs::Permissions::from_mode(0o755)).unwrap();
            PRETEND.set(Some(home.path().to_path_buf()));
            let session = Arc::new(Session::open().unwrap());
            let ask =
                "sleep 60 > /dev/null 2>&1 & echo $! > left; sleep 50 & echo $! > stuck; wait";
            let mut at_work = session.start(ask, home.path()).unwrap();
            // It begins when someone reads.
            let readers = [0, 1, 2]
                .map(|n| Late::take(&mut at_work.pipes[n]))
                .map(|mut pipe| {
                    std::thread::spawn(move || {
                        let mut all = String::new();
                        let _ = pipe.read_to_string(&mut all);
                    })
                });
            let read = |name: &str| std::fs::read_to_string(home.path().join(name));
            while read("stuck").is_err() {
                std::thread::sleep(Duration::from_millis(10));
            }
            let fresh = std::fs::read_to_string(session.folder.join("fresh")).unwrap();
            assert!(is_running(&fresh));
            if ends_by_itself {
                // The keeper goes without a word: the other one notices.
                let mut keeper = session.keeper.lock().unwrap();
                keeper.kill().unwrap();
                keeper.wait().unwrap();
            }
            drop(at_work);
            drop(session);
            let since = Instant::now();
            while is_running(&fresh) && since.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!is_running(&fresh), "it goes on for ever");
            assert!(read("told").unwrap().contains("forgot"));
            let left = read("left").unwrap();
            assert!(is_running(&left), "left running on purpose");
            for name in ["left", "stuck"] {
                let pid: i32 = read(name).unwrap().trim().parse().unwrap();
                // SAFETY: started right here.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
            for reader in readers {
                let _ = reader.join();
            }
        }
        PRETEND.set(None);
    }
}
