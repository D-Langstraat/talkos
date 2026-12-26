//! What Ubuntu's package tools say about their own work: how far they are,
//! how it ended, and which of their lines help nobody.

use super::runner::Outcome;
use crate::t;

/// How far an install or an update is, counted from its lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    packages: usize,
    got: usize,
    unpacked: usize,
    set_up: usize,
}

impl Progress {
    pub fn read(&mut self, line: &str) {
        if let Some(tally) = Tally::read(line) {
            *self = Self {
                packages: tally.newer + tally.added,
                ..Self::default()
            };
        } else if line.starts_with("Get:") {
            self.got += 1;
        } else if line.starts_with("Unpacking ") {
            self.unpacked += 1;
        } else if line.starts_with("Setting up ") {
            self.set_up += 1;
        }
    }

    /// From 0 to 1. Getting, unpacking and setting up count the same.
    pub fn share(&self) -> Option<f32> {
        if self.packages == 0 {
            return None;
        }
        let of_all = |count: usize| count.min(self.packages) as f32 / self.packages as f32;
        let got = if self.unpacked > 0 {
            1.0
        } else {
            of_all(self.got)
        };
        Some((got + of_all(self.unpacked) + of_all(self.set_up)) / 3.0)
    }

    /// "Installing 54 of 176"
    pub fn in_words(&self) -> Option<String> {
        let all = self.packages;
        if all == 0 {
            return None;
        }
        Some(if self.set_up > 0 {
            t!(
                "packages.setting_up_of",
                done = self.set_up.min(all),
                all = all
            )
        } else if self.unpacked > 0 {
            t!(
                "packages.unpacking_of",
                done = self.unpacked.min(all),
                all = all
            )
        } else if self.got > 0 {
            t!("packages.getting_of", done = self.got.min(all), all = all)
        } else {
            return None;
        })
    }
}

/// "3 upgraded, 1 newly installed, 0 to remove and 2 not upgraded."
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Tally {
    newer: usize,
    added: usize,
    gone: usize,
    waiting: usize,
}

impl Tally {
    fn read(line: &str) -> Option<Self> {
        let line = line.trim();
        // "Upgrading: 1, Installing: 2, Reinstalling: 1, Removing: 0, Not Upgrading: 3"
        if line.starts_with("Upgrading: ") && line.contains("Not Upgrading: ") {
            let of = |name: &str| {
                line.split(", ")
                    .filter_map(|part| part.split_once(": "))
                    .find(|(key, _)| *key == name)
                    .and_then(|(_, count)| count.parse().ok())
                    .unwrap_or(0)
            };
            return Some(Self {
                newer: of("Upgrading"),
                added: of("Installing") + of("Reinstalling"),
                gone: of("Removing"),
                waiting: of("Not Upgrading"),
            });
        }
        let numbers: Vec<usize> = line
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        // apt-get's own line.
        let whole = line.contains(" upgraded, ") && line.ends_with("not upgraded.");
        (whole && numbers.len() >= 4).then(|| Self {
            newer: numbers[0],
            added: numbers[1],
            gone: numbers[2],
            waiting: numbers[numbers.len() - 1],
        })
    }
}

/// How an update of everything ended, in its own numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Updated {
    tally: Option<Tally>,
    /// What went because nothing needed it, and "210 MB" that this freed.
    left_over: Option<(usize, Option<String>)>,
    /// The list of what is new couldn't be fetched, or not all of it.
    /// apt-get counts that as a success.
    old_list: bool,
}

impl Updated {
    /// `None` for anything but an update that went through.
    pub fn of(command: &str, outcome: &Outcome) -> Option<String> {
        let said = format!("{}\n{}", outcome.stdout, outcome.stderr);
        let found = Self::read(command, &said).filter(|_| outcome.success())?;
        Some(found.in_words())
    }

