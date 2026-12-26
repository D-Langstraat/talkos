//! Checks a command against this computer before anyone is asked to run it.
//!
//! Each check is about something that would certainly go wrong, and where the
//! right command follows from the facts, it is worked out here.

use crate::t;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::lexer::{self, Command, Script};
use super::plan::quote;
use super::safety;
use super::situation::{self, Admin, Holder, Situation};
use crate::core::text::{edit_distance, is_typo_of};

/// Installing something needs a little more than the thing itself.
const ROOM_TO_INSTALL: u64 = 500 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// What is wrong, in plain words.
    pub meaning: String,
    /// The command that fits this computer, when there is one.
    pub instead: Option<String>,
    /// It is over by itself in a while, so waiting helps.
    pub passes: bool,
}

impl Problem {
    fn stuck(meaning: impl Into<String>) -> Self {
        Self {
            meaning: meaning.into(),
            instead: None,
            passes: false,
        }
    }

    fn fixed(meaning: impl Into<String>, instead: impl Into<String>) -> Self {
        Self {
            meaning: meaning.into(),
            instead: Some(instead.into()),
            passes: false,
        }
    }
}

/// The parts of the outside world a check looks at, so tests can set them.
pub trait World {
    fn can_write(&self, path: &Path) -> bool;
    fn has_network(&self) -> bool;
    /// Who installs or updates something right now. Only one can.
    fn who_installs(&self) -> Option<Holder>;
    fn free_bytes(&self, path: &Path) -> Option<u64>;
    /// Names of services, of the system or of this account.
    fn services(&self, user: bool) -> BTreeSet<String>;
}

pub struct ThisComputer;

impl World for ThisComputer {
    fn can_write(&self, path: &Path) -> bool {
        situation::can_write(path)
    }
    fn has_network(&self) -> bool {
        situation::has_network()
    }
    fn who_installs(&self) -> Option<Holder> {
        situation::who_installs()
    }
    fn free_bytes(&self, path: &Path) -> Option<u64> {
        situation::free_bytes(path)
    }
    fn services(&self, user: bool) -> BTreeSet<String> {
        let mut folders: Vec<PathBuf> = if user {
            vec!["/usr/lib/systemd/user".into(), "/etc/systemd/user".into()]
        } else {
            [
                "/usr/lib/systemd/system",
                "/etc/systemd/system",
                "/run/systemd/system",
                "/run/systemd/generator",
                "/run/systemd/generator.late",
            ]
            .map(PathBuf::from)
            .to_vec()
        };
        if user {
            folders.extend(dirs::config_dir().map(|c| c.join("systemd/user")));
        }
        folders
            .iter()
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flat_map(|entries| entries.flatten())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    }
}

/// The first thing that would go wrong, and the way around it.
pub fn check(
    command: &str,
    cwd: &Path,
    situation: &Situation,
    world: &dyn World,
) -> Option<Problem> {
    // What can't be read isn't judged. Safety treats it with suspicion.
    let script = lexer::parse(command).ok()?;
    sudo(command, &script, situation)
        .or_else(|| {
            script
                .commands
                .iter()
                .find_map(|one| service(command, one, situation, world))
        })
        .or_else(|| rights(command, &script, cwd, situation, world))
        .or_else(|| script.commands.iter().find_map(|one| packages(one, world)))
        .or_else(|| script.commands.iter().find_map(|one| online(one, world)))
}

/// Check, fix, and check again until nothing is left to correct. The notes
/// say what was changed and why.
pub fn prepare(
    command: &str,
    cwd: &Path,
    situation: &Situation,
    world: &dyn World,
) -> Result<(String, Vec<String>), Problem> {
    let mut command = command.to_string();
    let mut notes = Vec::new();
    for _ in 0..4 {
        match check(&command, cwd, situation, world) {
            None => break,
            Some(Problem {
                meaning,
                instead: Some(better),
                ..
            }) if better != command => {
                notes.push(meaning);
                command = better;
            }
            Some(problem) => return Err(problem),
        }
    }
    Ok((command, notes))
}

fn uses_sudo(one: &Command) -> bool {
    one.name() == Some("sudo")
}

