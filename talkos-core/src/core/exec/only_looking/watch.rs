//! Decides about each call that a look brings here.
//!
//! What only reads goes on, and so does what it writes into the folder that it
//! was given. At the first call that would change something else, or have
//! another program do it, the look is over: that call never happens, and it is
//! known which one it was.

use std::ffi::CStr;
use std::fs::FileType;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path, PathBuf};

use libc::{c_int, c_long, pid_t};

use super::super::runner::{Looked, MayRead, Reads};
use super::rules::{FCHMODAT2, FILE_SETATTR, REMOVEXATTRAT, SETXATTRAT};

/// What becomes of one call.
#[derive(Debug)]
enum Verdict {
    GoesOn,
    /// It gets this file, opened here. What its own words lead to could be
    /// another file by the time the kernel reads them.
    Gets(OwnedFd, c_int),
    /// It is told that it worked. Only for what nobody will ever see.
    Pretends,
    /// It fails, and that is no loss.
    Fails(c_int),
    /// The look ends here.
    Stops(String),
    /// So it does here, at a secret.
    Shuts(PathBuf),
}
use Verdict::{Fails, Gets, GoesOn, Pretends, Shuts, Stops};

pub(super) struct Watch<'a> {
    pub listener: OwnedFd,
    /// The session of the look, which everything in it belongs to.
    pub session: pid_t,
    /// It may write here.
    pub own: &'a Path,
    pub may: MayRead<'a>,
}

/// One call, as the kernel shows it.
struct Call {
    who: pid_t,
    number: c_long,
    with: [u64; 6],
}

/// Services that only tell who somebody is. Every program that prints a name
/// asks them, and reads a file instead when nobody answers.
const TELL_NAMES: &[&str] = &["/run/nscd/", "/var/run/nscd/", "/run/systemd/userdb/"];

/// Devices that can be read as often as anyone likes.
const DEVICES: &[&str] = &["null", "zero", "full", "random", "urandom"];

/// Programs that list what runs, with the terminal it belongs to.
const TELL_WHO_RUNS: &[&str] = &["ps", "top", "pgrep", "pidof", "w"];

/// Parts of another program that a look isn't shown, so it would tell less
/// than there is.
const NOT_SHOWN: &[&str] = &[
    "auxv",
    "cwd",
    "environ",
    "exe",
    "fd",
    "fdinfo",
    "io",
    "map_files",
    "maps",
    "mem",
    "ns",
    "numa_maps",
    "pagemap",
    "root",
    "smaps",
    "smaps_rollup",
    "stack",
    "syscall",
    "wchan",
];

/// Under the system's own rules these do their work under other ones, and a
/// look can't go there.
const RULES_OF_THEIR_OWN: &[&str] = &["systemctl", "apt", "apt-get", "dpkg"];

