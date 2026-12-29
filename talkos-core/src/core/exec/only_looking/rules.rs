//! What the kernel holds a look to, set up from inside the new process.
//!
//! Two of its tools work together. Landlock keeps every file as it is, and
//! everything outside of the command out of reach. A filter on system calls
//! brings each one that could change something to [`super::watch`] first, so
//! that nothing is refused without being noticed. Both go with the command
//! into everything it starts, and neither can be taken off again.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use libc::{c_long, sock_filter};

#[cfg(target_arch = "x86_64")]
pub(super) const ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
pub(super) const ARCH: u32 = 0xC000_00B7;

/// Newer calls than these are unknown here, so for a look there are none.
const NEWEST: u32 = 469;

/// They take what they do from memory, which can't be judged, or go around
/// this filter. Programs do without them where they are missing.
const MISSING: &[c_long] = &[
    libc::SYS_openat2,
    libc::SYS_clone3,
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
];

/// Newer than what the library has names for. The numbers are the same on
/// every kind of computer.
pub(super) const FCHMODAT2: c_long = 452;
pub(super) const SETXATTRAT: c_long = 463;
pub(super) const REMOVEXATTRAT: c_long = 466;
const OPEN_TREE_ATTR: c_long = 467;
pub(super) const FILE_SETATTR: c_long = 469;

/// Each of these is looked at before it goes on.
const WATCHED: &[c_long] = &[
    // Files, by name.
    libc::SYS_openat,
    libc::SYS_readlinkat,
    libc::SYS_mkdirat,
    libc::SYS_mknodat,
    libc::SYS_unlinkat,
    libc::SYS_renameat,
    libc::SYS_renameat2,
    libc::SYS_linkat,
    libc::SYS_symlinkat,
    libc::SYS_truncate,
    libc::SYS_open_by_handle_at,
    // What Landlock doesn't hold: whose a file is, who may use it and when it
    // was last touched.
    libc::SYS_fchmod,
    libc::SYS_fchmodat,
    FCHMODAT2,
    libc::SYS_fchown,
    libc::SYS_fchownat,
    libc::SYS_utimensat,
    libc::SYS_setxattr,
    libc::SYS_lsetxattr,
    libc::SYS_fsetxattr,
    libc::SYS_removexattr,
    libc::SYS_lremovexattr,
    libc::SYS_fremovexattr,
    SETXATTRAT,
    REMOVEXATTRAT,
    FILE_SETATTR,
    // Programs that get other rights, or go under rules of their own.
    libc::SYS_execve,
    libc::SYS_execveat,
    // Whoever could do it instead.
    libc::SYS_socket,
    libc::SYS_socketpair,
    libc::SYS_connect,
    libc::SYS_bind,
    // Other programs.
    libc::SYS_kill,
    libc::SYS_tkill,
    libc::SYS_tgkill,
    libc::SYS_rt_sigqueueinfo,
    libc::SYS_rt_tgsigqueueinfo,
    libc::SYS_pidfd_send_signal,
    libc::SYS_pidfd_getfd,
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_process_madvise,
    libc::SYS_process_mrelease,
    libc::SYS_setpriority,
    libc::SYS_ioprio_set,
    libc::SYS_prlimit64,
    libc::SYS_sched_setparam,
    libc::SYS_sched_setscheduler,
    libc::SYS_sched_setattr,
    libc::SYS_sched_setaffinity,
    libc::SYS_migrate_pages,
    libc::SYS_move_pages,
    // It would go on after the look.
    libc::SYS_setsid,
    // Memory that programs share.
    libc::SYS_shmget,
    libc::SYS_shmat,
    libc::SYS_shmctl,
    libc::SYS_semget,
    libc::SYS_semop,
    libc::SYS_semtimedop,
    libc::SYS_semctl,
    libc::SYS_msgget,
    libc::SYS_msgsnd,
    libc::SYS_msgrcv,
    libc::SYS_msgctl,
    libc::SYS_mq_open,
    libc::SYS_mq_unlink,
    // Keys, and the system itself.
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_keyctl,
    libc::SYS_mount,
    libc::SYS_umount2,
    libc::SYS_pivot_root,
    libc::SYS_chroot,
    libc::SYS_unshare,
    libc::SYS_setns,
    libc::SYS_open_tree,
    OPEN_TREE_ATTR,
    libc::SYS_move_mount,
    libc::SYS_fsopen,
    libc::SYS_fsconfig,
    libc::SYS_fsmount,
    libc::SYS_fspick,
    libc::SYS_mount_setattr,
    libc::SYS_quotactl,
    libc::SYS_quotactl_fd,
    libc::SYS_swapon,
    libc::SYS_swapoff,
    libc::SYS_reboot,
    libc::SYS_sethostname,
    libc::SYS_setdomainname,
    libc::SYS_settimeofday,
    libc::SYS_clock_settime,
    libc::SYS_acct,
    libc::SYS_vhangup,
    libc::SYS_init_module,
    libc::SYS_finit_module,
    libc::SYS_delete_module,
    libc::SYS_kexec_load,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_userfaultfd,
];

