// ============================================================================
// File: talkos-core/src/core/day_by_day/reads.rs
// Module: Day by Day: Reads
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads how the computer is set up right now, one area at a time, for the
// record in day_by_day/mod.rs.
//
//   - Everything is read without a password, from files in /proc, /sys and
//     /etc and from a few commands that only read.
//   - A command that didn't answer gives None. So it never looks as if all
//     programs or settings were gone.
//   - A file that can't be read is left out of its picture.
//   - What sounds like a secret, and what apps remember by themselves, is
//     left out before anything is written down.
// ============================================================================

use super::{Area, Picture};
use crate::core::exec::journal::redact;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Runs a command and returns what it printed, or None if it did not go well.
/// The caller hands it in, so tests can answer without running anything.
pub type Ask<'a> = &'a dyn Fn(&str) -> Option<String>;

// ============================================================================
// Public API: One Area
// ============================================================================

/// Returns one area as it is now, or None if a command did not answer.
///
/// `root` is "/" everywhere but in tests, which use a folder of their own.
/// `home` is the user's home folder.
pub fn picture(area: Area, root: &Path, home: &Path, ask: Ask) -> Option<Picture> {
    match area {
        Area::Settings => ask("dconf dump /").map(|text| settings(&text)),
        Area::Programs => programs(ask),
        Area::Parts => Some(parts(root)),
        Area::Network => ask("ss -H -lntu").map(|text| listens(&text)),
        Area::Safety => Some(safety(root)),
        Area::Startup => startup(home, ask),
    }
}

// ============================================================================
// Internal Helpers: The Areas
// ============================================================================