impl Watch<'_> {
    /// Decide about the next call. `Some` is what the look was stopped at. It
    /// is left without an answer then, so it is never carried out.
    pub(super) fn next(&self) -> Option<Looked> {
        // SAFETY: the kernel fills in the one and reads the other, both whole.
        unsafe {
            let mut asked: libc::seccomp_notif = std::mem::zeroed();
            let fd = self.listener.as_raw_fd();
            if libc::ioctl(fd, libc::SECCOMP_IOCTL_NOTIF_RECV, &raw mut asked) < 0 {
                return None;
            }
            let call = Call {
                who: asked.pid as pid_t,
                number: asked.data.nr.into(),
                with: asked.data.args,
            };
            let verdict = self.about(&call, asked.data.arch);
            let mut answer: libc::seccomp_notif_resp = std::mem::zeroed();
            answer.id = asked.id;
            match verdict {
                GoesOn => answer.flags = libc::SECCOMP_USER_NOTIF_FLAG_CONTINUE as u32,
                Pretends => {}
                Fails(why) => answer.error = -why,
                Gets(file, how) => match hand_over(fd, asked.id, &file, how) {
                    Ok(()) => return None,
                    Err(why) => answer.error = -why,
                },
                Stops(what) => return self.unless_gone(asked.id, Looked::StoppedAt(what)),
                Shuts(file) => return self.unless_gone(asked.id, Looked::Secret(file)),
            }
            libc::ioctl(fd, libc::SECCOMP_IOCTL_NOTIF_SEND, &raw const answer);
        }
        None
    }

    /// Whoever ended in between did nothing any more.
    fn unless_gone(&self, call: u64, looked: Looked) -> Option<Looked> {
        let fd = self.listener.as_raw_fd();
        // SAFETY: the kernel only reads the number.
        let is_there =
            unsafe { libc::ioctl(fd, libc::SECCOMP_IOCTL_NOTIF_ID_VALID, &raw const call) == 0 };
        is_there.then_some(looked)
    }

    fn about(&self, call: &Call, kind: u32) -> Verdict {
        if kind != super::rules::ARCH {
            return Stops("a program for another kind of computer".into());
        }
        self.decide(call)
            .unwrap_or_else(|e| Stops(format!("call {}: {e}", call.number)))
    }

    fn decide(&self, call: &Call) -> io::Result<Verdict> {
        let at = |nth: usize| call.with[nth];
        let (first, second) = (at(0) as c_int, at(1) as c_int);
        if let Some((folder, name, flags)) = opens(call) {
            return self.open(call, folder, name, flags);
        }
        if let Some(places) = makes_or_takes(call) {
            return self.change(call, &places);
        }
        if let Some((folder, name)) = dresses(call) {
            let place = call.place(folder, name)?;
            return Ok(match self.is_own(&place) {
                true => Pretends,
                false => Stops(shown(&place)),
            });
        }
        Ok(match call.number {
            libc::SYS_execve => self.start(&call.place(HERE, at(0))?),
            libc::SYS_execveat => self.start(&call.place(first, at(1))?),
            libc::SYS_socket => socket(first, second),
            libc::SYS_socketpair if goes_both_ways(second) => GoesOn,
            libc::SYS_connect => connect(&call.read(at(1), at(2) as usize)?),
            libc::SYS_bind if call.read(at(1), 2)? == NETLINK => GoesOn,
            // Signal 0 only asks whether it is there. The lock would say no.
            libc::SYS_kill if second == 0 && first > 0 => is_there(first),
            libc::SYS_kill if first == 0 || self.is_mine(first) => GoesOn,
            libc::SYS_tkill | libc::SYS_tgkill | libc::SYS_rt_sigqueueinfo
                if self.is_mine(first) =>
            {
                GoesOn
            }
            libc::SYS_prlimit64 if at(2) == 0 => GoesOn,
            libc::SYS_prlimit64
            | libc::SYS_sched_setparam
            | libc::SYS_sched_setscheduler
            | libc::SYS_sched_setattr
            | libc::SYS_sched_setaffinity
                if first == 0 || self.is_mine(first) =>
            {
                GoesOn
            }
            // The first value says that the second one is a program.
            libc::SYS_setpriority if first == 0 && (second == 0 || self.is_mine(second)) => GoesOn,
            libc::SYS_ioprio_set if first == 1 && (second == 0 || self.is_mine(second)) => GoesOn,
            libc::SYS_shmctl | libc::SYS_msgctl if ONLY_TELLS.contains(&(second & 0xff)) => GoesOn,
            libc::SYS_semctl if ONLY_TELLS.contains(&(at(2) as c_int & 0xff)) => GoesOn,
            number => Stops(format!("call {number}")),
        })
    }

    fn is_mine(&self, who: pid_t) -> bool {
        // SAFETY: plain system call.
        who > 0 && unsafe { libc::getsid(who) } == self.session
    }

    fn is_own(&self, place: &Path) -> bool {
        place.starts_with(self.own)
    }

    fn open(&self, call: &Call, folder: c_int, name: u64, flags: c_int) -> io::Result<Verdict> {
        let named = match call.place_as_written(folder, name) {
            // The folder went meanwhile, like that of a program that ended.
            Err(gone) if gone.kind() == io::ErrorKind::NotFound => {
                return Ok(Fails(libc::ENOENT));
            }
            named => named?,
        };
        // Bash and others look for their terminal when they start. Here is none.
        if named == Path::new("/dev/tty") {
            return Ok(Fails(libc::ENXIO));
        }
        let writes = flags & libc::O_ACCMODE != libc::O_RDONLY
            || flags & (libc::O_CREAT | libc::O_TRUNC) != 0
            || flags & libc::O_TMPFILE == libc::O_TMPFILE;
        if writes {
            let place = where_it_is(&named);
            let goes = self.is_own(&place) || goes_nowhere(&place) || is_a_pipe(&place);
            return Ok(if goes { GoesOn } else { Stops(shown(&place)) });
        }
        // Nothing can be read with one of these. Whatever is opened by way of it
        // comes here again. The kernel wouldn't hand it over either.
        let is_only_a_place = flags & libc::O_PATH != 0;
        Ok(match self.read(call, &named) {
            GoesOn if call.asks_for_a_file() && !is_only_a_place => {
                self.opened(call, &named, flags)
            }
            verdict => verdict,
        })
    }

    /// Opened here, and then looked at once more: a link on the way there can
    /// be changed at any time.
    fn opened(&self, call: &Call, named: &Path, flags: c_int) -> Verdict {
        use std::os::unix::ffi::OsStrExt;
        let Ok(name) = std::ffi::CString::new(named.as_os_str().as_bytes()) else {
            return Fails(libc::ENOENT);
        };
        // SAFETY: the name ends with a zero, and nobody else has the file yet.
        let file = unsafe {
            match libc::open(name.as_ptr(), flags | libc::O_CLOEXEC) {
                -1 => return Fails(last_error()),
                file => OwnedFd::from_raw_fd(file),
            }
        };
        let place = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()));
        let verdict = match place {
            // A pipe has no place, and it was found by its number.
            Ok(place) if !place.is_absolute() && is_a_pipe(named) => GoesOn,
            Ok(place) if place.is_absolute() => self.read(call, &place),
            _ => Fails(libc::EACCES),
        };
        match verdict {
            GoesOn => Gets(file, flags & libc::O_CLOEXEC),
            verdict => verdict,
        }
    }

    fn read(&self, call: &Call, named: &Path) -> Verdict {
        let is_straight = !named.components().any(|part| part == Component::ParentDir);
        // Libraries and the like: most of what a program opens.
        let of_the_system = ["/usr", "/lib", "/lib64"];
        if is_straight && of_the_system.iter().any(|own| named.starts_with(own)) {
            return GoesOn;
        }
        if is_a_pipe(named) {
            return GoesOn;
        }
        if let Ok(inside) = named.strip_prefix("/proc") {
            if self.is_hidden(inside) {
                // They ask it of everybody, wanted or not, and are used to a no.
                return match call.tells_who_runs() {
                    true => Fails(libc::EACCES),
                    false => Stops(shown(named)),
                };
            }
            // `/proc/self/cwd/a.txt` is a file like any other.
            let leads_on =
                |part: &std::ffi::OsStr| ["cwd", "root", "fd", ".."].iter().any(|p| part == *p);
            if !inside.iter().any(leads_on) {
                return GoesOn;
            }
        }
        let place = named.canonicalize().unwrap_or_else(|_| named.to_path_buf());
        let kind = place.metadata().map(|about| about.file_type());
        let odd = kind.is_ok_and(|kind| takes_by_reading(kind, &place));
        match (self.may)(&place) {
            _ if odd => Stops(shown(&place)),
            Reads::NoSecrets => Shuts(place),
            Reads::No => Fails(libc::EACCES),
            Reads::Yes => GoesOn,
        }
    }

    /// `1234/fd` of a program that isn't part of the look.
    fn is_hidden(&self, in_proc: &Path) -> bool {
        let parts: Vec<&str> = in_proc.iter().filter_map(|part| part.to_str()).collect();
        let who = parts.first().and_then(|who| who.parse().ok());
        who.is_some_and(|who| !self.is_mine(who))
            && parts.iter().skip(1).any(|part| NOT_SHOWN.contains(part))
    }

    fn change(&self, call: &Call, places: &[(c_int, u64)]) -> io::Result<Verdict> {
        for (folder, name) in places {
            // The last part itself is what is made or taken, link or not.
            let named = call.place_as_written(*folder, *name)?;
            let place = in_its_folder(&named);
            if !self.is_own(&place) || place == self.own {
                return Ok(match makes_a_folder(call) {
                    // The kernel would say the same, and nothing would change.
                    true if place.is_dir() => Fails(libc::EEXIST),
                    // A place for settings that nobody made. They do without.
                    true if call.tells_who_runs() => Fails(libc::EACCES),
                    _ => Stops(shown(&place)),
                });
            }
        }
        Ok(GoesOn)
    }

    /// A program that starts with other rights than the look has can't do its
    /// work in here, and would say something that isn't so.
    fn start(&self, program: &Path) -> Verdict {
        let place = where_it_is(program);
        let mode = place.metadata().map_or(0, |about| about.mode());
        let name = place.file_name().and_then(|name| name.to_str());
        let goes_under_others = crate::core::exec::lock::holds()
            && name.is_some_and(|name| RULES_OF_THEIR_OWN.contains(&name));
        match mode & (libc::S_ISUID | libc::S_ISGID) != 0 || goes_under_others {
            true => Stops(shown(&place)),
            false => GoesOn,
        }
    }
}

