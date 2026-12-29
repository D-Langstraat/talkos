//! What someone would want to be told before they ask: a drive that says it
//! is failing, a disk that is nearly full, and a drive that can't read any
//! more. Looked at a few times a day, while nobody waits for anything, with
//! what the computer already knows about itself. Said with the hello, and a
//! failing drive once on the desktop too. Everything else can wait for the
//! question.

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

const KEY: &str = "trouble on this computer";
const AN_HOUR: i64 = 60 * 60 * 1000;
const LOOK_AGAIN: i64 = 4 * AN_HOUR;
const A_DAY: i64 = 24 * AN_HOUR;
/// Full enough that things begin to go wrong.
const FULL: u32 = 95;
const LITTLE: u64 = 2 << 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum What {
    /// The drive itself says so.
    Failing {
        drive: String,
        system: bool,
    },
    /// Reading or writing went wrong.
    Errors {
        drive: String,
    },
    Full {
        place: String,
        left: u64,
    },
}

impl What {
    fn name(&self) -> String {
        match self {
            What::Failing { drive, .. } => format!("failing {drive}"),
            What::Errors { drive } => format!("errors {drive}"),
            What::Full { place, .. } => format!("full {place}"),
        }
    }

    /// For "how is my computer doing?", in a row with others.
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

    /// Said again after this, while it lasts.
    fn again_after(&self) -> i64 {
        match self {
            What::Failing { .. } => 2 * A_DAY,
            What::Errors { .. } | What::Full { .. } => 5 * A_DAY,
        }
    }
}

fn place_in_words(place: &str) -> String {
    match place {
        "/" => t!("trouble.this_computers_disk").into(),
        "/home" => t!("trouble.the_disk_with_your_files").into(),
        place => t!("trouble.the_disk_at", place = place),
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    at_ms: i64,
    now: Vec<What>,
    /// Name, and when it was said.
    told: BTreeMap<String, i64>,
    shown: Vec<String>,
}

/// The bytes that the drive service has for text.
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

/// Drives that say they are failing, from what the drive service knows.
fn failing(objects: &str) -> Vec<What> {
    let all: Value = serde_json::from_str(objects).unwrap_or_default();
    let Some(all) = all["data"][0].as_object() else {
        return Vec::new();
    };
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

/// From `df -P`, with sizes in blocks of 1024.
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
        if counts && size > 4 << 20 && (used >= FULL || left * 1024 < LITTLE) {
            found.push(What::Full {
                place: place.to_string(),
                left: left * 1024,
            });
        }
    }
    found
}

impl Assistant {
    /// What is wrong with the drives right now.
    pub(super) fn trouble_with_drives(&self) -> Vec<What> {
        let objects = self.look_up(
            "busctl --json=short call org.freedesktop.UDisks2 /org/freedesktop/UDisks2 \
             org.freedesktop.DBus.ObjectManager GetManagedObjects",
        );
        let mut found = failing(&objects.stdout);
        // Pulling out a stick looks the same, so only drives that stay in.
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

    fn seen_trouble(&self) -> Seen {
        let kept = self.parts.memory.get_value(KEY).ok().flatten();
        kept.and_then(|kept| serde_json::from_str(&kept).ok())
            .unwrap_or_default()
    }

    fn keep_trouble(&self, seen: &Seen) -> bool {
        let text = serde_json::to_string(seen).unwrap_or_default();
        self.parts.memory.set(KEY, &text).is_ok()
    }

    /// Quiet work: a look at the drives, a few times a day.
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
            if self.look_up(&says).success() {
                seen.shown.push(name);
            }
        }
        self.keep_trouble(&seen);
    }

    /// For the hello: the worst first, and not every time.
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
        if !self.keep_trouble(&seen) {
            return None;
        }
        self.brought_up.replace(Some(Topic {
            about: about.into(),
            ..topic
        }));
        Some(says)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