/// Returns the first line of a file without spaces around it, or None if it is
/// empty or can't be read.
fn line_of(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// Returns the names in a folder in alphabetical order. A folder that can't be
/// read gives an empty list.
fn names_in(folder: impl AsRef<Path>) -> Vec<String> {
    let there = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = there
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Returns true if this is a setting that belongs into the record.
///
/// False for what apps write down by themselves about the last time, and for
/// what may hold a secret or something that was typed. Nobody set those.
fn is_a_setting(name: &str, value: &str) -> bool {
    const PARTS: &[&str] = &[
        "recent",
        "history",
        "saved-",
        "last-",
        "-last",
        "position",
        "maximized",
        "geometry",
        "window-size",
        "window-state",
        "window-width",
        "window-height",
        "sidebar-width",
        "sort-",
        "search",
        "app-picker-layout",
        "application-children",
        "welcome",
        "timestamp",
        "-id",
        "uuid",
        "password",
        "secret",
        "token",
        "credential",
        "api-key",
    ];
    // Only the last part of the name counts. A group such as "org/gnome/shell"
    // says nothing about the single setting.
    let last = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    !PARTS.iter().any(|part| last.contains(part)) && value.len() < 2000 && redact(value) == value
}

/// Turns the text of `dconf dump` into settings by name.
///
/// The text has a line like "[org/gnome/shell]" for each group and then lines
/// like "key=value". Only settings that somebody or something set are in it.
/// One that isn't here is as it comes.
fn settings(dump: &str) -> Picture {
    let mut all = Picture::new();
    let mut group = "";
    for line in dump.lines() {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name.trim_matches('/');
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let name = match group {
            "" => key.to_string(),
            group => [group, key].join("/"),
        };
        if is_a_setting(&name, value) {
            all.insert(name, value.to_string());
        }
    }
    all
}

/// Returns every installed program and its version, under names such as "deb
/// firefox". Snaps and flatpaks are in it when the computer has any.
///
/// Returns None if one of the commands did not answer.
fn programs(ask: Ask) -> Option<Picture> {
    let debs = ask("dpkg-query -W -f '${db:Status-Abbrev} ${binary:Package} ${Version}\\n'")?;
    let mut all = Picture::new();
    for line in debs.lines() {
        let mut words = line.split_whitespace();
        // "ii" is an installed package. "hi" is one that is installed and held
        // at its version. The other marks stand for packages that are not fully
        // there.
        if let (Some("ii" | "hi"), Some(name), Some(version)) =
            (words.next(), words.next(), words.next())
        {
            all.insert(["deb", name].join(" "), version.to_string());
        }
    }
    // Without the program there are none of its kind. With one that doesn't
    // answer nobody knows.
    let snaps = ask("command -v snap > /dev/null || exit 0; timeout 10 snap list")?;
    for line in snaps.lines().skip(1) {
        let mut words = line.split_whitespace();
        if let (Some(name), Some(version)) = (words.next(), words.next()) {
            all.insert(["snap", name].join(" "), version.to_string());
        }
    }
    let flat = ask("command -v flatpak > /dev/null || exit 0; \
                    timeout 10 flatpak list --app --columns=application,version")?;
    for line in flat.lines() {
        let mut words = line.split('\t');
        // The id of an app always has a dot in it, like org.app.Draw. That
        // keeps a line with headings out.
        if let Some(name) = words
            .next()
            .map(str::trim)
            .filter(|name| name.contains('.'))
        {
            let version = words.next().unwrap_or_default().trim();
            all.insert(["flatpak", name].join(" "), version.to_string());
        }
    }
    (!all.is_empty()).then_some(all)
}

// ============================================================================
// Public API: When a Package Came
// ============================================================================

/// Returns when a package was put here or changed last, in milliseconds.
///
/// `name` is a name from `programs`. dpkg writes a list of files for each
/// package, and the date of that list is the answer. None for snaps and
/// flatpaks, and when there is no such list.
pub fn package_came(root: &Path, name: &str) -> Option<i64> {
    let name = name.strip_prefix("deb ")?;
    let info = root.join("var/lib/dpkg/info");
    let meta = fs::metadata(info.join([name, ".list"].concat())).ok()?;
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

// ============================================================================
// Internal Helpers: The Areas, Continued
// ============================================================================

/// Returns the parts of the computer and what drives them, read below `root`.
/// No serial numbers.
fn parts(root: &Path) -> Picture {
    let mut all = Picture::new();
    let mut add = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            all.insert(name.to_string(), value);
        }
    };
    add("kernel", line_of(root.join("proc/sys/kernel/osrelease")));
    let board = root.join("sys/class/dmi/id");
    for name in ["bios_version", "product_name", "board_name"] {
        add(name, line_of(board.join(name)));
    }
    let cpu = fs::read_to_string(root.join("proc/cpuinfo")).unwrap_or_default();
    let value = |line: &str| Some(line.split_once(':')?.1.trim().to_string());
    add(
        "processor",
        cpu.lines()
            .find(|l| l.starts_with("model name"))
            .and_then(value),
    );
    let memory = fs::read_to_string(root.join("proc/meminfo")).unwrap_or_default();
    let kb: Option<f64> = memory
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|l| l.split_whitespace().next()?.parse().ok());
    // MemTotal is a little less than what is built in, and that share changes
    // with each kernel. Rounding up to whole GB hides both.
    add(
        "memory",
        kb.map(|kb| [(kb / 1024.0 / 1024.0).ceil().to_string(), "GB".into()].join(" ")),
    );
    for disk in names_in(root.join("sys/block")) {
        let there = root.join("sys/block").join(&disk);
        // "0" means that it is built in. A USB stick would come and go. Only a
        // real drive has "device", a loop device has none.
        let fixed = line_of(there.join("removable")).as_deref() == Some("0");
        if fixed && there.join("device").exists() {
            let model = line_of(there.join("device/model")).unwrap_or_default();
            let blocks: u64 = line_of(there.join("size"))
                .and_then(|size| size.parse().ok())
                .unwrap_or(0);
            // The size is given in blocks of 512 bytes, whatever the drive
            // itself uses.
            let size = (blocks * 512 / 1_000_000_000).to_string();
            let value = [model.as_str(), &size, "GB"].join(" ").trim().to_string();
            add(&["drive", &disk].join(" "), Some(value));
        }
    }
    let cards = root.join("sys/bus/pci/devices");
    for card in names_in(&cards) {
        let there = cards.join(&card);
        let id = |name: &str| {
            line_of(there.join(name))
                .unwrap_or_default()
                .replace("0x", "")
        };
        // The first two digits are the kind of card. Bridges and the like are
        // nobody's question.
        let class = id("class");
        let kind = match class.get(..2) {
            Some("01") => "storage",
            Some("02") => "network",
            Some("03") => "graphics",
            Some("04") => "sound",
            Some("0c") if class.starts_with("0c03") => "usb",
            Some("0d") => "wireless",
            _ => continue,
        };
        let driver = fs::read_link(there.join("driver")).ok();
        let driver = driver.and_then(|to| Some(to.file_name()?.to_string_lossy().into_owned()));
        let number = [id("vendor"), id("device")].join(":");
        let name = [kind, &number].join(" ");
        add(&name, Some(driver.unwrap_or_else(|| "no driver".into())));
    }
    add(
        "nvidia driver",
        line_of(root.join("sys/module/nvidia/version")),
    );
    all
}

