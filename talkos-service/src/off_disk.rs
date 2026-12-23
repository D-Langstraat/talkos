//! Keeps what is only in memory from reaching the disk by another way.
//!
//! Memory gets onto a disk by itself in two ways: when it runs short, Linux
//! moves some of it to the swap file, and when a program crashes, a report
//! holds a copy of what it had in memory. While a private chat is going on,
//! neither may happen to the programs that hold its words.

use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

const GROUPS: &str = "/sys/fs/cgroup";
const LIMIT: &str = "memory.swap.max";

/// The groups of programs that may not be swapped out right now, and what
/// their limit was before.
#[derive(Default)]
pub struct OffDisk {
    before: HashMap<PathBuf, String>,
    on: bool,
}

impl OffDisk {
    /// Called after every request, with whoever made it.
    pub fn set(&mut self, private: bool, who: Option<i32>) {
        if private {
            self.on = true;
            no_crash_report(true);
            let own = group_of(std::process::id() as i32);
            // The model runs next to us, when it is one we put there.
            let model = own
                .as_ref()
                .and_then(|own| own.parent())
                .map(|beside| beside.join("talkos-ollama.service"));
            let window = who.and_then(group_of);
            for group in [own, model, window].into_iter().flatten() {
                self.hold(&group);
            }
        } else if std::mem::take(&mut self.on) {
            for (group, limit) in self.before.drain() {
                let _ = std::fs::write(group.join(LIMIT), limit);
            }
            no_crash_report(false);
        }
    }

    fn hold(&mut self, group: &Path) {
        if self.before.contains_key(group) {
            return;
        }
        let file = group.join(LIMIT);
        let Ok(limit) = std::fs::read_to_string(&file) else {
            return;
        };
        // Refused for a group that isn't the user's own, like that of a
        // program installed for the whole computer.
        if std::fs::write(&file, "0").is_ok() {
            self.before.insert(group.to_path_buf(), limit);
        }
    }
}

impl Drop for OffDisk {
    fn drop(&mut self) {
        self.set(false, None);
    }
}

fn group_of(process: i32) -> Option<PathBuf> {
    let groups = std::fs::read_to_string(format!("/proc/{process}/cgroup")).ok()?;
    group_in(&groups)
}

fn group_in(groups: &str) -> Option<PathBuf> {
    let path = groups.lines().find_map(|line| line.strip_prefix("0::/"))?;
    (!path.is_empty()).then(|| Path::new(GROUPS).join(path))
}

/// A crash report would hold a copy of all that is in memory.
pub fn no_crash_report(on: bool) {
    let dumpable: libc::c_ulong = if on { 0 } else { 1 };
    // SAFETY: takes numbers only, and changes nothing but this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, dumpable, 0, 0, 0);
    }
}

/// The program at the other end of the line.
pub fn who_is(stream: &UnixStream) -> Option<i32> {
    let mut who = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `who` is as big as `size` says and lives until the call returns.
    let found = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            std::ptr::from_mut(&mut who).cast(),
            &mut size,
        )
    };
    (found == 0 && who.pid > 0).then_some(who.pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_set_once_and_put_back() {
        let group = tempfile::tempdir().unwrap();
        let file = group.path().join(LIMIT);
        std::fs::write(&file, "max\n").unwrap();
        let mut off_disk = OffDisk::default();
        off_disk.on = true;
        off_disk.hold(group.path());
        off_disk.hold(group.path());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "0");
        off_disk.set(false, None);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "max\n");
    }

    #[test]
    fn the_group_of_a_program_is_found() {
        let text = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/talkosd.service\n";
        let group = group_in(text).unwrap();
        assert!(group.ends_with("app.slice/talkosd.service"));
        assert_eq!(group_in("0::/\n"), None);
        assert_eq!(group_in("5:cpu:/x\n"), None);
    }

    #[test]
    fn the_other_end_of_a_line_has_a_name() {
        let (one, _other) = UnixStream::pair().unwrap();
        assert_eq!(who_is(&one), Some(std::process::id() as i32));
    }
}
