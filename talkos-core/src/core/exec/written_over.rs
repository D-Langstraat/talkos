//! What a command writes over without saying so: a program that packs out, one
//! that names its result after what it was given, one whose file stands
//! somewhere among its words.
//!
//! Nobody has a list of every program there is. So whatever already has one
//! of the names in the command, or a name made from one, counts as something
//! that can be written over, and a copy of it is kept.

use super::in_the_text::{names_in, open_ends_in};
use super::lexer::Word;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Programs that fill the folder they are in, or one that is named.
pub(super) const UNPACKS: &[&str] = &[
    "tar",
    "bsdtar",
    "unzip",
    "7z",
    "7za",
    "7zr",
    "7zz",
    "unrar",
    "unar",
    "cpio",
    "jar",
    "cabextract",
    "aunpack",
    "dtrx",
    "rsync",
];

/// What of it is there already, by the list of names in the archive. `None`
/// when there is no such list.
pub(super) fn by_its_list(name: &str, args: &[String], here: &Path) -> Option<Vec<PathBuf>> {
    let texts: Vec<&str> = args.iter().map(String::as_str).collect();
    let (archive, to) = match name {
        "tar" => an_archive_for_tar(&texts)?,
        "unzip" => an_archive_for_unzip(&texts)?,
        _ => return None,
    };
    let archive = here.join(archive);
    let to = to.map_or(here.to_path_buf(), |to| here.join(to));
    let list = match name {
        "tar" => ["tar", "-tf"],
        _ => ["unzip", "-Z1"],
    };
    let ran = Command::new("timeout")
        .arg("10")
        .args(list)
        .arg(archive)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let ran = ran.ok().filter(|ran| ran.status.success())?;
    let list = String::from_utf8(ran.stdout).ok()?;
    // Odd letters are written in another way there.
    if list.contains(['\\', '"']) {
        return None;
    }
    let files = list.lines().filter(|line| !line.ends_with('/'));
    let there = files.map(|name| to.join(name.trim_start_matches('/')));
    Some(
        there
            .filter(|path| path.symlink_metadata().is_ok())
            .collect(),
    )
}

/// It puts something into an archive, whose name stands there.
pub(super) fn packs(name: &str, args: &[Word]) -> bool {
    let first = args.first().map_or("", |word| word.text.as_str());
    let letters = first.trim_start_matches('-');
    match name {
        "tar" | "bsdtar" | "jar" => {
            !first.starts_with("--")
                && letters.starts_with(['c', 'r', 'u', 'z', 'j', 'J', 'v'])
                && !letters.contains(['x', 't'])
                || args.iter().any(|w| w.text == "--create" || w.text == "-c")
        }
        "7z" | "7za" | "7zr" | "7zz" => ["a", "u", "d", "rn"].contains(&first),
        _ => false,
    }
}

/// The file that `script`, `time -o` and `strace -o` write to, besides what
/// the program does that they start.
pub(super) fn beside_what_it_runs(words: &[Word]) -> Vec<Word> {
    let Some((first, args)) = words.split_first() else {
        return Vec::new();
    };
    let value_of = |options: &[&str]| {
        let at = args.iter().position(|w| options.contains(&w.text.as_str()));
        at.and_then(|at| args.get(at + 1)).cloned()
    };
    match super::unwrap::name_of(first) {
        "time" | "strace" | "ltrace" => value_of(&["-o", "--output"]).into_iter().collect(),
        "nohup" => vec![a_word("nohup.out")],
        "script" => {
            let mut files = Vec::new();
            let mut skip = false;
            for word in args {
                let text = word.text.as_str();
                let short = text.starts_with('-') && !text.starts_with("--");
                if std::mem::take(&mut skip) {
                    continue;
                } else if text.starts_with('-') {
                    skip = short && text.ends_with(['c', 'E', 'I', 'O', 'B', 'T', 'm', 'o'])
                        || ["--command", "--log-out", "--log-io"].contains(&text);
                } else {
                    files.push(word.clone());
                }
            }
            if files.is_empty() {
                files.push(a_word("typescript"));
            }
            files
        }
        _ => Vec::new(),
    }
}

