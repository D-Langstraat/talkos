//! What a loop or a short program is about, read from the names in its text.
//!
//! A loop with a variable, or ten lines of Python, name no file to a program
//! that reads commands. To a person they do: the folders and files they work
//! on stand there in quotes. Those are looked at before and kept, so that what
//! was done can be taken back, and nobody has to be asked first. Where the
//! text shows no such thing, or reaches out of this computer, `None` says so.

use std::path::{Path, PathBuf};

/// Whoever starts something else or talks to somebody can do more than change
/// a file.
const REACHES_OUT: &[&str] = &[
    "urllib",
    "requests",
    "http",
    "socket",
    "ftplib",
    "smtplib",
    "telnetlib",
    "subprocess",
    "os.system",
    "popen",
    "Popen",
    "pty",
    "ctypes",
    "exec(",
    "eval(",
    "__import__",
    "child_process",
    "Net::",
    "curl",
    "wget",
    "ssh",
    "scp",
    "nc",
    "/dev/tcp",
    "crontab",
    "systemctl",
    "os.kill",
];
/// Signs that a program works with files at all.
const WORKS_WITH_FILES: &[&str] = &[
    "open(", "write", "os.", "shutil", "pathlib", "Path(", "glob", "save", "to_csv", "rename", ">",
    "mv", "cp", "touch", "tee", "sed", "zip", "tar",
];
const A_PROGRAM: &[&str] = &["py", "sh", "pl", "rb", "js"];
const MOST_OF_A_PROGRAM: u64 = 256 * 1024;
const LONGEST_NAME: usize = 300;
/// How many folders deep one `cd` after the other is followed.
const MOST_CD: usize = 4;

/// What stands in there and is in the home folder or on a drive. A new name
/// counts too: that is where something will be. Empty when it is about no file.
pub fn files_in(commands: &[String], cwd: &Path, home: &Path) -> Option<Vec<PathBuf>> {
    let mut text = commands.join("\n");
    let mut found = Vec::new();
    let mut all_of_home = false;
    let bases = [cwd.to_path_buf(), home.to_path_buf()];
    for name in names_in(&text) {
        look_at(&name, &bases, home, &mut found, &mut all_of_home);
    }
    // `cd trips && python3 sum.py`: what comes after is in that folder, and
    // that one can be in another.
    let mut folders: Vec<PathBuf> = Vec::new();
    for _ in 0..MOST_CD {
        let more = found
            .iter()
            .filter(|path| !folders.contains(path) && path.is_dir());
        let more: Vec<PathBuf> = more.cloned().collect();
        if more.is_empty() {
            break;
        }
        there_in(&names_in(&text), &more, home, &mut found);
        folders.extend(more);
    }
    // One that isn't there can't be read, unless it is written just now.
    let missing = names_in(&text).into_iter().any(|name| {
        let ending = Path::new(&name)
            .extension()
            .unwrap_or_default()
            .to_string_lossy();
        A_PROGRAM.contains(&ending.as_ref())
            && !found
                .iter()
                .any(|path| path.ends_with(name.trim_start_matches(['~', '.', '/'])))
    });
    if missing && !text.contains('>') {
        return None;
    }
    // A program of theirs is read like one that was only just written.
    let programs = found.iter().filter(|path| {
        let ending = path.extension().unwrap_or_default().to_string_lossy();
        A_PROGRAM.contains(&ending.as_ref())
            && path
                .metadata()
                .is_ok_and(|about| about.len() <= MOST_OF_A_PROGRAM)
    });
    let programs: Vec<PathBuf> = programs.cloned().collect();
    for program in programs {
        let inside = std::fs::read_to_string(&program).ok()?;
        let beside = program.parent().unwrap_or(cwd).to_path_buf();
        for name in names_in(&inside) {
            look_at(
                &name,
                &[cwd.to_path_buf(), beside.clone()],
                home,
                &mut found,
                &mut all_of_home,
            );
        }
        there_in(&names_in(&inside), &folders, home, &mut found);
        text.push_str(&inside);
    }
    if REACHES_OUT.iter().any(|sign| has(&text, sign)) {
        return None;
    }
    if found.is_empty() {
        if !WORKS_WITH_FILES.iter().any(|sign| text.contains(sign)) {
            return Some(Vec::new());
        }
        if !all_of_home {
            return None;
        }
        // It goes through all of it, so all that they can see there counts.
        let entries = std::fs::read_dir(home).ok()?.flatten();
        found.extend(
            entries
                .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
                .map(|entry| entry.path()),
        );
    }
    found.sort();
    found.dedup();
    // "seed" is only the beginning of "seed list.txt".
    let all = found.clone();
    found.retain(|path| {
        let begins = |other: &PathBuf| {
            other != path
                && other
                    .to_string_lossy()
                    .starts_with(&*path.to_string_lossy())
                && !other.starts_with(path)
        };
        path.symlink_metadata().is_ok() || !all.iter().any(begins)
    });
    Some(found)
}