/// The older names of the same things.
#[cfg(target_arch = "x86_64")]
const WATCHED_TOO: &[c_long] = &[
    libc::SYS_open,
    libc::SYS_creat,
    libc::SYS_readlink,
    libc::SYS_mkdir,
    libc::SYS_mknod,
    libc::SYS_unlink,
    libc::SYS_rmdir,
    libc::SYS_rename,
    libc::SYS_link,
    libc::SYS_symlink,
    libc::SYS_chmod,
    libc::SYS_chown,
    libc::SYS_lchown,
    libc::SYS_utime,
    libc::SYS_utimes,
    libc::SYS_futimesat,
    libc::SYS_iopl,
    libc::SYS_ioperm,
    libc::SYS_kexec_file_load,
];
#[cfg(not(target_arch = "x86_64"))]
const WATCHED_TOO: &[c_long] = &[];

/// What asks a file, a terminal or a network card something. Some that change
/// a file work on one that is only open for reading, so the rest is stopped.
const ASKS: &[u32] = &[
    0x5401,      // TCGETS
    0x802c_542a, // TCGETS2
    0x5413,      // TIOCGWINSZ
    0x540f,      // TIOCGPGRP
    0x5429,      // TIOCGSID
    0x541b,      // FIONREAD
    0x5421,      // FIONBIO
    0x5450,      // FIONCLEX
    0x5451,      // FIOCLEX
    0x0002,      // FIGETBSZ
    0x8008_6601, // FS_IOC_GETFLAGS
    0x801c_581f, // FS_IOC_FSGETXATTR
    0xc020_660b, // FS_IOC_FIEMAP
    0x4004_9409, // FICLONE, onto a file that is open for writing
    0x4020_940d, // FICLONERANGE
    0x8910,      // SIOCGIFNAME
    0x8912,      // SIOCGIFCONF
    0x8913,      // SIOCGIFFLAGS
    0x8915,      // SIOCGIFADDR
    0x8917,      // SIOCGIFDSTADDR
    0x8919,      // SIOCGIFBRDADDR
    0x891b,      // SIOCGIFNETMASK
    0x8921,      // SIOCGIFMTU
    0x8927,      // SIOCGIFHWADDR
    0x8933,      // SIOCGIFINDEX
];

/// Who hears about something on an open file: that could be another program.
const TELLS: &[u32] = &[8, 10, 15];

const NAMESPACES: u32 = (libc::CLONE_NEWUSER
    | libc::CLONE_NEWNS
    | libc::CLONE_NEWPID
    | libc::CLONE_NEWNET
    | libc::CLONE_NEWIPC
    | libc::CLONE_NEWUTS
    | libc::CLONE_NEWCGROUP) as u32;

const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const IS: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const ABOVE: u16 = (libc::BPF_JMP | libc::BPF_JGT | libc::BPF_K) as u16;
const HAS: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;
const ENDS: u16 = (libc::BPF_RET | libc::BPF_K) as u16;

const GOES_ON: u32 = libc::SECCOMP_RET_ALLOW;
const IS_WATCHED: u32 = libc::SECCOMP_RET_USER_NOTIF;
const IS_MISSING: u32 = libc::SECCOMP_RET_ERRNO | libc::ENOSYS as u32;

/// Where these stand in what the filter gets to see.
const NUMBER: u32 = 0;
const KIND: u32 = 4;
/// The lower half of a value, which is all that the kernel takes of these.
const fn value(nth: u32) -> u32 {
    16 + 8 * nth
}

const fn one(code: u16, jt: u8, jf: u8, k: u32) -> sock_filter {
    sock_filter { code, jt, jf, k }
}

/// "If this, then it ends like that."
fn when(code: u16, k: u32, then: u32) -> [sock_filter; 2] {
    [one(code, 0, 1, k), one(ENDS, 0, 0, then)]
}

/// One call whose first or second value says what it does.
fn by_value(
    call: c_long,
    nth: u32,
    code: u16,
    some: &[u32],
    then: u32,
    or: u32,
) -> Vec<sock_filter> {
    let mut inside = vec![one(LOAD, 0, 0, value(nth))];
    inside.extend(some.iter().flat_map(|k| when(code, *k, then)));
    inside.push(one(ENDS, 0, 0, or));
    let over = u8::try_from(inside.len()).expect("a short list");
    let mut out = vec![one(IS, 0, over, call as u32)];
    out.extend(inside);
    out
}

