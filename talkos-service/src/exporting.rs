//! `talkos export chats lists`: a copy of what is kept, in a plain folder.
//!
//! The same boxes as for [`deleting`](crate::deleting), and nothing goes. The
//! folder is on the desktop and called "TalkOS Data", with the day where there
//! is one already. With `--locked` it's one file instead, and `gpg` asks for a
//! passphrase itself, so nothing of TalkOS ever sees that.

use crate::deleting;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use talkos_core::core::assistant::your_boxes::{EVERYTHING, LOCKED};
use talkos_core::core::{boxes, paths};
use talkos_core::t;

/// "talkos export the chart as pdf" is something to say to Paco.
pub fn means_the_boxes(words: &[&str]) -> bool {
    let boxes: Vec<&str> = words.iter().copied().filter(|w| *w != LOCKED).collect();
    boxes.is_empty() || deleting::means_the_boxes(&boxes)
}

/// Their desktop, in whatever language it has its name.
fn desktop() -> PathBuf {
    let said = Command::new("xdg-user-dir").arg("DESKTOP").output().ok();
    let said = said.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
    let said = said.map(PathBuf::from).filter(|path| path.is_dir());
    said.unwrap_or_else(paths::home_dir)
}

/// A name that nothing has yet: "TalkOS Data", with the day, with a number.
fn free_name(folder: &Path, end: &str) -> PathBuf {
    let name = t!("exporting.folder");
    let day = chrono::Local::now().format("%Y-%m-%d");
    let first = [name.to_string(), [name, &day.to_string()].join(" ")];
    let more = (2..).map(|n: usize| [name, &day.to_string(), &n.to_string()].join(" "));
    let mut names = first.into_iter().chain(more);
    names
        .find_map(|name| {
            let path = folder.join(name + end);
            (std::fs::symlink_metadata(&path).is_err()).then_some(path)
        })
        .unwrap_or_else(|| folder.join(name))
}

pub fn run(words: &[&str]) -> Result<(), String> {
    let locked = words.contains(&LOCKED);
    let named: Vec<&str> = words.iter().copied().filter(|w| *w != LOCKED).collect();
    let all = named.is_empty() || named.contains(&EVERYTHING);
    let kinds: Vec<boxes::Kind> = deleting::picked(if all { &[EVERYTHING] } else { &named });
    let to = match locked {
        true => into_one_file(&kinds)?,
        false => {
            let folder = free_name(&desktop(), "");
            let boxes = boxes::copy_out(&kinds, &folder).inspect_err(|_| {
                // Half of it would look like all of it.
                let _ = std::fs::remove_dir_all(&folder);
            })?;
            println!("{}", t!("exporting.boxes", count = boxes));
            folder
        }
    };
    println!("{}", t!("exporting.is_there", place = to.display()));
    if kinds.contains(&boxes::STAYS_HERE) {
        println!("{}", t!("exporting.without_the_key"));
    }
    if !locked {
        println!("{}", t!("exporting.anyone_can_read"));
    }
    Ok(())
}

/// Packed on its way into the lock. Until then it lies open only where the
/// same things lie anyway, and nobody else on this computer gets in there.
fn into_one_file(kinds: &[boxes::Kind]) -> Result<PathBuf, String> {
    let file = free_name(&desktop(), ".tar.gpg");
    let open = tempfile::Builder::new()
        .prefix("talkos-export-")
        .tempdir_in(paths::data_dir())
        .map_err(|e| e.to_string())?;
    let name = t!("exporting.folder");
    let boxes = boxes::copy_out(kinds, &open.path().join(name))?;
    let mut pack = Command::new("tar")
        .arg("-C")
        .arg(open.path())
        .args(["-cf", "-", name])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("tar: {e}"))?;
    let packed = pack.stdout.take().ok_or("tar")?;
    let lock = Command::new("gpg")
        .args([
            "--symmetric",
            "--cipher-algo",
            "AES256",
            "--no-symkey-cache",
        ])
        .args(["--pinentry-mode", "loopback", "--output"])
        .arg(&file)
        .stdin(packed)
        .status()
        .map_err(|e| format!("gpg: {e}"))?;
    let packed = pack.wait().map_err(|e| e.to_string())?;
    if !lock.success() || !packed.success() {
        let _ = std::fs::remove_file(&file);
        return Err(t!("exporting.nothing_written").into());
    }
    println!("{}", t!("exporting.boxes", count = boxes));
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_boxes_are_meant() {
        assert!(means_the_boxes(&[]));
        assert!(means_the_boxes(&["chats", "lists", LOCKED]));
        assert!(means_the_boxes(&[EVERYTHING]));
        assert!(!means_the_boxes(&["the", "chats"]));
    }

    /// The second one doesn't write over the first.
    #[test]
    fn each_has_a_name_of_its_own() {
        let here = tempfile::tempdir().unwrap();
        for _ in 0..4 {
            let free = free_name(here.path(), "");
            std::fs::create_dir(free).unwrap();
        }
        assert_eq!(std::fs::read_dir(here.path()).unwrap().count(), 4);
        assert!(here.path().join("TalkOS Data").is_dir());
    }
}