/// The word itself: "pty" is not in "empty".
fn has(text: &str, sign: &str) -> bool {
    let goes_on = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.match_indices(sign).any(|(at, _)| {
        let end = at + sign.len();
        let before = goes_on(text[..at].chars().next_back());
        let after = sign.ends_with(char::is_alphanumeric) && goes_on(text[end..].chars().next());
        !before && !after
    })
}

/// Every piece that could be a name: what stands between two quotes of a kind,
/// and each word by itself.
pub(super) fn names_in(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        for quote in ['"', '\'', '`'] {
            let pieces = line.split(quote).skip(1);
            for piece in pieces {
                // "-sOutputFile=my list.pdf"
                let value = piece.split_once('=').filter(|_| piece.starts_with('-'));
                names.extend(value.map(|(_, value)| value.to_string()));
                names.push(piece.to_string());
            }
        }
        let mut word = String::new();
        let mut letters = line.chars();
        while let Some(letter) = letters.next() {
            match letter {
                // "my\ letter.txt"
                '\\' => word.extend(letters.next()),
                letter if letter.is_whitespace() || "'\"`;&|()<>,[]=:".contains(letter) => {
                    names.push(std::mem::take(&mut word));
                }
                letter => word.push(letter),
            }
        }
        names.push(word);
    }
    names.retain(|name| !name.trim().is_empty() && name.len() <= LONGEST_NAME);
    names
}

/// Whether a name is only put together while it runs, and in the folder that
/// it runs in: "$f", "*.jpg", "{n}.txt", `name + ".txt"`.
pub(super) fn open_ends_in(text: &str) -> bool {
    names_in(text).iter().any(|name| {
        let name = name.trim();
        let end = name.strip_prefix('.').is_some_and(|end| {
            (1..=5).contains(&end.len()) && end.chars().all(char::is_alphanumeric)
        });
        // "50%" is a size, and "${HOME}/x" says where it is.
        let open = name.find(['*', '?', '$', '{']).or_else(|| {
            let at = name.find('%')?;
            name[at..]
                .chars()
                .nth(1)
                .filter(|c| c.is_ascii_alphanumeric())?;
            Some(at)
        });
        let here = open.is_some_and(|at| !name[..at].contains('/'));
        end || here && !name.starts_with("$HOME") && !name.starts_with("${HOME}")
    })
}

/// The same from folders that stand in the text themselves. What isn't there
/// yet will be inside of them, so that needs no place of its own.
fn there_in(names: &[String], folders: &[PathBuf], home: &Path, found: &mut Vec<PathBuf>) {
    for folder in folders {
        for name in names
            .iter()
            .filter(|name| !name.trim().starts_with(['/', '~', '$']))
        {
            let mut here = Vec::new();
            look_at(
                name,
                std::slice::from_ref(folder),
                home,
                &mut here,
                &mut false,
            );
            here.retain(|path| {
                path.symlink_metadata().is_ok() && path != folder && !found.contains(path)
            });
            found.extend(here);
        }
    }
}