/// The words after `sudo` and its options.
fn past_sudo(one: &Command) -> Vec<&str> {
    let words: Vec<&str> = one.words.iter().map(|w| w.text.as_str()).collect();
    if !uses_sudo(one) {
        return words;
    }
    let skip = words[1..].iter().take_while(|w| w.starts_with('-')).count();
    words[1 + skip..].to_vec()
}

fn sudo(command: &str, script: &Script, situation: &Situation) -> Option<Problem> {
    if !script.commands.iter().any(uses_sudo) {
        return None;
    }
    // Only plain "sudo program": an option of sudo's own means the user knows
    // what they want from it.
    let plain = script.commands.iter().filter(|c| uses_sudo(c)).all(|c| {
        c.words
            .get(1)
            .is_some_and(|w| !w.text.starts_with('-') && !w.text.contains('='))
    });
    let without = command.replace("sudo ", "");
    let only_looks = plain
        && script.commands.iter().all(|c| {
            past_sudo(c)
                .first()
                .is_some_and(|name| LOOKS_FREELY.contains(name))
        })
        && safety::assess(&without).risk == safety::Risk::ReadOnly;
    if only_looks {
        return Some(Problem::fixed(
            t!("preflight.looking_at_that_needs_no_administrator"),
            without,
        ));
    }
    match situation.admin {
        Admin::Root if plain => Some(Problem::fixed(
            t!("preflight.youre_already_the_administrator_here_so"),
            without,
        )),
        Admin::Root | Admin::CanAsk => None,
        Admin::No => Some(Problem::stuck(t!(
            "preflight.that_needs_administrator_rights_and_this"
        ))),
        Admin::NoSudo => Some(Problem::stuck(t!(
            "preflight.that_needs_sudo_which_isnt_installed"
        ))),
    }
}

/// Programs that show an ordinary user the same as an administrator, as long
/// as they only look.
const LOOKS_FREELY: &[&str] = &[
    "ip",
    "nmcli",
    "resolvectl",
    "ping",
    "df",
    "free",
    "uptime",
    "ps",
    "top",
    "uname",
    "lsblk",
    "lscpu",
    "lsusb",
    "lspci",
    "hostnamectl",
    "timedatectl",
    "apt-cache",
    "dpkg",
    "systemctl",
    "sort",
    "head",
    "tail",
    "grep",
    "wc",
];

/// Verbs of systemctl that change something.
const SERVICE_CHANGES: &[&str] = &[
    "start",
    "stop",
    "restart",
    "reload",
    "enable",
    "disable",
    "mask",
    "unmask",
    "daemon-reload",
];

/// The same with one part changed, where it is plain which part that is.
fn with_one_changed(command: &str, from: &str, to: &str) -> Option<String> {
    (command.matches(from).count() == 1).then(|| command.replacen(from, to, 1))
}

fn service(
    command: &str,
    one: &Command,
    situation: &Situation,
    world: &dyn World,
) -> Option<Problem> {
    let words = past_sudo(one);
    if words.first() != Some(&"systemctl") {
        return None;
    }
    if !situation.systemd {
        return Some(Problem::stuck(t!(
            "preflight.services_cant_be_controlled_here_because"
        )));
    }
    let user = words.contains(&"--user");
    if user && uses_sudo(one) {
        return Some(Problem::fixed(
            t!("preflight.your_own_services_dont_need_administrator"),
            with_one_changed(command, "sudo ", "")?,
        ));
    }
    let mut plain = words[1..].iter().filter(|w| !w.starts_with('-'));
    let verb = plain.next()?;
    if !SERVICE_CHANGES.contains(verb) && *verb != "status" {
        return None;
    }
    let name = plain.next()?;
    let unit = if name.contains('.') {
        name.to_string()
    } else {
        format!("{name}.service")
    };
    // "getty@tty1" comes from "getty@.service".
    let template = unit
        .split_once('@')
        .map(|(base, rest)| format!("{base}@.{}", rest.rsplit('.').next().unwrap_or("service")));
    let known = world.services(user);
    if known.contains(&unit) || template.is_some_and(|t| known.contains(&t)) {
        return None;
    }
    if world.services(!user).contains(&unit) {
        return Some(if user {
            Problem::fixed(
                t!("preflight.belongs_to_the_system_not_to", name = name),
                with_one_changed(command, "--user ", "")?,
            )
        } else {
            Problem::fixed(t!("preflight.is_one_of_your_own_services", name = name), {
                let bare = match uses_sudo(one) {
                    true => with_one_changed(command, "sudo ", "")?,
                    false => command.to_string(),
                };
                with_one_changed(&bare, "systemctl ", "systemctl --user ")?
            })
        });
    }
    let close = known
        .iter()
        .filter_map(|k| k.strip_suffix(".service"))
        .filter(|k| is_typo_of(name, k))
        .min_by_key(|k| (edit_distance(name, k), k.to_string()));
    Some(match close {
        Some(meant) => Problem::fixed(
            t!(
                "preflight.theres_no_service_called_i_think",
                name = name,
                meant = meant
            ),
            with_one_changed(command, name, meant)?,
        ),
        None => Problem::stuck(t!(
            "preflight.theres_no_service_called_on_this",
            name = name
        )),
    })
}