    fn read(command: &str, output: &str) -> Option<Self> {
        // Each of these says once how it went, in this order.
        let mut told: Vec<bool> = Vec::new();
        for part in command.split(['&', ';', '|', '\n']) {
            let mut words = part.split_whitespace().skip_while(|w| *w == "sudo");
            if !matches!(words.next(), Some("apt" | "apt-get")) {
                continue;
            }
            match words.find(|w| !w.starts_with('-')) {
                Some("upgrade" | "full-upgrade" | "dist-upgrade") => told.push(true),
                Some("autoremove") => told.push(false),
                Some("update" | "clean" | "autoclean") | None => {}
                Some(_) => return None,
            }
        }
        let tallies: Vec<(usize, Tally)> = output
            .lines()
            .enumerate()
            .filter_map(|(i, line)| Some((i, Tally::read(line)?)))
            .collect();
        if told.is_empty() || told.len() != tallies.len() {
            return None;
        }
        let of = |updates| {
            let at = told.iter().rposition(|t| *t == updates)?;
            Some(tallies[at])
        };
        let left_over = of(false).map(|(at, tally)| {
            let freed = output.lines().skip(at).find_map(freed);
            (tally.gone, freed)
        });
        Some(Self {
            tally: of(true).map(|(_, tally)| tally),
            left_over,
            old_list: output.contains("Failed to fetch")
                || output.contains("Some index files failed to download"),
        })
    }

    fn in_words(&self) -> String {
        let cleaned = match &self.left_over {
            None => String::new(),
            Some((0, _)) => t!("packages.nothing_was_left_over_to_clean").to_string(),
            Some((count, freed)) => {
                let gone = match count {
                    1 => "1 package that nothing needed is gone".to_string(),
                    n => t!("packages.packages_that_nothing_needed_are_gone", count = n),
                };
                match freed {
                    Some(size) => t!("packages.which_freed", gone = gone, size = size),
                    None => format!("{gone}."),
                }
            }
        };
        let Some(tally) = self.tally else {
            return cleaned;
        };
        let mut says = self.updates_in_words(tally);
        if !cleaned.is_empty() {
            says.push(' ');
            says.push_str(&cleaned);
        }
        says
    }

    fn updates_in_words(&self, tally: Tally) -> String {
        let Tally {
            newer,
            added,
            waiting,
            ..
        } = tally;
        let mut says = match newer {
            0 if self.old_list => return t!("packages.i_couldnt_reach_the_internet_to").into(),
            0 => t!("packages.everything_that_can_be_updated_already").to_string(),
            1 => t!("packages.done_1_package_has_its_newest").to_string(),
            n => t!(
                "packages.done_packages_have_their_newest_version",
                count = n
            ),
        };
        match added {
            0 => {}
            1 => says.push_str(t!("packages.1_new_one_came_with_them")),
            n => says.push_str(&t!("packages.new_ones_came_with_them", count = n)),
        }
        match waiting {
            0 => {}
            1 => says.push_str(t!("packages.1_more_waits_until_its_ready")),
            n => says.push_str(&t!("packages.more_wait_until_theyre_ready_for", count = n)),
        }
        if self.old_list {
            says.push_str(t!("packages.i_couldnt_reach_the_internet_to_2"));
        }
        says
    }
}

/// "After this operation, 210 MB disk space will be freed." and the newer
/// "  Freed space: 210 MB".
fn freed(line: &str) -> Option<String> {
    let line = line.trim();
    let size = line.strip_prefix("Freed space: ").or_else(|| {
        line.strip_prefix("After this operation, ")?
            .strip_suffix(" disk space will be freed.")
    })?;
    Some(size.trim().to_string())
}