/// Puts the file into the hands of who asked, as the answer to that call.
fn hand_over(watch: c_int, id: u64, file: &OwnedFd, how: c_int) -> Result<(), c_int> {
    let hands = libc::seccomp_notif_addfd {
        id,
        flags: libc::SECCOMP_ADDFD_FLAG_SEND as u32,
        srcfd: file.as_raw_fd() as u32,
        newfd: 0,
        newfd_flags: how as u32,
    };
    // SAFETY: the kernel only reads it.
    match unsafe { libc::ioctl(watch, libc::SECCOMP_IOCTL_NOTIF_ADDFD, &raw const hands) } {
        -1 => Err(last_error()),
        _ => Ok(()),
    }
}

fn last_error() -> c_int {
    io::Error::last_os_error()
        .raw_os_error()
        .unwrap_or(libc::EACCES)
}

const HERE: c_int = libc::AT_FDCWD;
const NETLINK: [u8; 2] = (libc::AF_NETLINK as u16).to_ne_bytes();
/// Of shared memory and the like, what only says how it is.
const ONLY_TELLS: &[c_int] = &[2, 3, 13, 14, 15, 18, 19, 20];

/// Which file it opens, and how.
fn opens(call: &Call) -> Option<(c_int, u64, c_int)> {
    let [first, second, third, ..] = call.with;
    match call.number {
        libc::SYS_openat => Some((first as c_int, second, third as c_int)),
        libc::SYS_readlinkat => Some((first as c_int, second, libc::O_RDONLY)),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_open => Some((HERE, first, second as c_int)),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_creat => Some((HERE, first, libc::O_WRONLY | libc::O_CREAT)),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_readlink => Some((HERE, first, libc::O_RDONLY)),
        _ => None,
    }
}