/// Whether administrator rights were added to a command that changes files.
/// Doing it at all is another thing than doing it as the administrator.
pub fn raised_for_files(before: &str, after: &str) -> bool {
    let read = |command: &str| lexer::parse(command).ok().map(|script| script.commands);
    let count = |command: &str| {
        let commands = read(command).unwrap_or_default();
        commands.iter().filter(|one| uses_sudo(one)).count()
    };
    let files = read(before).unwrap_or_default().iter().any(|one| {
        let words = past_sudo(one);
        let name = words.first().map(|w| w.rsplit('/').next().unwrap_or(w));
        !one.redirects.is_empty()
            || name.is_some_and(|name| CHANGES_ALL.contains(&name) || CHANGES_LAST.contains(&name))
    });
    files && count(after) > count(before)
}

/// Programs that change every file they are given.
const CHANGES_ALL: &[&str] = &["rm", "rmdir", "mkdir", "touch", "chmod", "tee", "truncate"];
/// Programs that change only the last one.
const CHANGES_LAST: &[&str] = &["cp", "mv", "ln", "install"];

fn rights(
    command: &str,
    script: &Script,
    cwd: &Path,
    situation: &Situation,
    world: &dyn World,
) -> Option<Problem> {
    if situation.admin == Admin::Root {
        return None;
    }
    let at = |word: &str| cwd.join(word);
    for one in &script.commands {
        // The part after ">" is opened by the shell, before sudo starts.
        if let Some(to) = one.redirects.iter().find(|r| {
            !r.target.expands
                && !r.target.text.starts_with("/dev/")
                && !world.can_write(&at(&r.target.text))
        }) {
            let target = &to.target.text;
            let meaning = if uses_sudo(one) {
                t!("preflight.sudo_covers_the_program_but_not", target = target)
            } else {
                t!(
                    "preflight.changing_needs_administrator_rights",
                    target = target
                )
            };
            return Some(match with_tee(command, script, target, to.append) {
                Some(better) if situation.admin == Admin::CanAsk => Problem::fixed(meaning, better),
                _ => Problem::stuck(meaning),
            });
        }
        if uses_sudo(one) {
            continue;
        }
        let words = past_sudo(one);
        let Some((name, rest)) = words.split_first() else {
            continue;
        };
        let name = name.rsplit('/').next().unwrap_or(name);
        let files: Vec<&str> = one
            .words
            .iter()
            .skip(1)
            .filter(|w| !w.text.starts_with('-') && !w.expands)
            .map(|w| w.text.as_str())
            .collect();
        let refused = |file: &&&str| !world.can_write(&at(file));
        let blocked = if CHANGES_ALL.contains(&name) {
            // The first word of chmod is the mode.
            files
                .iter()
                .skip(usize::from(name == "chmod"))
                .find(refused)
                .copied()
        } else if CHANGES_LAST.contains(&name) && files.len() > 1 {
            files.last().filter(|f| !world.can_write(&at(f))).copied()
        } else {
            None
        };
        let meaning = if let Some(file) = blocked {
            t!(
                "preflight.changing_needs_administrator_rights_2",
                file = file
            )
        } else if changes_the_system(name, rest) {
            t!("preflight.that_changes_the_whole_system_so").to_string()
        } else {
            continue;
        };
        return Some(match (situation.admin, script.commands.len()) {
            (Admin::CanAsk, 1) if one.assignments.is_empty() => {
                Problem::fixed(meaning, format!("sudo {}", command.trim()))
            }
            (Admin::CanAsk, _) => with_sudo(command, name).map_or_else(
                || Problem::stuck(meaning.clone()),
                |c| Problem::fixed(meaning.clone(), c),
            ),
            _ => Problem::stuck(t!(
                "preflight.this_account_isnt_allowed_to_use",
                meaning = meaning
            )),
        });
    }
    None
}

