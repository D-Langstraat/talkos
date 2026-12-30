// ============================================================================
// File: talkos-core/src/core/exec/packages.rs
// Module: Package Tools (reading their output)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what Ubuntu's package tools say about their own work: how far they
// are, how it ended, and which of their lines help nobody.
//
//   - It knows apt, snap, flatpak, timeshift and TalkOS's own snapshot tool.
//   - Nothing is run here. All of it works on the lines that a tool printed.
//   - Output that nobody here understands gives None, so that nothing is
//     claimed about it.
//   - Limit: the lines are looked for in English.
// ============================================================================

use super::runner::Outcome;
use crate::t;

/// How far an install or an update is, counted from its lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    /// How many packages there are to do, from the line in which apt says so.
    packages: usize,
    /// How many were downloaded.
    got: usize,
    unpacked: usize,
    set_up: usize,
}

// ============================================================================
// Public API: How Far It Is
// ============================================================================

impl Progress {
    /// Takes one more line of the output into account. Lines that say nothing
    /// about it are passed over.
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

    /// Returns how far it is, from 0 to 1, or None before apt has said how many
    /// there are. Getting, unpacking and setting up count the same.
    pub fn share(&self) -> Option<f32> {
        if self.packages == 0 {
            return None;
        }
        let of_all = |count: usize| count.min(self.packages) as f32 / self.packages as f32;
        // Some packages may be here already, so they are never fetched. Once
        // unpacking has begun, all of them are there.
        let got = if self.unpacked > 0 {
            1.0
        } else {
            of_all(self.got)
        };
        Some((got + of_all(self.unpacked) + of_all(self.set_up)) / 3.0)
    }

    /// Returns the step in words, such as "Unpacking 54 of 176", or None before
    /// the first one.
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

/// The counts that apt gives in one line: "3 upgraded, 1 newly installed, 0 to
/// remove and 2 not upgraded."
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Tally {
    newer: usize,
    added: usize,
    gone: usize,
    waiting: usize,
}

impl Tally {
    /// Reads such a line, in the form of apt or of apt-get. Returns None for
    /// any other line.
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
    /// Apps that came as a snap or a flatpak and are newer now. `None` when
    /// nobody looked.
    apps: Option<Vec<String>>,
    /// A snapshot was made first.
    snapshot: bool,
    /// One comes before every update from now on.
    always: bool,
    /// Something else ran along, and what it said nobody here understands.
    more: bool,
}

// ============================================================================
// Public API: How an Update Ended
// ============================================================================

impl Updated {
    /// Reads how an update ended. Returns None for anything but an update that
    /// went through and that is understood.
    pub fn of(command: &str, outcome: &Outcome) -> Option<Self> {
        let said = format!("{}\n{}", outcome.stdout, outcome.stderr);
        Self::read(command, &said).filter(|_| outcome.success())
    }

    /// Returns true if this tells of an update, and not only of what came before
    /// it.
    pub fn is_one(&self) -> bool {
        self.tally.is_some() || self.apps.is_some() || self.left_over.is_some()
    }

    /// Joins all the steps of one job, each with its command and what came of it.
    /// None if none of them was an update.
    pub fn of_all<'a>(steps: impl Iterator<Item = (&'a str, &'a Outcome)>) -> Option<Self> {
        let all = steps.fold(None, |all, (command, outcome)| {
            Self::with(all, Self::of(command, outcome))
        });
        all.filter(Self::is_one)
    }

    /// Joins what two steps brought. `other` is the later one. If one of them is
    /// None, the answer is the other.
    pub fn with(one: Option<Self>, other: Option<Self>) -> Option<Self> {
        let (Some(one), Some(other)) = (one.clone(), other.clone()) else {
            return one.or(other);
        };
        let tally = match (one.tally, other.tally) {
            (Some(a), Some(b)) => Some(Tally {
                newer: a.newer + b.newer,
                added: a.added + b.added,
                gone: a.gone + b.gone,
                // The later one knows best what still waits, so this isn't
                // added up.
                waiting: b.waiting,
            }),
            (a, b) => a.or(b),
        };
        let apps = match (one.apps, other.apps) {
            (Some(a), Some(b)) => Some([a, b].concat()),
            (a, b) => a.or(b),
        };
        Some(Self {
            tally,
            left_over: other.left_over.or(one.left_over),
            old_list: one.old_list || other.old_list,
            apps,
            snapshot: one.snapshot || other.snapshot,
            always: one.always || other.always,
            more: one.more || other.more,
        })
    }

