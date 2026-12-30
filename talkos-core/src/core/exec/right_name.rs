// ============================================================================
// File: talkos-core/src/core/exec/right_name.rs
// Module: The Right Name (for installers)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Helps apt with an installer whose file has the wrong name. An installer is
// one by what is in it, and not by how its name ends.
//
//   - Why: a download can save "tool_1.2_amd64.deb" as ".bin", or put "(1)"
//     behind it, and apt then says "Unsupported file" and nothing else.
//   - How: the file that was meant is looked for here, and apt gets it under
//     a name that it takes. That is only a link in /tmp. The file itself
//     stays as it is.
//   - The links are taken away after the command, and those that were left
//     over some time later.
// ============================================================================

use super::lexer;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Where apt finds it under the right name. Only a link, in a new folder that
/// nobody else can have put something into.
pub const LINKS: &str = "/tmp/talkos-";

/// The command as apt takes it, and the name of the file that it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    pub command: String,
    /// The name of the real file, without its folder.
    pub file: String,
}

// ============================================================================
// Public API: What an Installer Is
// ============================================================================

/// Returns true if the first bytes are those of an installer. A download can
/// save it under any ending, so the name says nothing.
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

// ============================================================================
// Internal Helpers
// ============================================================================

/// Returns the words of a command that can name an installer. The list is
/// empty if the command installs nothing.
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

/// Returns a name in small letters, without its endings and without the number
/// of a copy. So "tool_1.2_amd64" is what is left of "tool_1.2_amd64.deb", of
/// "tool_1.2_amd64.bin" and of "tool_1.2_amd64 (1).deb".
fn stem(name: &str) -> String {
    const ENDS: &[&str] = &[".deb", ".bin", ".zip", ".download", ".txt", ".ar", ".x-deb"];
    let mut name = name.to_lowercase();
    // There can be several of them, as in "paint (1).deb.download", so it goes
    // round until nothing more can be taken off.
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

/// Returns the installer that a path stands for: the file itself, or the
/// newest one beside it that is called the same but for the ending. None if
/// there is no such installer.
fn meant(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return is_an_installer(path).then(|| path.to_path_buf());
    }
    let wanted = stem(&path.file_name()?.to_string_lossy());
    let same = |entry: &std::fs::DirEntry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        match wanted.split_once('*') {
            None => stem(&name) == wanted,
            // One star in the name stands for anything. More than one is not
            // looked at.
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

/// Returns a name that apt takes, with nothing in it that a shell would
/// change.
fn plain(name: &str) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || "+-~_.".contains(c);
    let stem: String = stem(name).chars().filter(|c| fits(*c)).collect();
    match stem.trim_start_matches(['-', '.']) {
        "" => "installer.deb".into(),
        stem => format!("{stem}.deb"),
    }
}

// ============================================================================
// Public API: Fitting a Command
// ============================================================================

/// Returns the command with links in place of the installers whose names apt
/// would not take. None when it is right the way it is, or no such file can be
/// found.
///
/// `cwd` is the folder in which the command would run.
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
        // With several installers each one changes what the one before has
        // left. The name has to be there exactly once, so that nothing else is
        // replaced.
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

/// Makes a link called `name` to `file`, in a new folder, and returns its path.
fn linked(file: &Path, name: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    // `create` fails if the folder is there already. So it is always one that
    // was made right here.
    let id = uuid::Uuid::new_v4().simple().to_string();
    let folder = PathBuf::from(format!("{LINKS}{}", &id[..8]));
    std::fs::DirBuilder::new().mode(0o755).create(&folder)?;
    let link = folder.join(name);
    std::os::unix::fs::symlink(file.canonicalize()?, &link)?;
    Ok(link)
}

/// Takes away the folders that a command was given for its installers. The
/// command is over, whether it went well or not.
pub(super) fn clear_away(command: &str) {
    for (at, _) in command.match_indices(LINKS) {
        let folder: String = command[at..].chars().take(LINKS.len() + 8).collect();
        clear(Path::new(&folder));
    }
}

/// Takes away what was left of the times before, when nobody could clear it
/// away. An installer may be running right now, so only what is old goes.
pub fn clear_leftovers() {
    const OLD: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    for one in std::fs::read_dir("/tmp").into_iter().flatten().flatten() {
        let since = one.metadata().and_then(|about| about.modified());
        if since.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > OLD)) {
            clear(&one.path());
        }
    }
}

/// Takes away one folder with links. It has to have the kind of name that is
/// given here and belong to this person, and only the installers in it go.
/// Anything else stays.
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
    // This only works for an empty folder, so one with something else in it
    // stays.
    let _ = std::fs::remove_dir(folder);
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const DEB: &[u8] = b"!<arch>\ndebian-binary   1700000000  0     0     100644  4  `\n2.0\n";

    /// Makes a folder with these files in it, as name and content.
    fn folder(files: &[(&str, &[u8])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, inside) in files {
            std::fs::write(dir.path().join(name), inside).unwrap();
        }
        dir
    }

    /// Returns which file apt gets in the end, and under which name. On the way it
    /// checks that clearing up takes the link and nothing else.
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

    /// Checks that an installer is found under many wrong names and ways to
    /// write it.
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

    /// Checks that a command is left alone when it is right, or when there is
    /// no installer.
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

// END OF FILE