fn changes_the_system(name: &str, rest: &[&str]) -> bool {
    let first = rest
        .iter()
        .find(|w| !w.starts_with('-'))
        .copied()
        .unwrap_or_default();
    match name {
        "apt" | "apt-get" => {
            let simulated = rest
                .iter()
                .any(|w| ["-s", "--simulate", "--dry-run"].contains(w));
            !simulated
                && [
                    "install",
                    "remove",
                    "purge",
                    "update",
                    "upgrade",
                    "full-upgrade",
                    "dist-upgrade",
                    "autoremove",
                    "autopurge",
                    "satisfy",
                    "build-dep",
                    "clean",
                    "autoclean",
                ]
                .contains(&first)
        }
        "dpkg" => rest.iter().any(|w| {
            [
                "-i",
                "--install",
                "-r",
                "--remove",
                "-P",
                "--purge",
                "--configure",
            ]
            .contains(w)
        }),
        "systemctl" => !rest.contains(&"--user") && SERVICE_CHANGES.contains(&first),
        "useradd" | "adduser" | "userdel" | "deluser" | "usermod" | "groupadd" | "visudo"
        | "modprobe" | "update-grub" | "ufw" => true,
        "mount" | "umount" => !first.is_empty(),
        _ => false,
    }
}

/// Put `sudo` in front of the one command in a chain that needs it, if its
/// name appears exactly once.
fn with_sudo(command: &str, name: &str) -> Option<String> {
    let mut found = command.match_indices(name).filter(|(at, _)| {
        let before = command[..*at].trim_end();
        before.is_empty() || before.ends_with(['&', ';', '|'])
    });
    let (at, _) = found.next()?;
    found
        .next()
        .is_none()
        .then(|| format!("{}sudo {}", &command[..at], &command[at..]))
}

/// "echo x > /etc/y" as "echo x | sudo tee /etc/y", for a single command
/// whose redirect comes last.
fn with_tee(command: &str, script: &Script, target: &str, append: bool) -> Option<String> {
    if script.commands.len() != 1 || !script.substitutions.is_empty() {
        return None;
    }
    let sign = if append { ">>" } else { ">" };
    let (before, after) = command.rsplit_once(sign)?;
    let says_target = after.trim().trim_matches(['"', '\'']) == target;
    let before = before.trim().trim_start_matches("sudo ").trim();
    // "2>" sends errors, not output.
    (says_target && !before.is_empty() && !before.ends_with(['2', '&', '1'])).then(|| {
        t!(
            "preflight.sudo_tee_dev_null",
            before = before,
            append = if append { "-a " } else { "" },
            target = quote(target)
        )
    })
}

fn packages(one: &Command, world: &dyn World) -> Option<Problem> {
    let words = past_sudo(one);
    let (name, rest) = words.split_first()?;
    if !["apt", "apt-get", "dpkg"].contains(name) || !changes_the_system(name, rest) {
        return None;
    }
    if world.who_installs().is_some() {
        return Some(Problem {
            passes: true,
            ..Problem::stuck(t!("preflight.another_install_or_update_is_running"))
        });
    }
    let installs = rest
        .iter()
        .any(|w| w.contains("install") || w.contains("upgrade") || *w == "-i");
    let room = world.free_bytes(Path::new("/usr"))?;
    (installs && room < ROOM_TO_INSTALL).then(|| {
        Problem::stuck(t!(
            "preflight.theres_only_mb_left_on_the",
            room = room / (1024 * 1024)
        ))
    })
}