    /// Reads the output of a whole command line. Returns None if it does
    /// something else too that has numbers of its own, or if a part didn't say
    /// how it went.
    fn read(command: &str, output: &str) -> Option<Self> {
        // First the command: which tools ran, and which of them have to say how
        // it went. `true` stands for an upgrade and `false` for cleaning up.
        // Each of these says once how it went, in this order.
        let mut told: Vec<bool> = Vec::new();
        let (mut snaps, mut flatpaks, mut more) = (false, false, false);
        let (mut snapshot, mut always) = (false, false);
        for part in command.split(['&', ';', '|', '\n']) {
            let mut words = part.split_whitespace().skip_while(|w| *w == "sudo");
            let program = words.next();
            let what = words.find(|w| !w.starts_with('-'));
            match (program, what) {
                (None, _) => {}
                (Some("snap"), Some("refresh")) => snaps = true,
                (Some("flatpak"), Some("update")) => flatpaks = true,
                (Some("timeshift"), _) if part.contains("--create") => snapshot = true,
                // With nothing new there was nothing to make one for.
                (Some(tool), Some("make")) if tool.ends_with("/snapshot") => {
                    snapshot = output.contains("snapshot 2") || output.contains("snapshot from 2");
                }
                (Some(tool), Some("on")) if tool.ends_with("/snapshot") => always = true,
                (Some("apt" | "apt-get"), what) => match what {
                    Some("upgrade" | "full-upgrade" | "dist-upgrade") => told.push(true),
                    Some("autoremove") => told.push(false),
                    Some("update" | "clean" | "autoclean") | None => {}
                    Some(_) => return None,
                },
                (Some("true" | "echo" | "cd"), _) => {}
                _ => more = true,
            }
        }
        // Then the output. There has to be one line with counts for each tool
        // that gives one, or it isn't clear which belongs to which.
        let tallies: Vec<(usize, Tally)> = output
            .lines()
            .enumerate()
            .filter_map(|(i, line)| Some((i, Tally::read(line)?)))
            .collect();
        let apps = apps_in(output, snaps, flatpaks)?;
        let nothing = told.is_empty() && apps.is_none() && !snapshot && !always;
        if nothing || told.len() != tallies.len() {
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
            apps,
            snapshot,
            always,
            more,
        })
    }

    /// Returns how it went, in sentences for a person.
    pub fn in_words(&self) -> String {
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
        let mut says = match self.tally {
            Some(tally) => self.updates_in_words(tally),
            None if self.apps.is_some() => self.apps_in_words(true),
            None => return cleaned,
        };
        if self.snapshot {
            says.push(' ');
            says.push_str(match self.always {
                true => t!("packages.snapshot_first_and_always"),
                false => t!("packages.snapshot_first"),
            });
        }
        if !cleaned.is_empty() {
            says.push(' ');
            says.push_str(&cleaned);
        }
        says
    }

    /// Returns what the apps did: "6 apps are newer too: Firefox, Thunderbird and
    /// 4 more." `alone` is for when that is told first and not after the packages.
    fn apps_in_words(&self, alone: bool) -> String {
        const NAMED: usize = 3;
        let apps = self.apps.as_deref().unwrap_or_default();
        let more = apps.len().saturating_sub(NAMED);
        let names = apps.iter().take(NAMED).cloned().collect::<Vec<_>>();
        let names = match more {
            0 => names.join(", "),
            more => t!("packages.and_more", names = names.join(", "), count = more),
        };
        match (apps.len(), alone) {
            (0, true) => t!("packages.the_apps_are_new_already").into(),
            (0, false) => String::new(),
            (count, true) => t!("packages.apps_updated", count = count, names = names),
            (count, false) => t!("packages.apps_too", count = count, names = names),
        }
    }

    /// Returns what the packages did, with the apps in it.
    fn updates_in_words(&self, tally: Tally) -> String {
        let Tally {
            newer,
            added,
            waiting,
            ..
        } = tally;
        let mut says = match newer {
            0 if self.old_list && self.apps.as_deref().unwrap_or_default().is_empty() => {
                return t!("packages.i_couldnt_reach_the_internet_to").into()
            }
            // What the apps did comes first, and "everything" only when
            // nothing else ran along.
            0 if self.apps.as_ref().is_some_and(|apps| !apps.is_empty()) => {
                [&self.apps_in_words(true), t!("packages.the_rest_is_new")].join(" ")
            }
            0 if self.more => t!("packages.the_packages_are_new").to_string(),
            0 => t!("packages.everything_that_can_be_updated_already").to_string(),
            1 => t!("packages.done_1_package_has_its_newest").to_string(),
            n => t!(
                "packages.done_packages_have_their_newest_version",
                count = n
            ),
        };
        if newer > 0 {
            says = [says, self.apps_in_words(false)].join(" ");
            says.truncate(says.trim_end().len());
        }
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

// ============================================================================
// Public API: One Package, and the Output Itself
// ============================================================================

/// Returns the newest line about one package or app, and whether it is
/// through. None if no line is about it.
///
/// "Setting up" is the last that apt does.
pub fn how_it_went(output: &str, name: &str) -> Option<(bool, String)> {
    let name = name.to_lowercase();
    let is_it = |word: &str| {
        let word = word.to_lowercase();
        // "firefox:amd64", "org.gimp.GIMP", "libreoffice-core" for LibreOffice.
        let word = word.split(':').next().unwrap_or_default();
        word == name
            || word.rsplit('.').next() == Some(name.as_str())
            || word
                .strip_prefix(&name)
                .is_some_and(|rest| rest.starts_with('-'))
    };
    let about: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| line.split_whitespace().any(is_it))
        .collect();
    let line = about.last()?;
    let through = line.starts_with("Setting up ")
        || line.ends_with(" refreshed")
        || line.ends_with(" installed")
        || line.contains("[✓]")
        || line.starts_with("Removing ")
        || line.contains("is already the newest version");
    Some((through, line.to_string()))
}

