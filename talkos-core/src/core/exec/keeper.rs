//! The first process of a session that commands share, and that `sudo`
//! remembers a password for.
//!
//! Whoever gets an order in here has what that password opens. So it is this
//! program itself, and not a shell: nothing else of the same person can look
//! into it, and its orders come over a socket, which has no name and which
//! nobody can open from outside. A pipe or a file could be opened, or changed
//! between writing and reading.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::lock;

/// What the program is started with to be the keeper of a session.
pub const KEEP: &str = "--keep-a-session";

/// Its end of the socket.
pub(super) const SOCKET: RawFd = 3;
/// Bash writes down here what it starts.
const TRACE: RawFd = 9;
/// While a command waits or works, the password would grow old.
const MADE_NEW: Duration = Duration::from_secs(4 * 60);
/// Longer than any command line there can be.
const LONGEST: usize = 4 * 1024 * 1024;

/// How to start this program as the keeper. Without it there are no sessions.
static STARTED_BY: OnceLock<(PathBuf, Vec<OsString>)> = OnceLock::new();

/// For a program whose `main` hands over to [`keep`] when it is started with
/// [`KEEP`].
pub fn can_keep() {
    // Also right after an update has replaced the file.
    is_started_by("/proc/self/exe".into(), vec![KEEP.into()]);
}

pub(super) fn is_started_by(program: PathBuf, arguments: Vec<OsString>) {
    let _ = STARTED_BY.set((program, arguments));
}

pub(super) fn command() -> Option<Command> {
    let (program, arguments) = STARTED_BY.get()?;
    let mut keeper = Command::new(program);
    keeper
        .args(arguments)
        .env_remove(crate::core::keys::IN_THE_ENVIRONMENT);
    for (name, _) in std::env::vars_os() {
        if slips_something_in(&name.to_string_lossy()) {
            keeper.env_remove(&name);
        }
    }
    let theirs = std::env::var("PATH").unwrap_or_default();
    // The programs of the computer come before those of a home folder.
    keeper
        .env("PATH", format!("{THE_COMPUTERS}:{theirs}"))
        .env("TERM", "dumb");
    Some(keeper)
}

const THE_COMPUTERS: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Names that make a program run something else before what it's there for.
fn slips_something_in(name: &str) -> bool {
    ["LD_", "BASH", "PYTHON", "PERL", "RUBY", "GCONV_", "SUDO_"]
        .iter()
        .any(|start| name.starts_with(start))
        || ["ENV", "IFS", "PS4", "SHELLOPTS", "CDPATH", "GLOBIGNORE"].contains(&name)
}

/// One more command for the session, with where its output goes.
pub(super) fn order(
    to: &UnixStream,
    line: &str,
    cwd: &Path,
    ends: [RawFd; 3],
    inside: bool,
) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let cwd = cwd.as_os_str().as_bytes();
    let mut all = Vec::with_capacity(8 + cwd.len() + line.len());
    for part in [cwd, line.as_bytes()] {
        let long = u32::try_from(part.len()).map_err(std::io::Error::other)?;
        all.extend_from_slice(&long.to_ne_bytes());
        all.extend_from_slice(part);
    }
    // What belongs together with the open files is one byte, so that it can't
    // be cut in two.
    let sign = if inside { ORDER_INSIDE } else { ORDER };
    send_files(to, ends, sign)?;
    (&mut &*to).write_all(&all)
}

/// Let the password go after so many seconds.
const LET_GO: u8 = b'u';
/// Is there a password that counts?
const IS_IT_OPEN: u8 = b'q';
const ORDER: u8 = b'o';
/// With the rules of [`super::lock`].
const ORDER_INSIDE: u8 = b'i';

/// Whatever is at work is finished first. What it starts after that is asked
/// for a password again.
pub(super) fn let_go_after(to: &UnixStream, seconds: u64) -> std::io::Result<()> {
    let mut all = [LET_GO; 9];
    all[1..].copy_from_slice(&seconds.to_ne_bytes());
    (&mut &*to).write_all(&all)
}

/// It says "open" or "shut".
pub(super) fn ask_if_open(to: &UnixStream) -> std::io::Result<()> {
    (&mut &*to).write_all(&[IS_IT_OPEN])
}

/// Goes on while the computer sleeps, and nobody can set it.
pub(super) fn since_the_start() -> Duration {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: plain system call on one local.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) };
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

const ROOM: usize = 64;

#[repr(align(8))]
struct Room([u8; ROOM]);

