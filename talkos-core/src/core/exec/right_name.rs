//! An installer is one by what is in it, and not by how its name ends.
//!
//! A download can save "tool_1.2_amd64.deb" as ".bin", or put "(1)" behind it,
//! and apt then says "Unsupported file" and nothing else. So the file that was
//! meant is looked for here, and apt gets it under a name that it takes. The
//! file itself stays as it is.

use std::io::Read;
use std::path::{Path, PathBuf};

use super::lexer;

/// Where apt finds it under the right name. Only a link, in a new folder that
/// nobody else can have put something into.
pub const LINKS: &str = "/tmp/talkos-";

/// The command as apt takes it, and the name of the file that it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    pub command: String,
    pub file: String,
}

/// Whether the first bytes are those of an installer. A download can save it
/// under any ending, so the name says nothing.
pub fn is_an_installer(path: &Path) -> bool {
    const STARTS: &[u8] = b"!<arch>\ndebian-binary";
    // Opening a pipe would wait for somebody to write into it.
    if !path.is_file() {
        return false;
    }
    let mut first = [0; STARTS.len()];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut first))
        .is_ok_and(|()| first == STARTS)
}

/// The words of a command that name an installer, and whether the tool goes by
/// the ending of the name.
fn named_in(one: &lexer::Command) -> Vec<&lexer::Word> {
    let mut words = one.words.iter();
    let mut name = one.name().unwrap_or_default();
    words.next();
    if name == "sudo" {
        let next = words.find(|w| !w.text.starts_with('-') && !w.text.contains('='));
        name = next.map_or("", |w| w.text.as_str());
    }
    let rest: Vec<&lexer::Word> = words.collect();
    let installs = match name {
        "apt" | "apt-get" | "aptitude" => rest.iter().any(|w| w.text == "install"),
        "dpkg" => rest.iter().any(|w| ["-i", "--install"].contains(&&*w.text)),
        "gdebi" => true,
        _ => false,
    };
    let file = |w: &&lexer::Word| !w.text.starts_with('-') && w.text != "install";
    rest.into_iter().filter(|w| installs && file(w)).collect()
}

/// "tool_1.2_amd64" of "tool_1.2_amd64.deb", of "tool_1.2_amd64.bin" and of
/// "tool_1.2_amd64 (1).deb".
fn stem(name: &str) -> String {
    const ENDS: &[&str] = &[".deb", ".bin", ".zip", ".download", ".txt", ".ar", ".x-deb"];
    let mut name = name.to_lowercase();
    loop {
        let shorter = ENDS.iter().find_map(|end| name.strip_suffix(end));
        let copy = name.strip_suffix(')').and_then(|rest| {
            let (before, number) = rest.rsplit_once('(')?;
            number.parse::<u32>().ok()?;
            Some(before.trim_end())
        });
        match shorter.or(copy).map(str::to_string) {
            Some(rest) if !rest.is_empty() => name = rest,
            _ => return name,
        }
    }
}

/// The installer that a name stands for. The file itself, or the newest one
/// beside it that is called the same but for the ending.
fn meant(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return is_an_installer(path).then(|| path.to_path_buf());
    }
    let wanted = stem(&path.file_name()?.to_string_lossy());
    let same = |entry: &std::fs::DirEntry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        match wanted.split_once('*') {
            None => stem(&name) == wanted,
            Some((start, end)) => {
                let name = stem(&name);
                let end = end.trim_matches('*');
                name.len() >= start.len() + end.len()
                    && name.starts_with(start)
                    && name.ends_with(end)
                    && !end.contains('*')
            }
        }
    };
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter(same)
        .filter(|entry| is_an_installer(&entry.path()))
        .max_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok())
        .map(|entry| entry.path())
}

/// A name that apt takes, with nothing in it that a shell would change.
fn plain(name: &str) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || "+-~_.".contains(c);
    let stem: String = stem(name).chars().filter(|c| fits(*c)).collect();
    match stem.trim_start_matches(['-', '.']) {
        "" => "installer.deb".into(),
        stem => format!("{stem}.deb"),
    }
}

/// `None` when it is right the way it is, or no such file can be found.
pub fn fit(command: &str, cwd: &Path, home: &Path) -> Option<Fitted> {
    let script = lexer::parse(command).ok()?;
    let named = script.commands.iter().flat_map(named_in);
    let mut fitted: Option<Fitted> = None;
    for word in named {
        let text = word.text.as_str();
        let by_name = text.to_lowercase().ends_with(".deb");
        // "apt install vlc" is about a name in the store, also when there is
        // a folder that is called so.
        if !text.contains('/') && !by_name && !text.contains('.') {
            continue;
        }
        if word.expands && (text.contains(['$', '`', '?', '[', '{'])) {
            continue;
        }
        let path = match text.strip_prefix("~/").filter(|_| word.expands) {
            Some(rest) => home.join(rest),
            None => cwd.join(text),
        };
        if by_name && text.contains('/') && path.exists() {
            continue;
        }
        let Some(file) = meant(&path) else {
            continue;
        };
        let before = fitted.as_ref().map_or(command, |f| &f.command);
        let written = [text.to_string(), text.replace(' ', "\\ ")];
        let written = written.iter().find(|w| before.matches(*w).count() == 1);
        let Some(written) = written else {
            continue;
        };
        let name = file.file_name()?.to_string_lossy().into_owned();
        let Ok(link) = linked(&file, &plain(&name)) else {
            continue;
        };
        fitted = Some(Fitted {
            command: before.replacen(written.as_str(), &link.to_string_lossy(), 1),
            file: name,
        });
    }
    fitted
}