pub(super) fn filter() -> Vec<sock_filter> {
    let mut out = vec![one(LOAD, 0, 0, KIND), one(IS, 1, 0, ARCH)];
    // A program for another kind of computer has other numbers.
    out.push(one(ENDS, 0, 0, IS_WATCHED));
    out.push(one(LOAD, 0, 0, NUMBER));
    // Here too: numbers that high are such a kind.
    out.extend(when(ABOVE, 0x3fff_ffff, IS_WATCHED));
    out.extend(when(ABOVE, NEWEST, IS_MISSING));
    let same = |calls: &[c_long], then| -> Vec<sock_filter> {
        let each = calls.iter().flat_map(|call| when(IS, *call as u32, then));
        each.collect()
    };
    out.extend(same(MISSING, IS_MISSING));
    out.extend(same(WATCHED, IS_WATCHED));
    out.extend(same(WATCHED_TOO, IS_WATCHED));
    out.extend(by_value(libc::SYS_ioctl, 1, IS, ASKS, GOES_ON, IS_WATCHED));
    out.extend(by_value(libc::SYS_fcntl, 1, IS, TELLS, IS_WATCHED, GOES_ON));
    let apart = &[NAMESPACES];
    out.extend(by_value(
        libc::SYS_clone,
        0,
        HAS,
        apart,
        IS_WATCHED,
        GOES_ON,
    ));
    out.push(one(ENDS, 0, 0, GOES_ON));
    out
}

#[repr(C)]
struct Handled {
    files: u64,
    network: u64,
    outside: u64,
}

#[repr(C, packed)]
struct Beneath {
    allowed: u64,
    folder: i32,
}

/// Everything that Landlock knows about changing files, from which version on.
const CHANGES: &[(i64, u64)] = &[
    // Writing, taking away, and making whatever kind of file.
    (1, 1 << 1 | 0x1ff0),
    // Linking and moving to another folder.
    (2, 1 << 13),
    // Cutting off.
    (3, 1 << 14),
    // Orders to a device.
    (5, 1 << 15),
];
/// Bringing something in from the network, and out to it.
const NETWORK: (i64, u64) = (4, 0b11);
/// Names of sockets that are no files, and signals.
const OUTSIDE: (i64, u64) = (6, 0b11);

/// Files that change nothing by being written to.
const NOWHERE: &[&str] = &["/dev/null", "/dev/zero", "/dev/full"];

fn known(since: (i64, u64), now: i64) -> u64 {
    if since.0 <= now {
        since.1
    } else {
        0
    }
}

/// `None` where this kernel has no Landlock.
fn folders(own: &Path) -> io::Result<OwnedFd> {
    let nothing = std::ptr::null::<u8>();
    // SAFETY: with nothing in it, this only asks for the version.
    let version = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, nothing, 0, 1) };
    if version < 1 {
        return Err(io::Error::last_os_error());
    }
    let handled = Handled {
        files: CHANGES.iter().map(|one| known(*one, version)).sum(),
        network: known(NETWORK, version),
        outside: known(OUTSIDE, version),
    };
    // Older kernels know a shorter form of it.
    let long: usize = match version {
        ..4 => 8,
        4..6 => 16,
        _ => 24,
    };
    // SAFETY: the kernel reads `long` bytes, and `handled` has them.
    let set = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &raw const handled,
            long,
            0,
        )
    };
    let set = whole(set)?;
    allow(&set, own, handled.files)?;
    for file in NOWHERE {
        allow(&set, Path::new(file), handled.files & (1 << 1 | 1 << 14))?;
    }
    Ok(set)
}

fn whole(fd: c_long) -> io::Result<OwnedFd> {
    match i32::try_from(fd) {
        // SAFETY: the kernel has just opened it, and nobody else has it.
        Ok(fd) if fd >= 0 => Ok(unsafe { OwnedFd::from_raw_fd(fd) }),
        _ => Err(io::Error::last_os_error()),
    }
}

fn allow(set: &OwnedFd, place: &Path, allowed: u64) -> io::Result<()> {
    let at: File = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_CLOEXEC)
        .open(place)?;
    let rule = Beneath {
        allowed,
        folder: at.as_raw_fd(),
    };
    const BENEATH: c_long = 1;
    // SAFETY: both are open, and the rule outlives the call.
    let done = unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            set.as_raw_fd(),
            BENEATH,
            &raw const rule,
            0,
        )
    };
    worked(done)
}