fn send_files(to: &UnixStream, files: [RawFd; 3], sign: u8) -> std::io::Result<()> {
    let mut byte = [sign];
    let mut part = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = Room([0; ROOM]);
    let size = std::mem::size_of_val(&files) as u32;
    // SAFETY: the message points at locals that outlive the call, and the room
    // for three descriptors is there.
    let sent = unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = libc::CMSG_SPACE(size) as _;
        let head = libc::CMSG_FIRSTHDR(&message);
        (*head).cmsg_level = libc::SOL_SOCKET;
        (*head).cmsg_type = libc::SCM_RIGHTS;
        (*head).cmsg_len = libc::CMSG_LEN(size) as _;
        std::ptr::copy_nonoverlapping(files.as_ptr(), libc::CMSG_DATA(head).cast(), files.len());
        libc::sendmsg(to.as_raw_fd(), &message, libc::MSG_NOSIGNAL)
    };
    match sent {
        1 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// The first byte, with the files that belong to an order. `None` when the
/// other end is gone.
fn receive(from: &UnixStream) -> std::io::Result<Option<(u8, Option<[OwnedFd; 3]>)>> {
    let mut byte = [0u8];
    let mut part = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = Room([0; ROOM]);
    let mut files: [RawFd; 3] = [-1; 3];
    // SAFETY: as above. The numbers are copied only when three came.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = ROOM as _;
        let got = libc::recvmsg(from.as_raw_fd(), &mut message, libc::MSG_CMSG_CLOEXEC);
        if got < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if got == 0 {
            return Ok(None);
        }
        if ![ORDER, ORDER_INSIDE].contains(&byte[0]) {
            return Ok(Some((byte[0], None)));
        }
        let head = libc::CMSG_FIRSTHDR(&message);
        let size = std::mem::size_of_val(&files) as u32;
        if head.is_null()
            || (*head).cmsg_type != libc::SCM_RIGHTS
            || (*head).cmsg_len as usize != libc::CMSG_LEN(size) as usize
        {
            return Err(std::io::Error::other("an order without its files"));
        }
        std::ptr::copy_nonoverlapping(
            libc::CMSG_DATA(head).cast(),
            files.as_mut_ptr(),
            files.len(),
        );
        let files = files.map(|fd| OwnedFd::from_raw_fd(fd));
        Ok(Some((byte[0], Some(files))))
    }
}

enum Said {
    Run(Order),
    LetGoAfter(u64),
    IsItOpen,
}

struct Order {
    line: OsString,
    cwd: PathBuf,
    ends: [OwnedFd; 3],
    inside: bool,
}

fn next_order(from: &UnixStream) -> std::io::Result<Option<Said>> {
    use std::os::unix::ffi::OsStringExt;
    let (inside, ends) = match receive(from)? {
        None => return Ok(None),
        Some((sign, Some(ends))) => (sign == ORDER_INSIDE, ends),
        Some((IS_IT_OPEN, _)) => return Ok(Some(Said::IsItOpen)),
        Some((LET_GO, _)) => {
            let mut seconds = [0u8; 8];
            (&mut &*from).read_exact(&mut seconds)?;
            return Ok(Some(Said::LetGoAfter(u64::from_ne_bytes(seconds))));
        }
        Some(_) => return Err(std::io::Error::other("nothing I know")),
    };
    let part = || -> std::io::Result<Vec<u8>> {
        let mut long = [0u8; 4];
        (&mut &*from).read_exact(&mut long)?;
        let long = u32::from_ne_bytes(long) as usize;
        if long > LONGEST {
            return Err(std::io::Error::other("too long"));
        }
        let mut text = vec![0; long];
        (&mut &*from).read_exact(&mut text)?;
        Ok(text)
    };
    let cwd = PathBuf::from(OsString::from_vec(part()?));
    let line = OsString::from_vec(part()?);
    Ok(Some(Said::Run(Order {
        line,
        cwd,
        ends,
        inside,
    })))
}