/// Returns the apps that are newer now, by their names.
///
/// `snaps` and `flatpaks` say which of the two ran. The outer None is for an
/// answer that nobody here understands. The inner one says that none ran.
fn apps_in(output: &str, snaps: bool, flatpaks: bool) -> Option<Option<Vec<String>>> {
    if !snaps && !flatpaks {
        return Some(None);
    }
    let mut apps = Vec::new();
    // Whether each of the two has said how it went. One that didn't run has
    // nothing to say.
    let mut told = [!snaps, !flatpaks];
    for line in output.lines().map(str::trim) {
        // "firefox 133.0-1 from Mozilla** refreshed"
        if line.ends_with(" refreshed") && line.contains(" from ") {
            apps.extend(line.split_whitespace().next().map(str::to_string));
            told[0] = true;
        }
        told[0] |= line.contains("All snaps up to date");
        // " 1. [x] org.gimp.GIMP  stable  u  flathub", often with a check mark
        // instead of the x.
        let mark = ["[✓] ", "[x] "].iter().find_map(|m| line.split_once(m));
        if let Some((_, rest)) = mark.filter(|_| flatpaks) {
            let id = rest.split_whitespace().next().unwrap_or_default();
            // Parts that apps share are updated as well. Nobody knows them by
            // name.
            let part = [
                ".Platform",
                ".Locale",
                ".Sdk",
                ".GL.",
                ".Extension",
                ".Codecs",
            ];
            if !part.iter().any(|p| id.contains(p)) {
                apps.extend(id.rsplit('.').next().map(str::to_string));
            }
        }
        told[1] |= line.contains("Nothing to do") || line.contains("Updates complete");
    }
    // Snaps say nothing at all when there was nothing and no terminal.
    told.iter().all(|t| *t).then_some(Some(apps))
}