fn makes_a_folder(call: &Call) -> bool {
    #[cfg(target_arch = "x86_64")]
    if call.number == libc::SYS_mkdir {
        return true;
    }
    call.number == libc::SYS_mkdirat
}

/// The names that it makes, takes away or cuts off. Landlock holds these too.
fn makes_or_takes(call: &Call) -> Option<Vec<(c_int, u64)>> {
    let [first, second, third, fourth, ..] = call.with;
    match call.number {
        libc::SYS_mkdirat | libc::SYS_mknodat | libc::SYS_unlinkat => {
            Some(vec![(first as c_int, second)])
        }
        libc::SYS_renameat | libc::SYS_renameat2 | libc::SYS_linkat => {
            Some(vec![(first as c_int, second), (third as c_int, fourth)])
        }
        libc::SYS_symlinkat => Some(vec![(second as c_int, third)]),
        libc::SYS_truncate => Some(vec![(HERE, first)]),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_mkdir | libc::SYS_mknod | libc::SYS_unlink | libc::SYS_rmdir => {
            Some(vec![(HERE, first)])
        }
        #[cfg(target_arch = "x86_64")]
        libc::SYS_rename | libc::SYS_link => Some(vec![(HERE, first), (HERE, second)]),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_symlink => Some(vec![(HERE, second)]),
        _ => None,
    }
}