fn linked(file: &Path, name: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let folder = PathBuf::from(format!("{LINKS}{}", &id[..8]));
    std::fs::DirBuilder::new().mode(0o755).create(&folder)?;
    let link = folder.join(name);
    std::os::unix::fs::symlink(file.canonicalize()?, &link)?;
    Ok(link)
}

/// The folders that a command was given for its installers. It is over,
/// whether it went well or not.
pub(super) fn clear_away(command: &str) {
    for (at, _) in command.match_indices(LINKS) {
        let folder: String = command[at..].chars().take(LINKS.len() + 8).collect();
        clear(Path::new(&folder));
    }
}

/// What was left of the times before, when nobody could clear it away. An
/// installer may be running right now, so only what is old.
pub fn clear_leftovers() {
    const OLD: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    for one in std::fs::read_dir("/tmp").into_iter().flatten().flatten() {
        let since = one.metadata().and_then(|about| about.modified());
        if since.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > OLD)) {
            clear(&one.path());
        }
    }
}

/// Only a folder with the name that is given here, that belongs to this
/// person, and only the installers in it. Anything else stays.
fn clear(folder: &Path) {
    use std::os::unix::fs::MetadataExt;
    let id = folder.to_str().and_then(|path| path.strip_prefix(LINKS));
    let is_one = id.is_some_and(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    // SAFETY: reads a number of this process.
    let me = unsafe { libc::geteuid() };
    let is_mine = |about: std::fs::Metadata| about.is_dir() && about.uid() == me;
    if !is_one || !std::fs::symlink_metadata(folder).is_ok_and(is_mine) {
        return;
    }
    for one in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if one.path().extension().is_some_and(|end| end == "deb") {
            let _ = std::fs::remove_file(one.path());
        }
    }
    let _ = std::fs::remove_dir(folder);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEB: &[u8] = b"!<arch>\ndebian-binary   1700000000  0     0     100644  4  `\n2.0\n";

    fn folder(files: &[(&str, &[u8])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, inside) in files {
            std::fs::write(dir.path().join(name), inside).unwrap();
        }
        dir
    }

    /// Which file apt gets in the end, and under which name.
    fn gets(command: &str, dir: &Path) -> Option<(String, String)> {
        let fitted = fit(command, dir, dir)?;
        let at = fitted.command.find(LINKS).expect(&fitted.command);
        let link = fitted.command[at..].split([' ', '"', '\'']).next().unwrap();
        let file = Path::new(link).canonicalize().unwrap();
        assert_eq!(file.file_name().unwrap().to_string_lossy(), fitted.file);
        let name = Path::new(link).file_name().unwrap().to_string_lossy();
        // What is none of its business keeps the folder there.
        let folder = Path::new(link).parent().unwrap();
        std::fs::write(folder.join("theirs.txt"), "").unwrap();
        clear_away(&fitted.command);
        assert!(!Path::new(link).exists() && folder.join("theirs.txt").exists());
        std::fs::remove_file(folder.join("theirs.txt")).unwrap();
        clear_away(&fitted.command);
        assert!(!folder.exists() && file.exists());
        Some((fitted.file.clone(), name.into_owned()))
    }

    #[test]
    fn the_ending_of_the_name_doesnt_matter() {
        let dir = folder(&[
            ("tool_1.2_amd64.bin", DEB),
            ("paint 3 (1).deb.download", DEB),
            ("lamp", DEB),
            ("notes.bin", b"nothing to install"),
            ("good_1_all.deb", DEB),
        ]);
        let at = dir.path().display().to_string();
        let tool = Some(("tool_1.2_amd64.bin".into(), "tool_1.2_amd64.deb".into()));
        for command in [
            format!("sudo apt install {at}/tool_1.2_amd64.deb"),
            format!("sudo apt-get install -y {at}/tool_1.2_amd64.bin"),
            format!("sudo -E apt install '{at}/tool_1.2_amd64.deb'"),
            format!("cd /tmp && sudo dpkg -i {at}/tool_1.2_amd64.deb && echo ok"),
            format!("sudo apt install {at}/tool_*.deb"),
            "sudo apt install ./tool_1.2_amd64.deb".into(),
            "sudo apt install tool_1.2_amd64.deb".into(),
            "sudo apt install ~/tool_1.2_amd64.deb".into(),
        ] {
            assert_eq!(gets(&command, dir.path()), tool, "{command}");
        }
        for command in [
            "sudo apt install './paint 3.deb'",
            "apt install ./paint\\ 3.deb",
        ] {
            let paint = Some(("paint 3 (1).deb.download".into(), "paint3.deb".into()));
            assert_eq!(gets(command, dir.path()), paint, "{command}");
        }
        let lamp = Some(("lamp".into(), "lamp.deb".into()));
        assert_eq!(gets("sudo apt install ./lamp", dir.path()), lamp);
    }

    #[test]
    fn what_is_right_or_not_there_stays() {
        let dir = folder(&[
            ("lamp", DEB),
            ("notes.bin", b"nothing to install"),
            ("good_1_all.deb", DEB),
            ("page.bin", b"<html>"),
        ]);
        for command in [
            "sudo apt install ./good_1_all.deb",
            "sudo apt install lamp",
            "sudo apt install ./notes.deb",
            "sudo apt install ./notes.bin",
            "sudo apt install ./nowhere.deb",
            "sudo apt remove ./lamp",
            "cat ./lamp",
            "sudo apt install $HOME/lamp.deb",
            "sudo apt update",
        ] {
            assert_eq!(fit(command, dir.path(), dir.path()), None, "{command}");
        }
    }
}