/// Make this process one that others can't look into, before it says that it's
/// there.
fn close_the_curtains() -> std::io::Result<()> {
    // SAFETY: plain system calls.
    unsafe {
        if libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) != 0
            || libc::fcntl(SOCKET, libc::F_SETFD, libc::FD_CLOEXEC) != 0
        {
            return Err(std::io::Error::last_os_error());
        }
        extern "C" fn nothing(_: libc::c_int) {}
        // Ctrl+C is for what it started. A handler is gone after exec, so that
        // gets it the usual way.
        libc::signal(
            libc::SIGINT,
            nothing as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
    Ok(())
}

/// Be the first in a session until whoever started it is done. Its terminal is
/// at 0, and the socket at 3.
pub fn keep() -> ! {
    let ended = close_the_curtains().and_then(|()| {
        // SAFETY: that is where the one who started this has put it, and
        // nothing else here knows of the number.
        let socket = unsafe { UnixStream::from_raw_fd(SOCKET) };
        keep_on(&socket)
    });
    std::process::exit(i32::from(ended.is_err()));
}

fn keep_on(socket: &UnixStream) -> std::io::Result<()> {
    let say = |text: String| (&mut &*socket).write_all(text.as_bytes());
    say("ready\n".into())?;
    let mut made_new = Instant::now();
    let mut making: Option<Child> = None;
    let mut at_work: Option<Child> = None;
    // Nothing to forget before the first command.
    let mut begun = false;
    let mut until: Option<Duration> = None;
    loop {
        if let Some(status) = at_work.as_mut().and_then(|c| c.try_wait().transpose()) {
            at_work = None;
            let code = status?
                .code()
                .map_or(String::new(), |code| code.to_string());
            say(format!("x {code}\n"))?;
        }
        if let Some(Ok(Some(_)) | Err(_)) = making.as_mut().map(Child::try_wait) {
            making = None;
        }
        if until.is_some_and(|until| since_the_start() >= until) {
            if begun {
                begun = false;
                forget();
            }
            if at_work.is_none() {
                return Ok(());
            }
        }
        if begun && making.is_none() && made_new.elapsed() >= MADE_NEW {
            made_new = Instant::now();
            making = sudo(&["-n", "-v"]).ok();
        }
        let wait = if at_work.is_some() || making.is_some() {
            4
        } else {
            2000
        };
        let mut looks = libc::pollfd {
            fd: socket.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: plain system call on one local.
        if unsafe { libc::poll(&mut looks, 1, wait) } <= 0 {
            continue;
        }
        let order = match next_order(socket).unwrap_or_default() {
            Some(Said::Run(order)) => order,
            Some(Said::LetGoAfter(seconds)) => {
                let at = since_the_start().saturating_add(Duration::from_secs(seconds));
                // It can only get shorter.
                until = Some(until.map_or(at, |until| until.min(at)));
                continue;
            }
            Some(Said::IsItOpen) => {
                let counts = begun
                    && sudo(&["-n", "-v"])
                        .and_then(|mut looks| looks.wait())
                        .is_ok_and(|status| status.success());
                say(if counts { "open\n" } else { "shut\n" }.into())?;
                continue;
            }
            // Whoever wanted something is gone, or is done. What still runs
            // goes on, and has nobody's password any more.
            None => {
                if begun {
                    forget();
                }
                return Ok(());
            }
        };
        if !begun {
            begun = true;
            made_new = Instant::now();
        }
        match start(order) {
            Ok(child) => {
                say(format!("p {}\n", child.id()))?;
                at_work = Some(child);
            }
            Err(e) => say(format!("n {}\n", e.to_string().replace('\n', " ")))?,
        }
    }
}

fn forget() {
    let _ = sudo(&["-k"]).and_then(|mut forgets| forgets.wait());
}

fn sudo(arguments: &[&str]) -> std::io::Result<Child> {
    Command::new("sudo")
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn start(order: Order) -> std::io::Result<Child> {
    let [out, err, trace] = order.ends;
    let mut bash = Command::new("bash");
    bash.args(["--noprofile", "--norc", "-o", "pipefail", "-c"])
        .arg(&order.line)
        .current_dir(&order.cwd)
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    let writes = trace.as_raw_fd();
    let rules = order.inside.then(|| lock::For::AModel.mine()).flatten();
    if rules.is_some() {
        bash.env(lock::OPEN_LINE.0, lock::OPEN_LINE.1);
    }
    // SAFETY: only a system call that is allowed between fork and exec, on a
    // descriptor that is open at that point.
    unsafe {
        bash.pre_exec(move || {
            // When it is that number already, dup2 does nothing and it would
            // close at the start of Bash.
            let kept = match writes {
                TRACE => libc::fcntl(TRACE, libc::F_SETFD, 0),
                _ => libc::dup2(writes, TRACE),
            };
            match kept {
                -1 => Err(std::io::Error::last_os_error()),
                _ => rules.as_deref().map_or(Ok(()), lock::enter),
            }
        });
    }
    bash.spawn()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const AS_A_KEEPER: &str = "TALKOS_TEST_KEEPS_A_SESSION";

    /// The tests are their own keeper: this one, started with a mark.
    pub fn set_up() {
        let me = std::env::current_exe().unwrap();
        let this = "core::exec::keeper::tests::keeps_a_session_when_told_to";
        is_started_by(
            me,
            ["--exact", this, "--nocapture"]
                .map(OsString::from)
                .to_vec(),
        );
    }

    pub fn mark(keeper: &mut Command) {
        keeper.env(AS_A_KEEPER, "1");
    }

    #[test]
    fn keeps_a_session_when_told_to() {
        if std::env::var_os(AS_A_KEEPER).is_some() {
            keep();
        }
    }

    #[test]
    fn nothing_is_slipped_in_by_a_name() {
        for name in [
            "LD_PRELOAD",
            "BASH_ENV",
            "BASH_FUNC_sudo%%",
            "PS4",
            "PYTHONPATH",
        ] {
            assert!(slips_something_in(name), "{name}");
        }
        for name in ["LANG", "HOME", "DISPLAY", "https_proxy", "XDG_RUNTIME_DIR"] {
            assert!(!slips_something_in(name), "{name}");
        }
    }
}