/// The file whose owner, rights, dates or notes it changes. Landlock doesn't
/// hold these, so none of them ever really happens. A name that is missing
/// means the open file itself.
fn dresses(call: &Call) -> Option<(c_int, u64)> {
    let [first, second, ..] = call.with;
    match call.number {
        libc::SYS_fchmodat
        | FCHMODAT2
        | libc::SYS_fchownat
        | libc::SYS_utimensat
        | SETXATTRAT
        | REMOVEXATTRAT
        | FILE_SETATTR => Some((first as c_int, second)),
        libc::SYS_fchmod | libc::SYS_fchown | libc::SYS_fsetxattr | libc::SYS_fremovexattr => {
            Some((first as c_int, 0))
        }
        libc::SYS_setxattr
        | libc::SYS_lsetxattr
        | libc::SYS_removexattr
        | libc::SYS_lremovexattr => Some((HERE, first)),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_futimesat => Some((first as c_int, second)),
        #[cfg(target_arch = "x86_64")]
        libc::SYS_chmod
        | libc::SYS_chown
        | libc::SYS_lchown
        | libc::SYS_utime
        | libc::SYS_utimes => Some((HERE, first)),
        _ => None,
    }
}

fn is_there(who: pid_t) -> Verdict {
    // SAFETY: plain system call that sends nothing.
    match unsafe { libc::kill(who, 0) } {
        0 => Pretends,
        _ => Fails(last_error()),
    }
}

/// No datagrams: those can be sent to anyone without connecting first.
fn goes_both_ways(kind: c_int) -> bool {
    [libc::SOCK_STREAM, libc::SOCK_SEQPACKET].contains(&(kind & 0xf))
}

/// Asking the kernel about the network changes nothing, and connecting to a
/// program on this computer has a look of its own.
fn socket(family: c_int, kind: c_int) -> Verdict {
    match family {
        libc::AF_UNIX if goes_both_ways(kind) => GoesOn,
        libc::AF_NETLINK => GoesOn,
        family => Stops(format!("a connection (kind {family})")),
    }
}

/// Never goes on: what stands in memory could be another address by then.
fn connect(address: &[u8]) -> Verdict {
    let name = address.get(2..).unwrap_or_default();
    let name = String::from_utf8_lossy(name);
    let name = name.trim_matches('\0');
    match TELL_NAMES.iter().any(|start| name.starts_with(start)) {
        true => Fails(libc::ECONNREFUSED),
        false => Stops(format!("a connection to {name}")),
    }
}

/// Reading from these takes something away from who waits for it, or does
/// something to a device.
fn takes_by_reading(kind: FileType, place: &Path) -> bool {
    let harmless = || {
        place
            .strip_prefix("/dev")
            .is_ok_and(|name| DEVICES.iter().any(|known| name == Path::new(known)))
    };
    kind.is_fifo() || kind.is_block_device() || kind.is_char_device() && !harmless()
}

fn goes_nowhere(place: &Path) -> bool {
    ["/dev/null", "/dev/zero", "/dev/full"]
        .iter()
        .any(|known| place == Path::new(known))
}

/// `/proc/12/fd/1`, as [`where_it_is`] leaves it when that is no file.
fn is_a_pipe(place: &Path) -> bool {
    let is_open = place.parent().is_some_and(|folder| folder.ends_with("fd"));
    let leads = || std::fs::read_link(place).ok();
    let kind = |to: PathBuf| to.to_str().is_some_and(|to| to.starts_with("pipe:["));
    place.starts_with("/proc") && is_open && leads().is_some_and(kind)
}

/// Its real place, every link followed. What isn't there yet is in a folder
/// that is.
fn where_it_is(named: &Path) -> PathBuf {
    if let Ok(place) = named.canonicalize() {
        return place;
    }
    // A link that leads to where nothing is yet makes something there.
    let mut place = in_its_folder(named);
    for _ in 0..MOST_LINKS {
        match std::fs::read_link(&place) {
            Ok(to) if !place.starts_with("/proc") => {
                place = in_its_folder(&place.with_file_name("").join(to));
            }
            _ => break,
        }
    }
    place
}

/// The kernel follows no more than these.
const MOST_LINKS: usize = 40;

