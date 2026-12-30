// ============================================================================
// File: talkos-core/src/core/assistant/trouble.rs
// Module: Trouble (drives that need attention)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What someone would want to be told before they ask: a drive that says it
// is failing, a disk that is nearly full, and a drive that can't read any
// more.
//
//   - When: looked at every few hours, while nobody waits for anything, with
//     what the computer already knows about itself (the drive service UDisks2,
//     the log of the kernel, and `df`).
//   - Where it is said: with the hello, and a failing drive once on the
//     desktop too. Everything else can wait for the question.
//   - What was found and what was already said is kept in the memory of Paco,
//     so the same trouble is not repeated at every hello.
//   - Both ways of telling respect what the user set about being told things.
// ============================================================================

use super::engine::Assistant;
use super::schedule::notification;
use super::speaking_up::{Kind, Topic};
use crate::core::files::find::human_size;
use crate::t;
use chrono::Local;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The disks that can run out of room. An install disc is always full, and so
/// is anything else that is only read.
pub(super) const WHAT_FILLS_UP: &str = "df -P -l -x tmpfs -x squashfs -x overlay -x devtmpfs \
     -x efivarfs -x iso9660 -x udf -x erofs -x cramfs \
     | awk 'NR == FNR { if ($4 ~ /^ro(,|$)/) ro[$2] = 1; next } !($6 in ro)' /proc/mounts -";

/// The name that the record of all this has in the memory.
const KEY: &str = "trouble on this computer";
/// One hour in milliseconds, like the times in `Seen`.
const AN_HOUR: i64 = 60 * 60 * 1000;
/// The shortest time between two looks.
const LOOK_AGAIN: i64 = 4 * AN_HOUR;
/// One day in milliseconds.
const A_DAY: i64 = 24 * AN_HOUR;
/// Full enough that things begin to go wrong.
///
/// In percent, as `df` counts it.
const FULL: u32 = 95;
/// Less room than this (2 GiB, in bytes) counts as full too, whatever the
/// percentage is.
const LITTLE: u64 = 2 << 30;

/// One thing that is wrong with a drive. It is stored as JSON inside `Seen`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum What {
    /// The drive itself says so.
    ///
    /// `system` is true when the running system itself is on that drive.
    Failing {
        drive: String,
        system: bool,
    },
    /// Reading or writing went wrong.
    ///
    /// `drive` is the name of the device, such as "sda".
    Errors {
        drive: String,
    },
    // A disk is nearly full. `place` is the folder where it is mounted, and
    // `left` the bytes that are still free.
    Full {
        place: String,
        left: u64,
    },
}

impl What {
    /// Returns the name under which this trouble is remembered. It is the same
    /// each time, even when the free room has changed since.
    fn name(&self) -> String {
        match self {
            What::Failing { drive, .. } => format!("failing {drive}"),
            What::Errors { drive } => format!("errors {drive}"),
            What::Full { place, .. } => format!("full {place}"),
        }
    }

    /// For "how is my computer doing?", in a row with others.
    ///
    /// Returns a short, translated piece of text.
    pub(super) fn in_short(&self) -> String {
        match self {
            What::Failing { drive, .. } => t!("trouble.is_failing", drive = drive),
            What::Errors { drive } => t!("trouble.has_errors", drive = drive),
            What::Full { place, left } => t!(
                "trouble.is_full",
                place = place_in_words(place),
                left = human_size(*left)
            ),
        }
    }

    /// Returns the full, translated sentence for the hello and for the note on
    /// the desktop. A drive that the system is on gets stronger words.
    fn with_the_hello(&self) -> String {
        match self {
            What::Failing {
                drive,
                system: true,
            } => t!("trouble.this_drive_fails", drive = drive),
            What::Failing { drive, .. } => t!("trouble.a_drive_fails", drive = drive),
            What::Errors { drive } => t!("trouble.reading_goes_wrong", drive = drive),
            What::Full { place, left } => t!(
                "trouble.nearly_full",
                place = place_in_words(place),
                left = human_size(*left)
            ),
        }
    }