fn online(one: &Command, world: &dyn World) -> Option<Problem> {
    let words = past_sudo(one);
    let (name, rest) = words.split_first()?;
    let first = rest
        .iter()
        .find(|w| !w.starts_with('-'))
        .copied()
        .unwrap_or_default();
    let local = rest.iter().any(|w| {
        ["localhost", "127.0.0.1", "[::1]"]
            .iter()
            .any(|l| w.contains(l))
    });
    let needs_it = match *name {
        "apt" | "apt-get" => {
            [
                "install",
                "update",
                "upgrade",
                "full-upgrade",
                "dist-upgrade",
            ]
            .contains(&first)
                && !rest.iter().any(|w| w.ends_with(".deb"))
        }
        "curl" | "wget" => !local && !rest.iter().any(|w| w.starts_with("file:")),
        "git" => {
            ["clone", "pull", "push", "fetch"].contains(&first)
                && rest.iter().all(|w| !w.starts_with(['/', '.']))
        }
        "pip" | "pip3" | "npm" | "snap" | "flatpak" => first == "install",
        "ollama" => first == "pull",
        _ => false,
    };
    (needs_it && !world.has_network())
        .then(|| Problem::stuck(t!("preflight.this_computer_isnt_connected_to_a")))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Pretend {
        online: bool,
        locked: bool,
        room: u64,
    }

    impl Default for Pretend {
        fn default() -> Self {
            Self {
                online: true,
                locked: false,
                room: u64::MAX,
            }
        }
    }

    impl World for Pretend {
        fn can_write(&self, path: &Path) -> bool {
            path.starts_with("/home/me") || path.starts_with("/tmp")
        }
        fn has_network(&self) -> bool {
            self.online
        }
        fn who_installs(&self) -> Option<Holder> {
            self.locked.then(Holder::default)
        }
        fn free_bytes(&self, _: &Path) -> Option<u64> {
            Some(self.room)
        }
        fn services(&self, user: bool) -> BTreeSet<String> {
            let names: &[&str] = if user {
                &["talkosd.service"]
            } else {
                &["ssh.service", "nginx.service", "getty@.service"]
            };
            names.iter().map(|n| n.to_string()).collect()
        }
    }

    fn with(admin: Admin) -> Situation {
        Situation {
            admin,
            ..Situation::default()
        }
    }

    fn ready(command: &str, admin: Admin) -> Result<String, String> {
        prepare(
            command,
            Path::new("/home/me"),
            &with(admin),
            &Pretend::default(),
        )
        .map(|(command, _)| command)
        .map_err(|p| p.meaning)
    }

    #[test]
    fn looking_needs_no_password() {
        for (typed, better) in [
            ("sudo ip -s route show", "ip -s route show"),
            ("sudo ps aux | head", "ps aux | head"),
            ("sudo systemctl status ssh", "systemctl status ssh"),
        ] {
            assert_eq!(ready(typed, Admin::CanAsk).as_deref(), Ok(better));
        }
        for needed in [
            "sudo ip link set eth0 down",
            "sudo systemctl restart ssh",
            "sudo dmesg",
            "sudo cat /etc/shadow",
            "sudo tail /var/log/auth.log && sudo apt-get update",
        ] {
            assert_eq!(ready(needed, Admin::CanAsk).as_deref(), Ok(needed));
        }
    }

    #[test]
    fn commands_are_fitted_to_the_rights_at_hand() {
        for (typed, normal, root) in [
            ("apt install vlc", "sudo apt install vlc", "apt install vlc"),
            (
                "sudo apt install vlc",
                "sudo apt install vlc",
                "apt install vlc",
            ),
            (
                "systemctl restart nginx",
                "sudo systemctl restart nginx",
                "systemctl restart nginx",
            ),
            (
                "cp hosts /etc/hosts",
                "sudo cp hosts /etc/hosts",
                "cp hosts /etc/hosts",
            ),
            (
                "echo hi > /etc/motd",
                "echo hi | sudo tee /etc/motd > /dev/null",
                "echo hi > /etc/motd",
            ),
            (
                "sudo echo hi >> /etc/motd",
                "echo hi | sudo tee -a /etc/motd > /dev/null",
                "echo hi >> /etc/motd",
            ),
            (
                "cd /tmp && apt update",
                "cd /tmp && sudo apt update",
                "cd /tmp && apt update",
            ),
            // Nothing to change about these.
            ("touch notes.txt", "touch notes.txt", "touch notes.txt"),
            (
                "ls /root > /dev/null",
                "ls /root > /dev/null",
                "ls /root > /dev/null",
            ),
            ("cp /etc/hosts .", "cp /etc/hosts .", "cp /etc/hosts ."),
            ("chmod 600 key", "chmod 600 key", "chmod 600 key"),
            (
                "apt list --installed",
                "apt list --installed",
                "apt list --installed",
            ),
        ] {
            assert_eq!(
                ready(typed, Admin::CanAsk).as_deref(),
                Ok(normal),
                "{typed}"
            );
            assert_eq!(
                ready(typed, Admin::Root).as_deref(),
                Ok(root),
                "{typed} as root"
            );
        }
    }

    #[test]
    fn an_account_without_rights_is_told_so() {
        for command in [
            "apt install vlc",
            "sudo apt install vlc",
            "rm /etc/hosts",
            "echo x > /etc/motd",
        ] {
            assert!(
                ready(command, Admin::No)
                    .unwrap_err()
                    .contains("administrator rights"),
                "{command}"
            );
        }
        assert!(ready("sudo ls", Admin::NoSudo)
            .unwrap_err()
            .contains("isn't installed"));
        assert!(ready("ls", Admin::No).is_ok());
    }

    #[test]
    fn services_are_looked_up() {
        let normal = |c: &str| ready(c, Admin::CanAsk);
        assert_eq!(
            normal("systemctl status ngnix").as_deref(),
            Ok("systemctl status nginx")
        );
        assert_eq!(
            normal("sudo systemctl restart talkosd").as_deref(),
            Ok("systemctl --user restart talkosd")
        );
        assert_eq!(
            normal("systemctl status getty@tty1").as_deref(),
            Ok("systemctl status getty@tty1")
        );
        // Only the command itself changes, never words that look like it.
        let twice = "echo 'sudo systemctl' && sudo systemctl restart talkosd";
        assert_eq!(normal(twice).as_deref(), Ok(twice));
        assert!(normal("systemctl restart nothing-like-it")
            .unwrap_err()
            .contains("no service"));
        let container = Situation {
            systemd: false,
            ..with(Admin::Root)
        };
        let found = check(
            "systemctl restart nginx",
            Path::new("/"),
            &container,
            &Pretend::default(),
        );
        assert!(found.unwrap().meaning.contains("systemd isn't running"));
    }

    #[test]
    fn the_state_of_the_computer_is_checked() {
        let find = |command: &str, world: Pretend| {
            check(command, Path::new("/home/me"), &with(Admin::CanAsk), &world).map(|p| p.meaning)
        };
        let offline = || Pretend {
            online: false,
            ..Pretend::default()
        };
        assert!(find("sudo apt-get install -y vlc", offline())
            .unwrap()
            .contains("network"));
        assert!(find("git clone https://example.com/x", offline())
            .unwrap()
            .contains("network"));
        assert_eq!(find("curl http://localhost:8080", offline()), None);
        assert_eq!(find("git status", offline()), None);
        let busy = Pretend {
            locked: true,
            ..Pretend::default()
        };
        assert!(find("sudo apt-get install -y vlc", busy)
            .unwrap()
            .contains("Another install"));
        let full = Pretend {
            room: 30 << 20,
            ..Pretend::default()
        };
        assert!(find("sudo apt-get install -y vlc", full)
            .unwrap()
            .contains("30 MB"));
        assert_eq!(
            find(
                "ls",
                Pretend {
                    room: 0,
                    ..Pretend::default()
                }
            ),
            None
        );
    }
}