/// With the last part as it is written.
fn in_its_folder(named: &Path) -> PathBuf {
    let plain = matches!(named.components().next_back(), Some(Component::Normal(_)));
    let folder = named.parent().and_then(|folder| folder.canonicalize().ok());
    match (folder, named.file_name()) {
        (Some(folder), Some(name)) if plain => folder.join(name),
        // Nothing can be made in a folder that isn't there.
        _ => named.to_path_buf(),
    }
}

fn shown(place: &Path) -> String {
    place.display().to_string()
}

impl Call {
    /// And not only for where a link leads.
    fn asks_for_a_file(&self) -> bool {
        match self.number {
            libc::SYS_readlinkat => false,
            #[cfg(target_arch = "x86_64")]
            libc::SYS_readlink => false,
            _ => true,
        }
    }

    fn tells_who_runs(&self) -> bool {
        let is = std::fs::read_to_string(format!("/proc/{}/comm", self.who));
        is.is_ok_and(|is| TELL_WHO_RUNS.contains(&is.trim_end()))
    }

    /// From the memory of the one who called.
    fn read(&self, from: u64, most: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0u8; most.min(LONGEST)];
        let into = libc::iovec {
            iov_base: bytes.as_mut_ptr().cast(),
            iov_len: bytes.len(),
        };
        let theirs = libc::iovec {
            iov_base: from as *mut _,
            iov_len: bytes.len(),
        };
        // SAFETY: it writes at most the length of `bytes` into it.
        let got = unsafe {
            libc::process_vm_readv(self.who, &raw const into, 1, &raw const theirs, 1, 0)
        };
        match usize::try_from(got) {
            Ok(got) => {
                bytes.truncate(got);
                Ok(bytes)
            }
            Err(_) => Err(io::Error::last_os_error()),
        }
    }

    /// A text that ends with a zero. The page behind it may not be there.
    fn text(&self, from: u64) -> io::Result<Vec<u8>> {
        const PAGE: u64 = 4096;
        let mut all = Vec::new();
        while all.len() < LONGEST {
            let at = from + all.len() as u64;
            all.extend(self.read(at, (PAGE - at % PAGE) as usize)?);
            if let Ok(text) = CStr::from_bytes_until_nul(&all) {
                return Ok(text.to_bytes().to_vec());
            }
        }
        Err(io::ErrorKind::InvalidInput.into())
    }

    /// The name that a call was given, as a whole path.
    fn place_as_written(&self, folder: c_int, name: u64) -> io::Result<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let text = match name {
            0 => Vec::new(),
            name => self.text(name)?,
        };
        let name = PathBuf::from(std::ffi::OsString::from_vec(text));
        if name.is_absolute() {
            return Ok(self.in_their_words(&name));
        }
        let base = match folder {
            HERE => format!("/proc/{}/cwd", self.who),
            folder => format!("/proc/{}/fd/{folder}", self.who),
        };
        if name.as_os_str().is_empty() && folder != HERE {
            // A pipe has no place of its own.
            return Ok(std::fs::read_link(&base)
                .ok()
                .filter(|to| to.is_absolute())
                .unwrap_or_else(|| base.into()));
        }
        Ok(std::fs::read_link(base)?.join(name))
    }

    fn place(&self, folder: c_int, name: u64) -> io::Result<PathBuf> {
        Ok(where_it_is(&self.place_as_written(folder, name)?))
    }

    /// `/proc/self` is somebody else for whoever asks from here.
    fn in_their_words(&self, name: &Path) -> PathBuf {
        let own = format!("/proc/{}", self.who);
        let open = format!("{own}/fd");
        for (short, long) in [
            ("/proc/self", own.as_str()),
            ("/proc/thread-self", &own),
            ("/dev/fd", &open),
            ("/dev/stdin", &format!("{open}/0")),
            ("/dev/stdout", &format!("{open}/1")),
            ("/dev/stderr", &format!("{open}/2")),
        ] {
            if let Ok(rest) = name.strip_prefix(short) {
                return match rest.as_os_str().is_empty() {
                    true => long.into(),
                    false => Path::new(long).join(rest),
                };
            }
        }
        name.to_path_buf()
    }
}

/// The longest name of a file.
const LONGEST: usize = 4096;