/// Returns the ports that other computers could reach, such as "tcp 22".
///
/// `text` is what `ss -H -lntu` printed. Ports from 32768 on are left out: a
/// program gets those for a while, so they say nothing.
fn listens(text: &str) -> Picture {
    let mut all = Picture::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        // The fifth word is the address and port on this computer.
        let (Some(kind), Some(local)) = (words.first(), words.get(4)) else {
            continue;
        };
        let Some((address, port)) = local.rsplit_once(':') else {
            continue;
        };
        // Addresses that only this computer can use, and those that are tied to
        // one network device, like "127.0.0.53%lo".
        let at_home = address.starts_with("127.") || address == "[::1]" || address.contains('%');
        if !at_home && port.parse::<u16>().is_ok_and(|port| port < 32_768) {
            all.insert([*kind, port].join(" "), "open".into());
        }
    }
    all
}

/// Returns who may do what, and what guards the computer: the firewall, the
/// administrators, the accounts, secure boot and an encrypted drive.
fn safety(root: &Path) -> Picture {
    let mut all = Picture::new();
    let read = |path: &str| fs::read_to_string(root.join(path)).unwrap_or_default();
    let firewall = read("etc/ufw/ufw.conf");
    if let Some(on) = firewall.lines().find_map(|l| l.strip_prefix("ENABLED=")) {
        all.insert("firewall".into(), on.trim_matches('"').to_lowercase());
    }
    for line in read("etc/group").lines() {
        let words: Vec<&str> = line.split(':').collect();
        if let ["sudo", _, _, who] = words[..] {
            for name in who.split(',').filter(|name| !name.is_empty()) {
                all.insert(["administrator", name].join(" "), "yes".into());
            }
        }
    }
    for line in read("etc/passwd").lines() {
        let words: Vec<&str> = line.split(':').collect();
        let number: u32 = words.get(2).and_then(|n| n.parse().ok()).unwrap_or(0);
        // Accounts of people have numbers from 1000 on. Those below belong to
        // the system.
        if (1000..60_000).contains(&number) {
            all.insert(["account", words[0]].join(" "), "yes".into());
        }
    }
    // The name of this file ends in a long id, so it is found by how it begins.
    // Its last byte is 1 when secure boot is on.
    let boot = root.join("sys/firmware/efi/efivars");
    let secure = names_in(&boot)
        .into_iter()
        .find(|name| name.starts_with("SecureBoot-"))
        .and_then(|name| fs::read(boot.join(name)).ok());
    if let Some(on) = secure.and_then(|bytes| bytes.last().copied()) {
        let value = if on == 1 { "on" } else { "off" };
        all.insert("secure boot".into(), value.into());
    }
    let locked = names_in(root.join("sys/block")).into_iter().any(|disk| {
        line_of(root.join("sys/block").join(disk).join("dm/uuid"))
            .is_some_and(|uuid| uuid.starts_with("CRYPT-LUKS"))
    });
    all.insert(
        "encrypted drive".into(),
        if locked { "yes" } else { "no" }.into(),
    );
    all
}

/// Returns what starts by itself: services of the system, the user's own
/// services, and apps at sign-in. None if systemctl did not answer.
fn startup(home: &Path, ask: Ask) -> Option<Picture> {
    let mut all = Picture::new();
    for (whose, list) in [
        (
            "service",
            "systemctl list-unit-files --state=enabled --no-legend --no-pager",
        ),
        (
            "own service",
            "systemctl --user list-unit-files --state=enabled --no-legend --no-pager",
        ),
    ] {
        for line in ask(list)?.lines() {
            if let Some(unit) = line.split_whitespace().next() {
                all.insert([whose, unit].join(" "), "on".into());
            }
        }
    }
    for name in names_in(home.join(".config/autostart")) {
        let text = fs::read_to_string(home.join(".config/autostart").join(&name));
        let off = text.is_ok_and(|text| {
            text.lines().any(|line| {
                let line = line.replace(' ', "").to_lowercase();
                line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
            })
        });
        let value = if off { "off" } else { "on" };
        all.insert(["at sign-in", &name].join(" "), value.into());
    }
    Some(all)
}