/// Returns the size from a line that says how much room was freed: "After this
/// operation, 210 MB disk space will be freed." or the newer "  Freed space:
/// 210 MB". None for any other line.
fn freed(line: &str) -> Option<String> {
    let line = line.trim();
    let size = line.strip_prefix("Freed space: ").or_else(|| {
        line.strip_prefix("After this operation, ")?
            .strip_suffix(" disk space will be freed.")
    })?;
    Some(size.trim().to_string())
}

/// Returns the output without the lines that these tools write for
/// programmers. Empty lines around those go as well.
pub fn without_noise(output: &str) -> String {
    const NOISE: &[&str] = &[
        "WARNING: apt does not have a stable CLI interface",
        "debconf: unable to initialize frontend",
        "debconf: (",
        "debconf: falling back to frontend",
        "debconf: delaying package configuration",
        "dpkg-preconfigure: unable to re-open stdin",
    ];
    // Without any of these the output stays exactly as it is, empty lines too.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: &str = "sudo apt update && sudo apt upgrade -y";

    /// Returns the words for the output of an update of all packages.
    fn says(output: &str) -> String {
        Updated::read(BOTH, output).unwrap().in_words()
    }

    /// Checks the words for updates of packages, with and without cleaning up.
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

    /// Checks updates with apps and snapshots, in one line and in steps.
    #[test]
    fn every_part_of_an_update_is_told() {
        const ALL: &str = "sudo timeshift --create --scripted && sudo apt-get update && \
                           sudo apt-get upgrade -y && sudo snap refresh";
        let none = "0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\n";
        let some = "2 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\n";
        let snaps = "reader 1.2 from Vell Books** refreshed\nkites 3 from Low Wind✓ refreshed\n";
        for (output, words) in [
            (
                format!("{none}{snaps}"),
                "Done. 2 apps are newer now: reader, kites. The rest had its newest version. There's a snapshot from before it.",
            ),
            (
                format!("{some}{snaps}"),
                "Done. 2 packages have their newest version. 2 apps too: reader, kites. There's a snapshot from before it.",
            ),
            (
                format!("{none}All snaps up to date.\n"),
                "Everything that can be updated already is. There's a snapshot from before it.",
            ),
        ] {
            assert_eq!(Updated::read(ALL, &output).unwrap().in_words(), words);
        }
        // What the apps did isn't in there, so nothing is said about them.
        assert_eq!(Updated::read(ALL, none), None);
        // Another tool ran along.
        let also = "sudo apt upgrade -y && sudo fwupdmgr update";
        assert_eq!(
            Updated::read(also, none).unwrap().in_words(),
            "The packages have their newest version already."
        );
        // The same in steps.
        let step = |out: &str| Outcome {
            exit_code: Some(0),
            stdout: out.into(),
            ..Outcome::default()
        };
        let (first, then) = (step(none), step(snaps));
        let steps = [
            ("sudo apt upgrade -y", &first),
            ("sudo snap refresh", &then),
        ];
        assert_eq!(
            Updated::of_all(steps.into_iter()).unwrap().in_words(),
            "Done. 2 apps are newer now: reader, kites. The rest had its newest version."
        );
        // Switched on along the way, with the tool that TalkOS brings.
        let made = step("Made the snapshot 2026-12-26_10-00-00.");
        let quiet = step("");
        let steps = [
            ("sudo /usr/lib/talkos/snapshot on", &quiet),
            ("sudo /usr/lib/talkos/snapshot make updates 1", &made),
            ("sudo apt-get upgrade -y", &first),
        ];
        assert_eq!(
            Updated::of_all(steps.into_iter()).unwrap().in_words(),
            "Everything that can be updated already is. There's a snapshot from before it, and each update starts with one from now on."
        );
        // On its own it's no update.
        assert_eq!(Updated::of_all(steps[..2].iter().copied()), None);
        let flat = "Looking for updates…\n 1.  [✓] org.vell.Reader  stable  u  flathub\n 2.  [✓] org.vell.Platform.Locale  1  u  flathub\nUpdates complete.";
        assert_eq!(
            Updated::read("flatpak update -y", flat).unwrap().in_words(),
            "Done. 1 app is newer now: Reader."
        );
    }

    /// Checks that each line moves the progress on, up to the end.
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

    /// Checks that lines for programmers go, and that other output is not
    /// touched.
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

// END OF FILE
