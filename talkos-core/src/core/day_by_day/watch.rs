// ============================================================================
// File: talkos-core/src/core/day_by_day/watch.rs
// Module: Day by Day: Watch
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Waits until a setting of the desktop changes. The service uses it so that
// the record knows the moment of a change.
//
//   - How: the desktop keeps all its settings in one file and replaces that
//     file at each change. The kernel tells us about it (inotify), so
//     nothing has to look again and again.
//   - Several changes in a short time count as one.
//   - Limit: it says that something changed, not what. The caller compares.
// ============================================================================

use std::ffi::CString;
use std::io::{Error, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

/// So long nothing may change before the news is passed on. Someone who pulls
/// at a slider changes it many times.
const QUIET: Duration = Duration::from_secs(3);
/// If it never gets quiet, the news is passed on after this time.
const LONGEST: Duration = Duration::from_secs(30);

/// A folder that is being watched. It holds the inotify descriptor, which is
/// closed when the value is dropped.
pub struct Watch(OwnedFd);

impl Watch {
    /// Begins to watch `folder`, usually `~/.config/dconf`. Fails if the folder
    /// does not exist.
    pub fn on(folder: &Path) -> Result<Self> {
        let folder = CString::new(folder.as_os_str().as_bytes()).map_err(Error::other)?;
        // SAFETY: plain system calls, each checked. The descriptor is owned as
        // soon as it exists.
        unsafe {
            let fd = libc::inotify_init1(libc::IN_CLOEXEC);
            if fd < 0 {
                return Err(Error::last_os_error());
            }
            let ours = OwnedFd::from_raw_fd(fd);
            // A file was moved into the folder, or a file in it was written and
            // closed.
            let what = libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE;
            if libc::inotify_add_watch(fd, folder.as_ptr(), what) < 0 {
                return Err(Error::last_os_error());
            }
            Ok(Self(ours))
        }
    }

    /// Waits for news for `wait` milliseconds, or for ever if it is -1. Returns
    /// false if none came in that time.
    fn comes_within(&self, wait: i32) -> Result<bool> {
        let mut looks = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let mut news = [0u8; 4096];
        // SAFETY: plain system calls on locals of that size.
        unsafe {
            match libc::poll(&mut looks, 1, wait) {
                0 => return Ok(false),
                n if n < 0 => return Err(Error::last_os_error()),
                _ => {}
            }
            // What the news says doesn't matter. It is read so that the next
            // poll doesn't find the same news again.
            match libc::read(looks.fd, news.as_mut_ptr().cast(), news.len()) {
                n if n < 0 => Err(Error::last_os_error()),
                _ => Ok(true),
            }
        }
    }

    /// Waits until something changed and it is quiet again, or until LONGEST is
    /// over.
    pub fn wait(&self) -> Result<()> {
        while !self.comes_within(-1)? {}
        let begun = Instant::now();
        while begun.elapsed() < LONGEST && self.comes_within(QUIET.as_millis() as i32)? {}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that several changes at once are heard as one, and that silence
    /// is no change.
    #[test]
    fn a_change_is_heard_and_many_at_once_are_one() {
        let folder = tempfile::tempdir().unwrap();
        let watch = Watch::on(folder.path()).unwrap();
        assert!(!watch.comes_within(20).unwrap());
        for _ in 0..3 {
            let new = folder.path().join("user.1");
            std::fs::write(&new, "x").unwrap();
            std::fs::rename(&new, folder.path().join("user")).unwrap();
        }
        assert!(watch.comes_within(2000).unwrap());
        assert!(!watch.comes_within(20).unwrap());
    }
}

// END OF FILE