// ============================================================================
// Public API: Numbers
// ============================================================================

/// Returns what moves all the time: how warm it is, how full the drives are,
/// how much of the swap is used, and how much of the battery is left of when
/// it was new.
///
/// The names are like "warm coretemp" or "full /". All but the temperatures
/// are in percent. What this computer doesn't have is left out.
pub fn numbers(root: &Path) -> Vec<(String, f64)> {
    let mut all: BTreeMap<String, f64> = BTreeMap::new();
    let sensors = root.join("sys/class/hwmon");
    for sensor in names_in(&sensors) {
        let there = sensors.join(sensor);
        let Some(name) = line_of(there.join("name")) else {
            continue;
        };
        for file in names_in(&there) {
            if !file.starts_with("temp") || !file.ends_with("_input") {
                continue;
            }
            let value: Option<f64> = line_of(there.join(file)).and_then(|t| t.parse().ok());
            if let Some(warm) = value
                // The files count in thousandths of a degree. A value outside
                // of this range is a sensor that isn't connected.
                .map(|v| v / 1000.0)
                .filter(|v| (1.0..150.0).contains(v))
            {
                // A chip can have many sensors. The warmest one counts.
                let most = all.entry(["warm", &name].join(" ")).or_insert(warm);
                *most = most.max(warm);
            }
        }
    }
    let power = root.join("sys/class/power_supply");
    for battery in names_in(&power) {
        let number =
            |name: &str| -> Option<f64> { line_of(power.join(&battery).join(name))?.parse().ok() };
        // Some batteries count energy and some count charge. The share is the
        // same.
        let whole = number("energy_full").or_else(|| number("charge_full"));
        let new = number("energy_full_design").or_else(|| number("charge_full_design"));
        if let (Some(whole), Some(new)) = (whole, new.filter(|new| *new > 0.0)) {
            all.insert(["battery of new", &battery].join(" "), 100.0 * whole / new);
        }
    }
    let memory = fs::read_to_string(root.join("proc/meminfo")).unwrap_or_default();
    let kb = |name: &str| -> Option<f64> {
        let line = memory.lines().find_map(|l| l.strip_prefix(name))?;
        line.split_whitespace().next()?.parse().ok()
    };
    if let (Some(total), Some(free)) = (kb("SwapTotal:"), kb("SwapFree:")) {
        if total > 0.0 {
            all.insert("swap used".into(), 100.0 * (total - free) / total);
        }
    }
    let mounts = fs::read_to_string(root.join("proc/self/mounts")).unwrap_or_default();
    let mut seen = Vec::new();
    for line in mounts.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        let (Some(device), Some(place), Some(kind)) = (words.first(), words.get(1), words.get(2))
        else {
            continue;
        };
        // squashfs and iso9660 can't be written to, so they are always full.
        let real = device.starts_with("/dev/") && !["squashfs", "iso9660"].contains(kind);
        // One drive can be mounted at several places. The first one is enough.
        if !real || seen.contains(device) {
            continue;
        }
        seen.push(*device);
        // The kernel writes a space in a path as \040.
        if let Some(used) = used(&place.replace("\\040", " ")) {
            all.insert(["full", place].join(" "), used);
        }
    }
    all.into_iter().collect()
}