fn look_at(
    name: &str,
    bases: &[PathBuf],
    home: &Path,
    found: &mut Vec<PathBuf>,
    all_of_home: &mut bool,
) {
    let name = name.trim().replace("${HOME}", "~").replace("$HOME", "~");
    // "~/Pictures/*.jpg" and "Trips/$year" are about the folder in front.
    let open_end = name.find(['*', '?', '$', '{', '%']);
    let name = match open_end {
        Some(at) => match name[..at].rfind('/') {
            Some(slash) => name[..slash].to_string(),
            None => return,
        },
        None => name,
    };
    if name.is_empty() || name.starts_with('-') || name == ".." {
        return;
    }
    let whole = match name.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(&name),
    };
    let places: Vec<PathBuf> = match whole.is_absolute() {
        // `home + "/Documents"` leaves only the second half here.
        true => vec![whole.clone(), home.join(name.trim_start_matches('/'))],
        false => bases.iter().map(|base| base.join(&whole)).collect(),
    };
    for place in places {
        let place: PathBuf = place.components().collect();
        if home.starts_with(&place) {
            *all_of_home |= place == home;
            continue;
        }
        let theirs = place.starts_with(home)
            || ["/media", "/mnt", "/run/media"]
                .iter()
                .any(|drives| place.starts_with(drives));
        if !theirs {
            continue;
        }
        let there = place.symlink_metadata().is_ok();
        let new = name.contains(['.', '/'])
            && !name.contains(char::is_control)
            && place
                .parent()
                .is_some_and(|folder| folder != home && folder.is_dir());
        if there || new {
            found.push(place);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join("Documents/garden")).unwrap();
        std::fs::create_dir_all(home.path().join("Pictures")).unwrap();
        std::fs::write(home.path().join("Documents/garden/seed list.txt"), "beans").unwrap();
        std::fs::write(
            home.path().join("Documents/count.py"),
            "print(open('Pictures/a.txt'))",
        )
        .unwrap();
        home
    }

    fn found(home: &Path, line: &str) -> Option<Vec<String>> {
        let files = files_in(&[line.to_string()], home, home)?;
        let short = |path: &PathBuf| path.strip_prefix(home).unwrap().display().to_string();
        Some(files.iter().map(short).collect())
    }

    #[test]
    fn a_program_names_what_it_is_about() {
        let home = a_home();
        let home = home.path();
        let says = |line: &str| found(home, line);
        let list = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(
            says(
                "python3 - <<'E'\np='Documents/garden/seed list.txt'\nopen(p,'a').write('peas')\nE"
            ),
            list(&["Documents/garden/seed list.txt"])
        );
        assert_eq!(
            says("python3 -c \"import os; h=os.path.expanduser('~'); open(h+'/Documents/garden/new.txt','w')\""),
            list(&["Documents/garden/new.txt"])
        );
        assert_eq!(
            says("for f in ~/Pictures/*.jpg; do mv \"$f\" \"${f%.jpg}.jpeg\"; done"),
            list(&["Pictures"])
        );
        assert_eq!(says("python3 -c 'print(3*4)'"), list(&[]));
        // Through all of it, so all that is in sight counts.
        assert_eq!(
            says("find ~ -name '*.txt' | while read -r f; do cp \"$f\" \"$f.old\"; done"),
            list(&["Documents", "Pictures"])
        );
    }

    #[test]
    fn a_name_is_looked_for_where_it_goes_first() {
        let home = a_home();
        let home = home.path();
        let trips = home.join("projects/trips");
        std::fs::create_dir_all(&trips).unwrap();
        std::fs::write(trips.join("sum.py"), "print(open('miles.csv').read())").unwrap();
        std::fs::write(trips.join("miles.csv"), "12").unwrap();
        for line in [
            "cd ~/projects/trips && python3 sum.py ~/Pictures/a.json",
            "cd projects && cd trips && python3 sum.py ~/Pictures/a.json",
        ] {
            let files = found(home, line).unwrap_or_default();
            for name in [
                "projects/trips/sum.py",
                "projects/trips/miles.csv",
                "Pictures/a.json",
            ] {
                assert!(files.iter().any(|file| file == name), "{line}: {files:?}");
            }
        }
        // It is read there, with all that it does.
        std::fs::write(trips.join("send.py"), "import requests").unwrap();
        assert_eq!(found(home, "cd ~/projects/trips && python3 send.py"), None);
        assert_eq!(
            found(home, "cd ~/projects/trips && python3 not_there.py"),
            None
        );
        assert_eq!(found(home, "cd ~/projects && python3 sum.py"), None);
    }

    #[test]
    fn what_reaches_out_or_names_nothing_is_not_known() {
        let home = a_home();
        for line in [
            "python3 -c \"import urllib.request as u; open('Documents/a.txt','w')\"",
            "python3 -c \"import subprocess; subprocess.run(['ls','Documents'])\"",
            "for f in $list; do mv $f $there; done",
        ] {
            assert_eq!(found(home.path(), line), None, "{line}");
        }
        // A program of theirs is read, with what it opens.
        assert_eq!(
            found(home.path(), "python3 Documents/count.py"),
            Some(vec!["Documents/count.py".into(), "Pictures/a.txt".into()])
        );
    }
}