fn a_word(text: &str) -> Word {
    Word {
        text: text.to_string(),
        expands: false,
    }
}

/// Only the plain ways: what renames or picks isn't told by the list.
fn an_archive_for_tar<'a>(texts: &[&'a str]) -> Option<(&'a str, Option<&'a str>)> {
    let (mut archive, mut to, mut unpacks) = (None, None, false);
    let mut words = texts.iter().enumerate();
    while let Some((at, text)) = words.next() {
        match *text {
            "-C" | "--directory" => to = Some(*words.next()?.1),
            "-f" | "--file" => archive = Some(*words.next()?.1),
            "--extract" | "--get" => unpacks = true,
            "--gzip" | "--bzip2" | "--xz" | "--zstd" | "--verbose" => {}
            long if long.starts_with("--") => return None,
            short if short.starts_with('-') || at == 0 => {
                let letters = short.trim_start_matches('-');
                if !letters.chars().all(|c| "xvzjJapmkf".contains(c)) {
                    return None;
                }
                unpacks |= letters.contains('x');
                match letters.find('f') {
                    Some(end) if end + 1 == letters.len() => archive = Some(*words.next()?.1),
                    Some(_) => return None,
                    None => {}
                }
            }
            _ => {}
        }
    }
    unpacks.then_some((archive?, to))
}

fn an_archive_for_unzip<'a>(texts: &[&'a str]) -> Option<(&'a str, Option<&'a str>)> {
    let (mut archive, mut to) = (None, None);
    let mut words = texts.iter();
    while let Some(text) = words.next() {
        match *text {
            "-d" => to = Some(*words.next()?),
            "-o" | "-q" | "-qq" | "-oq" | "-qo" | "-u" | "-n" => {}
            other if other.starts_with('-') => return None,
            other if archive.is_none() => archive = Some(other),
            _ => {}
        }
    }
    Some((archive?, to))
}

/// Files that are there and have a name from the command, or one made from
/// it: "a.docx" becomes "a.pdf", "clip.mp4" becomes "clip-01.png".
pub(super) fn named_alike(text: &str, found: &[PathBuf], cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let mut alike = Vec::new();
    let mut names = names_in(text);
    names.retain(|name| !name.contains('/') && !name.starts_with('-') && name.len() > 1);
    alike.extend(those_like(cwd, &names));
    for path in found.iter().filter(|path| !path.is_dir()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if let Some(folder) = path.parent().filter(|folder| *folder != cwd) {
            alike.extend(those_like(folder, &[name.into_owned()]));
        }
    }
    // "$f" and "*.jpg" are any of the files in here.
    if open_ends_in(text) {
        match cwd != home && !home.starts_with(cwd) {
            true => alike.push(cwd.to_path_buf()),
            false => alike.extend(files_in(cwd)),
        }
    }
    alike
}