fn worked(done: c_long) -> io::Result<()> {
    match done {
        0.. => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// All that the new process needs to hold itself to it. It is made before,
/// because between fork and exec nothing may ask for memory.
pub(super) struct Rules {
    folders: OwnedFd,
    filter: Vec<sock_filter>,
    /// The folders that are closed to him, where the system holds those.
    paco: Option<CString>,
}

impl Rules {
    pub(super) fn new(own: &Path) -> io::Result<Self> {
        Ok(Self {
            folders: folders(own)?,
            filter: filter(),
            paco: crate::core::exec::lock::wanted_at_once(),
        })
    }

    /// For the new process, right before it becomes Bash. `tells` gets the
    /// other end of the filter, and who this is.
    pub(super) fn enter(&self, tells: RawFd) -> io::Result<()> {
        if let Some(rules) = &self.paco {
            crate::core::exec::lock::go_under(rules)?;
        }
        // SAFETY: plain system calls, on memory that was there before.
        unsafe {
            // Without a terminal nothing can be typed into one.
            worked(libc::setsid().into())?;
            give_up_rights()?;
            let set = self.folders.as_raw_fd();
            worked(libc::syscall(libc::SYS_landlock_restrict_self, set, 0))?;
            // Whatever is open here and not meant for it.
            let on_exec = libc::CLOSE_RANGE_CLOEXEC;
            worked(libc::syscall(libc::SYS_close_range, 3, u32::MAX, on_exec))?;
            let filter = libc::sock_fprog {
                len: self.filter.len() as u16,
                filter: self.filter.as_ptr().cast_mut(),
            };
            let listener = libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                libc::SECCOMP_FILTER_FLAG_NEW_LISTENER,
                &raw const filter,
            );
            worked(listener)?;
            hand_over(tells, listener as RawFd)
        }
    }
}

/// An administrator who looks has no more rights than anybody.
unsafe fn give_up_rights() -> io::Result<()> {
    const VERSION_3: u32 = 0x2008_0522;
    let who: [u32; 2] = [VERSION_3, 0];
    let none = [0u32; 6];
    // SAFETY: plain system calls on memory of the size that they expect.
    unsafe {
        let set = libc::PR_SET_NO_NEW_PRIVS;
        worked(libc::prctl(set, 1, 0, 0, 0).into())?;
        worked(libc::syscall(libc::SYS_capset, who.as_ptr(), none.as_ptr()))
    }
}

/// Room for one open file in a message, in line for the kernel.
#[repr(C, align(8))]
struct Room([u8; 32]);

/// `sendmsg` with the listener and the number of this process.
unsafe fn hand_over(to: RawFd, listener: RawFd) -> io::Result<()> {
    // SAFETY: every pointer is to something here that lives until the end,
    // and `Room` has space for one file.
    unsafe {
        let mut me = libc::getpid().to_ne_bytes();
        let mut room = Room([0; 32]);
        let mut part = libc::iovec {
            iov_base: me.as_mut_ptr().cast(),
            iov_len: me.len(),
        };
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = libc::CMSG_SPACE(4) as _;
        let head = libc::CMSG_FIRSTHDR(&raw const message);
        (*head).cmsg_level = libc::SOL_SOCKET;
        (*head).cmsg_type = libc::SCM_RIGHTS;
        (*head).cmsg_len = libc::CMSG_LEN(4) as _;
        libc::CMSG_DATA(head)
            .cast::<RawFd>()
            .write_unaligned(listener);
        worked(libc::sendmsg(to, &raw const message, 0) as c_long)
    }
}

/// The other side of it: the listener, and whose it is. `None` when no command
/// came to be.
pub(super) fn taken_over(from: RawFd) -> Option<(OwnedFd, i32)> {
    // SAFETY: as above. The file that comes is ours alone.
    unsafe {
        let mut who = [0u8; 4];
        let mut room = Room([0; 32]);
        let mut part = libc::iovec {
            iov_base: who.as_mut_ptr().cast(),
            iov_len: who.len(),
        };
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &raw mut part;
        message.msg_iovlen = 1;
        message.msg_control = room.0.as_mut_ptr().cast();
        message.msg_controllen = room.0.len() as _;
        if libc::recvmsg(from, &raw mut message, libc::MSG_CMSG_CLOEXEC) != 4 {
            return None;
        }
        let head = libc::CMSG_FIRSTHDR(&raw const message);
        if head.is_null() || (*head).cmsg_type != libc::SCM_RIGHTS {
            return None;
        }
        let fd = libc::CMSG_DATA(head).cast::<RawFd>().read_unaligned();
        Some((OwnedFd::from_raw_fd(fd), i32::from_ne_bytes(who)))
    }
}