/// Returns how full the drive at this place is, in percent, the way `df`
/// counts it. None if the system doesn't say.
fn used(place: &str) -> Option<f64> {
    let place = std::ffi::CString::new(place).ok()?;
    // SAFETY: plain system call on one local.
    let stat = unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(place.as_ptr(), &mut stat) == 0).then_some(stat)
    }?;
    // `f_bfree` counts the blocks that are kept for the administrator as free,
    // and `f_bavail` does not. A full drive for a user is therefore 100
    // percent.
    let used = stat.f_blocks.checked_sub(stat.f_bfree)? as f64;
    let whole = used + stat.f_bavail as f64;
    (whole > 0.0).then_some(100.0 * used / whole)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that settings get their full names, and that what apps remember
    /// and passwords are left out.
    #[test]
    fn settings_without_what_apps_remember() {
        let all = settings(
            "[org/gnome/desktop/session]\nidle-delay=uint32 900\n\n\
             [org/gnome/shell]\ncommand-history=['pwd']\nfavorite-apps=['a.desktop']\n\
             last-selected=3\n\n[org/gnome/desktop/interface]\ncursor-size=48\n\
             [org/mail]\npassword='hunter'\n[/]\nplain=true\n",
        );
        let names: Vec<&str> = all.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [
                "org/gnome/desktop/interface/cursor-size",
                "org/gnome/desktop/session/idle-delay",
                "org/gnome/shell/favorite-apps",
                "plain"
            ]
        );
        assert_eq!(all["org/gnome/desktop/session/idle-delay"], "uint32 900");
    }

    /// Checks that a missing answer gives None, and that the three kinds of
    /// programs are read.
    #[test]
    fn a_program_that_does_not_answer_says_nothing() {
        let debs = |c: &str| -> Option<String> {
            if c.starts_with("dpkg-query") {
                return Some("ii  curl:amd64 8.1\nrc  old 1\nii  zip 3.0\n".into());
            }
            c.contains("snap list")
                .then(|| "Name Version Rev\nhello 2.1 42\n".into())
        };
        assert_eq!(programs(&debs), None);
        let all = |c: &str| {
            debs(c).or_else(|| Some("org.app.Draw\t1.2\nApplication ID\tVersion\n".into()))
        };
        let there = programs(&all).unwrap();
        let said: Vec<_> = there
            .iter()
            .map(|(n, v)| [n.as_str(), v].join("="))
            .collect();
        assert_eq!(
            said,
            [
                "deb curl:amd64=8.1",
                "deb zip=3.0",
                "flatpak org.app.Draw=1.2",
                "snap hello=2.1"
            ]
        );
    }

    /// Checks that only ports with a fixed number that others can reach are
    /// kept.
    #[test]
    fn only_what_others_can_reach_listens() {
        let all = listens(
            "tcp   LISTEN 0 128 0.0.0.0:22 0.0.0.0:*\n\
             tcp   LISTEN 0 128 127.0.0.1:631 0.0.0.0:*\n\
             udp   UNCONN 0 0 127.0.0.53%lo:53 0.0.0.0:*\n\
             udp   UNCONN 0 0 0.0.0.0:41232 0.0.0.0:*\n\
             tcp   LISTEN 0 128 [::]:22 [::]:*\n",
        );
        let names: Vec<_> = all.into_keys().collect();
        assert_eq!(names, ["tcp 22"]);
    }

    /// Checks the areas and numbers that are read from files, with a small
    /// made-up computer.
    #[test]
    fn a_computer_is_read_from_its_files() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("etc/ufw/ufw.conf", "# x\nENABLED=yes\n");
        write("etc/group", "root:x:0:\nsudo:x:27:ann,bo\n");
        write(
            "etc/passwd",
            "root:x:0:0::/root:/bin/sh\nann:x:1000:1000::/home/ann:/bin/bash\n",
        );
        write(
            "proc/meminfo",
            "MemTotal: 16321234 kB\nSwapTotal: 100 kB\nSwapFree: 75 kB\n",
        );
        write("proc/sys/kernel/osrelease", "7.0.0-9\n");
        write("sys/class/hwmon/hwmon0/name", "coretemp\n");
        write("sys/class/hwmon/hwmon0/temp1_input", "41000\n");
        write("sys/class/hwmon/hwmon0/temp2_input", "47500\n");
        write("sys/class/power_supply/BAT0/energy_full", "40\n");
        write("sys/class/power_supply/BAT0/energy_full_design", "50\n");
        write("sys/bus/pci/devices/0/class", "0x030000\n");
        write("sys/bus/pci/devices/0/vendor", "0x1234\n");
        write("sys/bus/pci/devices/0/device", "0x11e8\n");
        let guards = safety(root);
        assert_eq!(guards["firewall"], "yes");
        assert_eq!(guards["administrator bo"], "yes");
        assert!(guards.contains_key("account ann") && !guards.contains_key("account root"));
        let there = parts(root);
        assert_eq!(there["memory"], "16 GB");
        assert_eq!(there["graphics 1234:11e8"], "no driver");
        assert_eq!(
            numbers(root),
            [
                ("battery of new BAT0".to_string(), 80.0),
                ("swap used".to_string(), 25.0),
                ("warm coretemp".to_string(), 47.5)
            ]
        );
    }
}

// END OF FILE