fn those_like(folder: &Path, names: &[String]) -> Vec<PathBuf> {
    let stems: Vec<&str> = names
        .iter()
        .map(|name| match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem,
            _ => name.as_str(),
        })
        .collect();
    let like = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        stems.iter().any(|stem| {
            let rest = name.strip_prefix(stem);
            rest.is_some_and(|rest| {
                stem.ends_with(['-', '_', '.']) || !rest.starts_with(char::is_alphabetic)
            })
        })
    };
    files_in(folder).into_iter().filter(like).collect()
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            !name.starts_with('.') && path.is_file()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::copies::{targets, Copies};
    use super::*;
    use std::collections::BTreeMap;

    const FILES: &[&str] = &[
        "Pictures/dock.png",
        "Pictures/pier.png",
        "Pictures/pier.jpg",
        "Pictures/whiteboard office.jpg",
        "Pictures/pier-0.png",
        "Documents/plan.md",
        "Documents/plan.html",
        "Documents/list.txt",
        "Documents/list.csv",
        "Documents/list.txt.gz",
        "Documents/part_aa",
        "Documents/my list.pdf",
        "Documents/box/list.txt",
        "Documents/box/plan.md",
        "Documents/box/deep/list.txt",
        "tool.py",
        "list.txt",
    ];

    struct Home {
        dir: tempfile::TempDir,
        home: PathBuf,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().canonicalize().unwrap().join("home");
            for file in FILES {
                let path = home.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                match file.ends_with("g") && file.starts_with("Pictures") {
                    true => image::RgbImage::new(8 + file.len() as u32, 9)
                        .save(&path)
                        .unwrap(),
                    false => {
                        std::fs::write(&path, format!("first {file}\nand b\nand a\n")).unwrap()
                    }
                }
            }
            let one = Self { dir, home };
            one.sh(
                "mkdir ../new && cd ../new && mkdir -p deep && echo new > list.txt && \
                 echo new > plan.md && echo new > deep/list.txt && tar cf ../new.tar * && \
                 tar czf ../new.tgz ../new 2>/dev/null; \
                 python3 -m zipfile -c ../new.zip list.txt plan.md deep && \
                 cp ../new.tar ../new.tgz ../new.zip ~/Documents/ && \
                 printf 'import sys\\nfor n in (1, 2):\\n  open(sys.argv[1] + \".txt\", \"w\").write(\"x\")\\n' > ~/tool.py && \
                 echo new | gzip > ~/Documents/list.txt.gz",
            );
            one
        }

        fn sh(&self, line: &str) -> bool {
            let mut bash = Command::new("bash");
            bash.args(["-c", line])
                .current_dir(&self.home)
                .env("HOME", &self.home)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            bash.status().unwrap().success()
        }

        fn all(&self) -> BTreeMap<PathBuf, Vec<u8>> {
            let mut all = BTreeMap::new();
            let mut folders = vec![self.home.clone()];
            while let Some(folder) = folders.pop() {
                for entry in std::fs::read_dir(folder).unwrap().flatten() {
                    match entry.path().is_dir() {
                        true => folders.push(entry.path()),
                        false => {
                            let bytes = std::fs::read(entry.path()).unwrap_or_default();
                            all.insert(entry.path(), bytes);
                        }
                    }
                }
            }
            all
        }
    }

    /// Each line writes over something of theirs. Either that comes back, or
    /// it is known that nobody can tell, and then they are asked.
    #[test]
    fn what_is_written_over_comes_back_or_is_asked_about() {
        let (mut back, mut asked, mut lost, mut nothing) = (0, Vec::new(), Vec::new(), Vec::new());
        let lines: Vec<&str> = include_str!("../../../tests/writes_over.tsv")
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        for line in &lines {
            let home = Home::new();
            // The user's home is theirs, and not this one.
            let line = line.replace("~/", &format!("{}/", home.home.display()));
            let copies = Copies::at(home.dir.path().join("copies"));
            let targets = targets(std::slice::from_ref(&line), &home.home, &home.home);
            let before = home.all();
            let kept = copies.keep(&targets, false);
            home.sh(&line);
            let changed = |now: &BTreeMap<PathBuf, Vec<u8>>| {
                before.iter().any(|(path, was)| now.get(path) != Some(was))
            };
            if !changed(&home.all()) {
                nothing.push(line);
                continue;
            }
            if !targets.sure {
                asked.push(line);
                continue;
            }
            // What was moved is moved back, and not copied.
            for from in targets.all().iter().filter(|p| !targets.paths.contains(p)) {
                if let Some(was) = before.get(from) {
                    std::fs::write(from, was).unwrap();
                }
            }
            if let Ok(Some(name)) = kept {
                copies.settle(&name, &[]);
                let _ = copies.put_back(&name);
            }
            match changed(&home.all()) {
                true => lost.push(line),
                false => back += 1,
            }
        }
        println!("{} lines, {back} come back, asked: {asked:#?}", lines.len());
        println!("changed nothing here: {nothing:#?}");
        assert!(lost.is_empty(), "{} lost: {lost:#?}", lost.len());
        assert!(asked.len() * 5 <= lines.len(), "{asked:#?}");
    }
}