/// Output without the lines that these tools write for programmers.
pub fn without_noise(output: &str) -> String {
    const NOISE: &[&str] = &[
        "WARNING: apt does not have a stable CLI interface",
        "debconf: unable to initialize frontend",
        "debconf: (",
        "debconf: falling back to frontend",
        "debconf: delaying package configuration",
        "dpkg-preconfigure: unable to re-open stdin",
    ];
    if !NOISE.iter().any(|noise| output.contains(noise)) {
        return output.to_string();
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut after_noise = true;
    for line in output.lines() {
        if NOISE
            .iter()
            .any(|noise| line.trim_start().starts_with(noise))
        {
            after_noise = true;
        } else if !(line.trim().is_empty() && after_noise) {
            kept.push(line);
            after_noise = line.trim().is_empty();
        }
    }
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: &str = "sudo apt update && sudo apt upgrade -y";

    fn says(output: &str) -> String {
        Updated::read(BOTH, output).unwrap().in_words()
    }

    #[test]
    fn an_update_is_told_in_its_own_numbers() {
        for (output, words) in [
            (
                "Reading package lists...\n176 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\nSetting up x",
                "Done. 176 packages have their newest version.",
            ),
            (
                "Summary:\n  Upgrading: 1, Installing: 2, Reinstalling: 0, Removing: 0, Not Upgrading: 3\n",
                "Done. 1 package has its newest version. 2 new ones came with them. 3 more wait until they're ready for everyone.",
            ),
            (
                "0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
                "Everything that can be updated already is.",
            ),
            (
                "W: Failed to fetch http://archive.ubuntu.com/x  Temporary failure resolving\n0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
                "I couldn't reach the internet to ask what's new, so nothing was updated.",
            ),
            (
                "W: Some index files failed to download.\n4 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
                "Done. 4 packages have their newest version. I couldn't reach the internet to ask for anything newer.",
            ),
        ] {
            assert_eq!(says(output), words);
        }
        const ALL: &str =
            "sudo apt-get update && sudo apt-get upgrade -y && sudo apt-get autoremove -y";
        let up = "5 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\n";
        for (down, words) in [
            (
                "0 upgraded, 0 newly installed, 3 to remove and 0 not upgraded.\nAfter this operation, 210 MB disk space will be freed.",
                "Done. 5 packages have their newest version. 3 packages that nothing needed are gone, which freed 210 MB.",
            ),
            (
                "0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.",
                "Done. 5 packages have their newest version. Nothing was left over to clean up.",
            ),
        ] {
            let found = Updated::read(ALL, &format!("{up}Setting up x\n{down}")).unwrap();
            assert_eq!(found.in_words(), words);
        }
        assert_eq!(
            Updated::read(
                "sudo apt-get autoremove -y",
                "0 upgraded, 0 newly installed, 1 to remove and 0 not upgraded.\nAfter this operation, 5,120 kB disk space will be freed."
            )
            .unwrap()
            .in_words(),
            "1 package that nothing needed is gone, which freed 5,120 kB."
        );
        // One of the two didn't say how it went, so it isn't told.
        assert_eq!(Updated::read(ALL, up), None);
        // An install has a line like that too, and is no update.
        let line = "0 upgraded, 1 newly installed, 0 to remove and 9 not upgraded.";
        assert_eq!(Updated::read("sudo apt-get install -y vlc", line), None);
        assert_eq!(Updated::read("echo apt upgrade", line), None);
        assert_eq!(Updated::read(BOTH, "no such line"), None);
    }

    #[test]
    fn an_install_is_counted() {
        let mut progress = Progress::default();
        progress.read("Reading package lists...");
        assert_eq!((progress.share(), progress.in_words()), (None, None));
        progress.read("2 upgraded, 1 newly installed, 0 to remove and 0 not upgraded.");
        assert_eq!(progress.share(), Some(0.0));
        let mut last = 0.0;
        for (line, words) in [
            ("Get:1 http://archive.ubuntu.com x", "Getting 1 of 3"),
            ("Get:2 http://archive.ubuntu.com y", "Getting 2 of 3"),
            ("Unpacking x (2) over (1) ...", "Unpacking 1 of 3"),
            ("Unpacking y (2) over (1) ...", "Unpacking 2 of 3"),
            ("Unpacking z (2) ...", "Unpacking 3 of 3"),
            ("Setting up x (2) ...", "Setting up 1 of 3"),
            ("Setting up y (2) ...", "Setting up 2 of 3"),
            ("Setting up z (2) ...", "Setting up 3 of 3"),
        ] {
            progress.read(line);
            assert_eq!(progress.in_words().as_deref(), Some(words));
            assert!(progress.share().unwrap() > last, "{line}");
            last = progress.share().unwrap();
        }
        assert_eq!(last, 1.0);
    }

    #[test]
    fn lines_for_programmers_stay_out() {
        let output = "Setting up x (1) ...\n\nWARNING: apt does not have a stable CLI interface. Use with caution in scripts.\n\n\
                      debconf: unable to initialize frontend: Dialog\n\
                      debconf: (This frontend requires a controlling tty.)\n\
                      debconf: falling back to frontend: Readline\nE: Something real";
        assert_eq!(
            without_noise(output),
            "Setting up x (1) ...\n\nE: Something real"
        );
        assert_eq!(without_noise("a\n\n\nb\n"), "a\n\n\nb\n");
    }
}