    /// Returns how many milliseconds pass before this is said again, while it
    /// lasts.
    fn again_after(&self) -> i64 {
        match self {
            What::Failing { .. } => 2 * A_DAY,
            What::Errors { .. } | What::Full { .. } => 5 * A_DAY,
        }
    }
}

// ============================================================================
// Internal Helpers: Reading What the Computer Says
// ============================================================================

/// Returns words for a mounted disk, such as "the disk with your files" for
/// `/home`. A place without words of its own is named by its path.
fn place_in_words(place: &str) -> String {
    match place {
        "/" => t!("trouble.this_computers_disk").into(),
        "/home" => t!("trouble.the_disk_with_your_files").into(),
        place => t!("trouble.the_disk_at", place = place),
    }
}

/// What the last look found and what was said about it. Kept in the memory as
/// JSON.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    /// When the last look was, in milliseconds since 1970.
    at_ms: i64,
    /// All that was wrong at that time.
    now: Vec<What>,
    /// Name, and when it was said.
    ///
    /// In milliseconds since 1970.
    told: BTreeMap<String, i64>,
    /// The names of those that were already shown on the desktop.
    shown: Vec<String>,
}

/// Returns a path that the drive service sends as a list of bytes with a zero
/// at the end. Anything that is no list gives an empty text.
fn text_of(bytes: &Value) -> String {
    let bytes: Vec<u8> = bytes
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| u8::try_from(b.as_u64()?).ok())
        .take_while(|b| *b != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Returns the drives that say they are failing, from what the drive service
/// knows.
///
/// `objects` is its JSON answer with all drives and all their partitions.
/// Text that is no such answer gives an empty list.
fn failing(objects: &str) -> Vec<What> {
    let all: Value = serde_json::from_str(objects).unwrap_or_default();
    let Some(all) = all["data"][0].as_object() else {
        return Vec::new();
    };
    // A drive has no folder of its own. Its partitions do, and each of them
    // names the drive it is on. So look for one that is mounted at "/".
    let mounted_as_system = |drive: &str| {
        all.values().any(|one| {
            let block = &one["org.freedesktop.UDisks2.Block"];
            let places = &one["org.freedesktop.UDisks2.Filesystem"]["MountPoints"]["data"];
            block["Drive"]["data"] == drive
                && places
                    .as_array()
                    .is_some_and(|all| all.iter().any(|p| text_of(p) == "/"))
        })
    };
    let mut found = Vec::new();
    for (path, one) in all {
        let about = &one["org.freedesktop.UDisks2.Drive"];
        if about.is_null() {
            continue;
        }
        let disk = &one["org.freedesktop.UDisks2.Drive.Ata"];
        let says_so = disk["SmartEnabled"]["data"] == true && disk["SmartFailing"]["data"] == true;
        // Too warm passes, and memory that is only for speed isn't the drive.
        let warns = &one["org.freedesktop.UDisks2.NVMe.Controller"]["SmartCriticalWarning"]["data"];
        let warns = warns.as_array().is_some_and(|all| {
            all.iter()
                .filter_map(Value::as_str)
                .any(|w| ["spare", "degraded", "readonly"].contains(&w))
        });
        if !says_so && !warns {
            continue;
        }
        let word = |key: &str| about[key]["data"].as_str().unwrap_or_default().trim();
        let name = [word("Vendor"), word("Model")].join(" ").trim().to_string();
        found.push(What::Failing {
            drive: match name.is_empty() {
                true => t!("trouble.a_drive").into(),
                false => name,
            },
            system: mounted_as_system(path),
        });
    }
    found
}

/// Returns the disks that are nearly full.
///
/// `df` is the output of `df -P`, with sizes in blocks of 1024 bytes. A line
/// that can not be read is skipped.
fn full(df: &str) -> Vec<What> {
    let mut found = Vec::new();
    for line in df.lines().skip(1) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [_, size, _, left, used, place, ..] = words.as_slice() else {
            continue;
        };
        let (Ok(size), Ok(left)) = (size.parse::<u64>(), left.parse::<u64>()) else {
            continue;
        };
        let used: u32 = used.trim_end_matches('%').parse().unwrap_or(0);
        // A small partition for starting up is often nearly full, and a
        // stick or a camera card is theirs to fill.
        let counts = *place == "/" || *place == "/home" || place.starts_with("/var");
        // `4 << 20` blocks of 1024 bytes are 4 GiB. Smaller places are left
        // out.
        if counts && size > 4 << 20 && (used >= FULL || left * 1024 < LITTLE) {
            found.push(What::Full {
                place: place.to_string(),
                left: left * 1024,
            });
        }
    }
    found
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// Returns what is wrong with the drives right now: those that say they are
    /// failing, and those with at least three read or write errors in the last
    /// day. Room on the disks is not part of it.
    pub(super) fn trouble_with_drives(&self) -> Vec<What> {
        let objects = self.look_up(
            "busctl --json=short call org.freedesktop.UDisks2 /org/freedesktop/UDisks2 \
             org.freedesktop.DBus.ObjectManager GetManagedObjects",
        );
        let mut found = failing(&objects.stdout);
        // Pulling out a stick looks the same, so only drives that stay in.
        // The script counts the errors of each device, goes from a partition to
        // the disk it is on, and names the disk only when the kernel says that
        // it can not be taken out ("removable" is 0).
        let errors = self.look_up(
            "journalctl -k --since -1day -q --no-pager -o cat 2>/dev/null \
             | grep -oE 'I/O error, dev [a-z0-9]+' | sort | uniq -c \
             | while read -r many _ _ _ dev; do \
                 disk=$(basename \"$(readlink -f \"/sys/class/block/$dev/..\")\"); \
                 [ \"$disk\" = block ] && disk=$dev; \
                 [ \"$(cat \"/sys/block/$disk/removable\" 2>/dev/null)\" = 0 ] \
                   && [ \"$many\" -ge 3 ] && echo \"$disk\"; \
               done | sort -u",
        );
        for drive in errors.stdout.lines().map(str::trim) {
            if !drive.is_empty() && !drive.starts_with("loop") {
                found.push(What::Errors {
                    drive: drive.to_string(),
                });
            }
        }
        found
    }

    /// Returns what was kept from the last look. Nothing kept, or something
    /// that can not be read, gives an empty record.
    fn seen_trouble(&self) -> Seen {
        let kept = self.parts.memory.get_value(KEY).ok().flatten();
        kept.and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default()
    }

    /// Stores the record. Returns false if that did not work.
    fn keep_trouble(&self, seen: &Seen) -> bool {
        let text = serde_json::to_string(seen).unwrap_or_default();
        self.parts.memory.set(KEY, &text).is_ok()
    }

    /// Looks at the drives, unless the last look was less than four hours ago.
    /// Quiet work: the result is only stored.
    ///
    /// The one exception is a failing drive that was not shown yet. It appears on
    /// the desktop, if the user lets Paco bring such things up.
    pub(super) fn look_for_trouble(&self) {
        let mut seen = self.seen_trouble();
        let now = Local::now().timestamp_millis();
        if (0..LOOK_AGAIN).contains(&(now - seen.at_ms)) {
            return;
        }
        let df = self.look_up(WHAT_FILLS_UP);
        seen.at_ms = now;
        seen.now = self.trouble_with_drives();
        seen.now.extend(full(&df.stdout));
        // What is over counts as new when it comes back.
        let names: Vec<String> = seen.now.iter().map(What::name).collect();
        seen.told.retain(|name, _| names.contains(name));
        seen.shown.retain(|name| names.contains(name));
        let new = seen.now.iter().find(|what| {
            matches!(what, What::Failing { .. }) && !seen.shown.contains(&what.name())
        });
        let topic = Topic::all(Kind::Trouble);
        if let Some(what) = new.filter(|_| self.may_bring_up(&topic, true)) {
            let says = notification(&what.with_the_hello(), true);
            let name = what.name();
            // Only counts as shown when the desktop really took it. Otherwise
            // it is tried again after the next look.
            if self.look_up(&says).success() {
                seen.shown.push(name);
            }
        }
        self.keep_trouble(&seen);
    }

    /// Returns a sentence for the hello, or None if there is nothing to say now.
    ///
    /// One thing at a time, the worst first, and each only again after a few days.
    /// Nothing is said in a private chat or when the user does not want it.
    pub(super) fn trouble_to_tell(&self) -> Option<String> {
        let topic = Topic::all(Kind::Trouble);
        if self.is_private() || !self.may_bring_up(&topic, true) {
            return None;
        }
        let mut seen = self.seen_trouble();
        let now = Local::now().timestamp_millis();
        let what = seen.now.iter().find(|what| {
            let told = seen.told.get(&what.name());
            told.is_none_or(|at| now - at > what.again_after())
        })?;
        let (name, says) = (what.name(), what.with_the_hello());
        let about = match what {
            What::Full { .. } => "full",
            _ => "drive",
        };
        seen.told.insert(name, now);
        // Said only when it could be stored that it was said. Otherwise it
        // would come with every hello.
        if !self.keep_trouble(&seen) {
            return None;
        }
        // Remembered as the thing brought up last, for an answer such as "don't
        // tell me about this".
        self.brought_up.replace(Some(Topic {
            about: about.into(),
            ..topic
        }));
        Some(says)
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Drives with a failing SMART state or worn-out memory are found. A
    /// healthy one and one that is only warm are not.
    #[test]
    fn a_drive_that_says_it_is_failing() {
        let objects = r#"{"type":"a{oa{sa{sv}}}","data":[{
          "/d/Old": {"org.freedesktop.UDisks2.Drive": {
              "Vendor": {"type":"s","data":""}, "Model": {"type":"s","data":"Rust 2000"}},
            "org.freedesktop.UDisks2.Drive.Ata": {
              "SmartEnabled": {"type":"b","data":true}, "SmartFailing": {"type":"b","data":true}}},
          "/d/Fine": {"org.freedesktop.UDisks2.Drive": {"Model": {"type":"s","data":"Fine"}},
            "org.freedesktop.UDisks2.Drive.Ata": {
              "SmartEnabled": {"type":"b","data":true}, "SmartFailing": {"type":"b","data":false}}},
          "/d/Warm": {"org.freedesktop.UDisks2.Drive": {"Model": {"type":"s","data":"Warm"}},
            "org.freedesktop.UDisks2.NVMe.Controller": {
              "SmartCriticalWarning": {"type":"as","data":["temperature"]}}},
          "/d/Worn": {"org.freedesktop.UDisks2.Drive": {"Model": {"type":"s","data":"Worn"}},
            "org.freedesktop.UDisks2.NVMe.Controller": {
              "SmartCriticalWarning": {"type":"as","data":["spare"]}}},
          "/b/sda1": {"org.freedesktop.UDisks2.Block": {"Drive": {"type":"o","data":"/d/Old"}},
            "org.freedesktop.UDisks2.Filesystem": {"MountPoints": {"type":"aay","data":[[47,0]]}}}
        }]}"#;
        assert_eq!(
            failing(objects),
            [
                What::Failing {
                    drive: "Rust 2000".into(),
                    system: true
                },
                What::Failing {
                    drive: "Worn".into(),
                    system: false
                },
            ]
        );
        assert!(failing("").is_empty());
    }

    /// A full system disk counts. A small boot partition, a stick and a disk
    /// with enough room do not.
    #[test]
    fn full_enough_to_matter() {
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\n\
                  /dev/sda2 100000000 97000000 3000000 97% /\n\
                  /dev/sda1 1000000 990000 10000 99% /boot/efi\n\
                  /dev/sdb1 100000000 99000000 1000000 99% /media/sam/STICK\n\
                  /dev/sda3 500000000 300000000 200000000 60% /home\n";
        let found = full(df);
        assert_eq!(
            found,
            [What::Full {
                place: "/".into(),
                left: 3_000_000 * 1024
            }]
        );
    }
}

// END OF FILE
