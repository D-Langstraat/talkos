// ============================================================================
// File: talkos-core/src/core/exec/situation.rs
// Module: Situation (facts about this computer)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what is true about this computer and this account right now.
//
//   - Why: advice about commands usually fails on facts nobody checked. The
//     account can't use sudo, the shell isn't Bash, there is no systemd in a
//     container. TalkOS runs on the computer it talks about, so it looks.
//   - Everything here is read from the system without running anything that
//     changes it.
//   - preflight.rs uses the single questions (room, network, rights) to warn
//     before a command runs. The model gets the facts as a few lines.
// ============================================================================

use crate::t;
use chrono::NaiveDateTime;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What this account may do with `sudo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admin {
    /// Already the administrator; `sudo` adds nothing.
    Root,
    /// May use `sudo`, normally with a password.
    CanAsk,
    /// `sudo` would refuse this account.
    No,
    /// `sudo` isn't installed.
    NoSudo,
}

/// Where this system is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// On the hardware itself.
    Computer,
    /// In a virtual machine of this kind, such as "VirtualBox".
    VirtualMachine(String),
    /// In a container of this kind.
    Container(String),
}

/// All the facts about this computer and this account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Situation {
    /// "Ubuntu 26.04 LTS"
    pub system: String,
    /// "x86_64"
    pub processor: String,
    pub admin: Admin,
    pub place: Place,
    /// "GNOME", or empty when there is no desktop.
    pub desktop: String,
    /// The login shell, "bash" or "zsh". Commands TalkOS runs use Bash.
    pub login_shell: String,
    pub bash_version: String,
    /// Services can be controlled with systemctl.
    pub systemd: bool,
    /// Reached over the network rather than sitting in front of it.
    pub remote: bool,
}

// ============================================================================
// Public API: The Whole Situation
// ============================================================================

impl Situation {
    /// Looks at the computer. Takes a millisecond or two. What can't change while
    /// TalkOS runs is only read once.
    pub fn now() -> Self {
        static FIXED: OnceLock<(String, Place, String)> = OnceLock::new();
        let (system, place, bash_version) =
            FIXED.get_or_init(|| (system(), place(), bash_version()));
        Self {
            system: system.clone(),
            processor: std::env::consts::ARCH.to_string(),
            admin: admin(),
            place: place.clone(),
            desktop: desktop(),
            login_shell: std::env::var("SHELL")
                .ok()
                .and_then(|s| s.rsplit('/').next().map(str::to_string))
                .unwrap_or_else(|| "bash".into()),
            bash_version: bash_version.clone(),
            systemd: Path::new("/run/systemd/system").is_dir(),
            remote: std::env::var_os("SSH_CONNECTION").is_some(),
        }
    }

    /// Returns the facts as a few lines for a model. Holds no names: not the
    /// user's, not the computer's.
    pub fn for_model(&self) -> String {
        let mut lines = vec![format!(
            "System: {system} on {processor}",
            system = self.system,
            processor = self.processor
        )];
        lines.push(format!(
            "Shell: Bash {bash_version} without a terminal, so nothing can answer a prompt",
            bash_version = self.bash_version
        ));
        lines.push(match self.admin {
            Admin::Root => "Rights: already administrator, so don't use sudo".into(),
            Admin::CanAsk => {
                "Rights: normal user. Put sudo in front of what needs administrator rights".into()
            }
            Admin::No => "Rights: normal user who can't use sudo".to_string(),
            Admin::NoSudo => "Rights: normal user, and sudo isn't installed".into(),
        });
        match &self.place {
            Place::Computer => {}
            Place::VirtualMachine(kind) => {
                lines.push(format!("Runs in: a virtual machine ({kind})", kind = kind))
            }
            Place::Container(kind) => {
                lines.push(format!("Runs in: a container ({kind})", kind = kind))
            }
        }
        lines.push(if self.desktop.is_empty() {
            "Desktop: none, so no windows can open".into()
        } else {
            format!("Desktop: {desktop}", desktop = self.desktop)
        });
        if !self.systemd {
            lines.push("Services: systemd isn't running, so systemctl won't work".into());
        }
        lines.join("\n")
    }

    /// Returns the facts in sentences for a person.
    pub fn in_words(&self) -> String {
        let place = match &self.place {
            Place::Computer => String::new(),
            Place::VirtualMachine(kind) => format!(", in a virtual machine ({kind})"),
            Place::Container(kind) => format!(", in a container ({kind})"),
        };
        let rights = match self.admin {
            Admin::Root => t!("situation.youre_the_administrator_so_everything_you"),
            Admin::CanAsk => {
                t!("situation.youre_a_normal_user_who_may")
            }
            Admin::No => t!("situation.youre_a_normal_user_and_this"),
            Admin::NoSudo => t!("situation.youre_a_normal_user_and_sudo"),
        };
        let shell = if self.login_shell == "bash" {
            t!(
                "situation.your_terminal_uses_bash",
                bash_version = self.bash_version
            )
        } else {
            t!(
                "situation.your_terminal_uses_i_run_commands",
                login_shell = self.login_shell,
                bash_version = self.bash_version
            )
        };
        t!(
            "situation.this_is",
            system = self.system,
            place = place,
            rights = rights,
            shell = shell
        )
    }
}

// ============================================================================
// Public API: Single Questions
// ============================================================================

/// Returns how much room is left on the disk that holds `path`, in bytes, or
/// None if the system doesn't say.
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `stats` is plain data that the call fills in, and is only read
    // when the call says it succeeded.
    unsafe {
        let mut stats: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut stats) == 0)
            .then(|| stats.f_bavail as u64 * stats.f_frsize as u64)
    }
}

/// Returns true if there is any route off this computer. Says nothing about
/// whether the internet at the other end works.
pub fn has_network() -> bool {
    // The second field is where the route leads to. All zeros stand for
    // everywhere, which is the way out.
    let default_v4 = std::fs::read_to_string("/proc/net/route")
        .map(|t| {
            t.lines()
                .skip(1)
                .any(|l| l.split_whitespace().nth(1) == Some("00000000"))
        })
        // Unreadable: don't claim to be offline.
        .unwrap_or(true);
    // The same for IPv6, where the length of the address part has to be zero as
    // well. The computer's own "lo" doesn't count.
    let default_v6 = || {
        std::fs::read_to_string("/proc/net/ipv6_route").is_ok_and(|t| {
            t.lines().any(|l| {
                let mut fields = l.split_whitespace();
                fields
                    .next()
                    .is_some_and(|net| net.chars().all(|c| c == '0'))
                    && fields.next() == Some("00")
                    && !l.ends_with(" lo")
            })
        })
    };
    default_v4 || default_v6()
}

/// Whoever holds Ubuntu's lock for installing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Holder {
    /// Its command line, then that of the program that started it, and so on.
    pub commands: Vec<String>,
    /// The service or window it belongs to, as the system groups them.
    pub group: String,
    pub since: Option<NaiveDateTime>,
}

/// Returns the program that holds one of the locks that only one may have, or
/// None if nobody installs anything right now.
pub fn who_installs() -> Option<Holder> {
    use std::os::unix::fs::MetadataExt;
    let locks = std::fs::read_to_string("/proc/locks").ok()?;
    let pid = [
        "/var/lib/dpkg/lock-frontend",
        "/var/lib/dpkg/lock",
        "/var/lib/apt/lists/lock",
    ]
    .iter()
    .filter_map(|path| std::fs::metadata(path).ok())
    .find_map(|file| {
        // The kernel names a locked file by its disk and its number (inode).
        // The number is enough to find it here.
        let inode = format!(":{}", file.ino());
        locks.lines().find_map(|line| {
            let mut fields = line.split_whitespace().skip(4);
            let (pid, id) = (fields.next()?, fields.next()?);
            id.ends_with(&inode).then(|| pid.to_string())
        })
    })?;
    let read = |pid: &str, what: &str| {
        std::fs::read_to_string(format!("/proc/{pid}/{what}")).unwrap_or_default()
    };
    let mut commands = Vec::new();
    let mut at = pid.clone();
    // From the program to the one that started it, and so on, up to the first
    // process of the system. 12 steps are more than enough.
    while commands.len() < 12 && !["0", "1", ""].contains(&at.as_str()) {
        commands.push(read(&at, "cmdline").replace('\0', " ").trim().to_string());
        let parent = read(&at, "status")
            .lines()
            .find_map(|line| Some(line.strip_prefix("PPid:")?.trim().to_string()));
        at = parent.unwrap_or_default();
    }
    // The folder of a process in /proc is as old as the process.
    let since = std::fs::metadata(format!("/proc/{pid}"))
        .and_then(|folder| folder.modified())
        .ok()
        .map(|time| chrono::DateTime::<chrono::Local>::from(time).naive_local());
    Some(Holder {
        commands,
        group: read(&pid, "cgroup"),
        since,
    })
}

/// Returns true if this account may change `path`, or create it if it isn't
/// there. When that can't be told, the answer is true too, so nobody is warned
/// without a reason.
pub fn can_write(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let target: PathBuf = if path.exists() {
        path.to_path_buf()
    } else {
        match path.parent() {
            Some(folder) if folder.as_os_str().is_empty() => PathBuf::from("."),
            // A missing folder is a different problem from missing rights.
            Some(folder) if !folder.exists() => return true,
            Some(folder) => folder.to_path_buf(),
            None => return true,
        }
    };
    let Ok(target) = std::ffi::CString::new(target.as_os_str().as_bytes()) else {
        return true;
    };
    // SAFETY: a system call that reads a nul-terminated string.
    unsafe { libc::access(target.as_ptr(), libc::W_OK) == 0 }
}

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns what this account may do with `sudo`.
fn admin() -> Admin {
    // SAFETY: always succeeds and touches no memory.
    if unsafe { libc::geteuid() } == 0 {
        return Admin::Root;
    }
    if !["/usr/bin/sudo", "/bin/sudo", "/usr/local/bin/sudo"]
        .iter()
        .any(|p| Path::new(p).exists())
    {
        return Admin::NoSudo;
    }
    // Rules in /etc/sudoers can't be read without being root. Ubuntu's own
    // rule is membership of these groups, and a rule for one account is rare.
    let named = std::fs::read_to_string("/etc/group").unwrap_or_default();
    let allowed = named
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(':');
            let name = parts.next()?;
            let id: libc::gid_t = parts.nth(1)?.parse().ok()?;
            ["sudo", "admin", "wheel"].contains(&name).then_some(id)
        })
        .collect::<Vec<_>>();
    if groups().iter().any(|id| allowed.contains(id)) {
        Admin::CanAsk
    } else {
        Admin::No
    }
}

/// Returns the numbers of all groups that this process belongs to.
fn groups() -> Vec<libc::gid_t> {
    // SAFETY: the first call only asks for the count, the second writes at
    // most that many ids into a buffer of that size.
    unsafe {
        let count = libc::getgroups(0, std::ptr::null_mut());
        let mut ids = vec![0; count.max(0) as usize];
        let count = libc::getgroups(ids.len() as libc::c_int, ids.as_mut_ptr());
        ids.truncate(count.max(0) as usize);
        ids.push(libc::getegid());
        ids
    }
}

// ============================================================================
// Public API: The Name of the System
// ============================================================================

/// Returns the name that the system gives itself, such as "Ubuntu 26.04 LTS".
pub fn system() -> String {
    std::fs::read_to_string("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .map(|name| name.trim_matches('"').to_string())
        .unwrap_or_else(|| "Linux".into())
}

// ============================================================================
// Internal Helpers: The Facts That Are Read Once or Each Time
// ============================================================================

/// Returns the name of the desktop, "unknown" for one without a name, or
/// nothing when there is no screen.
fn desktop() -> String {
    let on_screen = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    if !on_screen {
        return String::new();
    }
    std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        // Ubuntu says "ubuntu:GNOME". The last name is the general one.
        .and_then(|d| d.rsplit(':').next().map(str::to_string))
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Returns the version of Bash, such as "5.3", or nothing if it can't be
/// started.
fn bash_version() -> String {
    std::process::Command::new("bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            "echo ${BASH_VERSINFO[0]}.${BASH_VERSINFO[1]}",
        ])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Returns where this system runs, as systemd sees it. If that says nothing,
/// two files give away a container.
fn place() -> Place {
    let ask = |kind: &str| {
        let output = std::process::Command::new("systemd-detect-virt")
            .arg(kind)
            .output()
            .ok()?;
        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!name.is_empty() && name != "none").then_some(name)
    };
    if let Some(kind) = ask("--container") {
        return Place::Container(kind);
    }
    if Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists() {
        return Place::Container("docker or podman".into());
    }
    ask("--vm").map_or(Place::Computer, |kind| {
        Place::VirtualMachine(match kind.as_str() {
            "oracle" => "VirtualBox".into(),
            "vmware" => "VMware".into(),
            "microsoft" => "Hyper-V".into(),
            _ => kind,
        })
    })
}

/// A plain Ubuntu desktop that isn't this one, for tests that care about one
/// fact at a time and for the self test.
impl Default for Situation {
    /// Returns the facts of such a made-up desktop.
    fn default() -> Self {
        Self {
            system: "Ubuntu 26.04 LTS".into(),
            processor: "x86_64".into(),
            admin: Admin::CanAsk,
            place: Place::Computer,
            desktop: "GNOME".into(),
            login_shell: "bash".into(),
            bash_version: "5.3".into(),
            systemd: true,
            remote: false,
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that the facts of the computer that runs the test make sense.
    #[test]
    fn reads_the_real_computer() {
        let here = Situation::now();
        assert!(!here.system.is_empty());
        assert!(
            here.bash_version.starts_with(|c: char| c.is_ascii_digit()),
            "{here:?}"
        );
        // SAFETY: always succeeds.
        let root = unsafe { libc::geteuid() } == 0;
        assert_eq!(here.admin == Admin::Root, root);
        assert!(free_bytes(Path::new("/")).unwrap() > 0);
        assert!(can_write(&std::env::temp_dir().join("new-file")));
    }

    /// Checks that the lines for a model hold the rights, but not the
    /// computer's name.
    #[test]
    fn a_model_is_told_the_facts_but_no_names() {
        let facts = Situation::now().for_model();
        assert!(facts.contains("Rights:") && facts.contains("Bash"));
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        assert!(host.trim().is_empty() || !facts.contains(host.trim()));
        let locked = Situation {
            admin: Admin::No,
            ..Situation::default()
        };
        assert!(locked.for_model().contains("can't use sudo"));
    }
}

// END OF FILE
