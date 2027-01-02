// ============================================================================
// File: talkos-core/src/core/assistant/how_full.rs
// Module: How Full (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What a list of drives, as printed by `df`, comes to. It is handed to the
// model together with the list.
//
//   - Why: the fullest line of it is often a disc or an app's own image, and
//     those are always full, because nothing can be written there. "Which is
//     the fullest" is about the drives that can run out of room, and the
//     others only get a word.
// ============================================================================

/// One line of the list that names a place and how full it is.
struct Row<'a> {
    device: &'a str,
    /// The folder where the drive can be found.
    place: &'a str,
    /// In percent.
    used: u32,
}

use crate::t;

/// Reads the lines that have a percentage and a folder behind it. All others,
/// like the line with the titles, are skipped.
fn rows(printed: &str) -> Vec<Row<'_>> {
    let read = |line: &'_ str| -> Option<(String, usize)> {
        // The columns of `df` differ with its options, so the one with the
        // percentage is searched for instead of counted.
        let at = line.split_whitespace().position(|w| {
            w.strip_suffix('%')
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })?;
        Some((line.split_whitespace().nth(at)?.to_string(), at))
    };
    printed
        .lines()
        .filter_map(|line| {
            let (used, at) = read(line)?;
            let start = line.find(&used)? + used.len();
            Some(Row {
                device: line.split_whitespace().next().filter(|_| at > 0)?,
                place: line[start..].trim(),
                used: used.trim_end_matches('%').parse().ok()?,
            })
        })
        .filter(|row| row.place.starts_with('/'))
        .collect()
}

/// Returns whether it can only be read, like a disc or the image of an app.
/// Those are full from the start.
fn only_read(row: &Row) -> bool {
    ["/dev/sr", "/dev/cdrom", "/dev/loop", "squashfs"]
        .iter()
        .any(|start| row.device.starts_with(start))
        || row.place.starts_with("/snap/")
}

/// Returns whether it is a part of the memory, and gone when the computer is
/// switched off.
fn in_memory(row: &Row) -> bool {
    ["tmpfs", "udev", "devtmpfs", "efivarfs", "overlay", "none"].contains(&row.device)
        || ["/run", "/dev", "/sys", "/proc"]
            .iter()
            .any(|place| row.place.starts_with(place))
}

/// Returns the everyday words for a folder where a drive is: "/" is the drive
/// that Ubuntu is on.
fn in_plain_words(place: &str) -> String {
    match place {
        "/" => t!("how_full.of_ubuntu").to_string(),
        "/home" => t!("how_full.of_the_homes").to_string(),
        "/boot" | "/boot/efi" => t!("how_full.of_the_start", place = place),
        place => match place.rsplit_once('/') {
            Some((before, name)) if before.starts_with("/media") || before.starts_with("/mnt") => {
                t!("how_full.of_a_drive", name = name)
            }
            _ => place.to_string(),
        },
    }
}

/// Returns a sentence about the fullest drive for whoever answers a question
/// about the list, or None when `printed` is no such list.
pub(super) fn what_it_comes_to(printed: &str) -> Option<String> {
    let rows = rows(printed);
    let real = |row: &&Row| !only_read(row) && !in_memory(row);
    let fullest = rows.iter().filter(real).max_by_key(|row| row.used)?;
    let mut says = t!(
        "how_full.comes_to",
        place = in_plain_words(fullest.place),
        used = fullest.used
    );
    if let Some(always) = rows.iter().find(|r| only_read(r) && r.used > fullest.used) {
        says += &t!(
            "how_full.always_full",
            device = always.device,
            used = always.used
        );
    }
    Some(says)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
Filesystem      Size  Used Avail Use% Mounted on
tmpfs           1.6G  2.1M  1.6G   1% /run
/dev/mapper/vg-root   97G   31G   62G  34% /
/dev/sda2       1.9G  410M  1.4G  24% /boot
/dev/sdb1       932G  600G  332G  65% /media/ana/Old photos
/dev/sr0        6.2G  6.2G     0 100% /media/ana/Ubuntu 26.04 LTS amd64
/dev/loop3       75M   75M     0 100% /snap/core22/1033";

    /// Proves that a disc is never the answer, and is only mentioned.
    #[test]
    fn a_disc_is_always_full_and_no_answer() {
        let says = what_it_comes_to(LIST).unwrap();
        assert!(
            says.contains("the drive \"Old photos\", 65% full"),
            "{says}"
        );
        assert!(says.contains("/dev/sr0 shows 100%"), "{says}");
        let without: String = LIST.lines().take(4).collect::<Vec<_>>().join("\n");
        let says = what_it_comes_to(&without).unwrap();
        assert!(
            says.ends_with("the drive that Ubuntu is on, 34% full."),
            "{says}"
        );
    }

    /// Proves that a percentage alone doesn't make a list of drives.
    #[test]
    fn other_output_says_nothing() {
        for printed in ["", "3 packets, 0% packet loss", "a\nb", "50% done"] {
            assert_eq!(what_it_comes_to(printed), None, "{printed}");
        }
    }
}

// END OF FILE
