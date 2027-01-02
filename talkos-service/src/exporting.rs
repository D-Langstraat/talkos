// ============================================================================
// File: talkos-service/src/exporting.rs
// Module: Export (command)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// `talkos export chats lists`: a copy of what is kept, in a plain folder.
//
//   - The same boxes as for `talkos delete` (deleting.rs), and nothing goes.
//   - Where: a folder on the desktop with the name "TalkOS Data", with the day
//     where there is one already.
//   - With `--locked` it is one file instead. `gpg` asks for a passphrase
//     itself, so nothing of TalkOS ever sees that.
// ============================================================================

use crate::deleting;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use talkos_core::core::assistant::your_boxes::{EVERYTHING, LOCKED};
use talkos_core::core::{boxes, paths};
use talkos_core::t;

/// Whether `words`, what stands behind "talkos export", names boxes.
///
/// No words at all mean every box. "talkos export the chart as pdf" gives
/// false, because that is something to say to Paco.
pub fn means_the_boxes(words: &[&str]) -> bool {
    let boxes: Vec<&str> = words.iter().copied().filter(|w| *w != LOCKED).collect();
    boxes.is_empty() || deleting::means_the_boxes(&boxes)
}

/// Returns the desktop folder, in whatever language it has its name, or the
/// home folder if there is none.
pub(crate) fn desktop() -> PathBuf {
    let said = Command::new("xdg-user-dir").arg("DESKTOP").output().ok();
    let said = said.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
    let said = said.map(PathBuf::from).filter(|path| path.is_dir());
    said.unwrap_or_else(paths::home_dir)
}

/// Returns a path in `folder` that nothing has yet.
///
/// It tries "TalkOS Data", then the same with the day, then with the day and a
/// number. `end` is put behind the name, like ".tar.gpg", and may be empty.
fn free_name(folder: &Path, end: &str) -> PathBuf {
    let name = t!("exporting.folder");
    let day = chrono::Local::now().format("%Y-%m-%d");
    let first = [name.to_string(), [name, &day.to_string()].join(" ")];
    let more = (2..).map(|n: usize| [name, &day.to_string(), &n.to_string()].join(" "));
    let mut names = first.into_iter().chain(more);
    names
        .find_map(|name| {
            let path = folder.join(name + end);
            // `symlink_metadata` also sees a link that leads nowhere, so that
            // such a name does not count as free.
            (std::fs::symlink_metadata(&path).is_err()).then_some(path)
        })
        .unwrap_or_else(|| folder.join(name))
}

/// Does the export and prints where the copy is. `words` are the names of
/// boxes, maybe with `--locked`. The error is a text for the person.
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

/// Writes the boxes into one locked file and returns its path.
///
/// The copy is packed on its way into the lock. Until then it lies open only
/// where the same things lie anyway, and nobody else on this computer gets in
/// there. That folder is deleted when this function ends. If `tar` or `gpg`
/// fails, for example because no passphrase was given, no file is left.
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
    // `tar` has to be waited for too: a lock around half of the data would
    // look like all of it.
    let packed = pack.wait().map_err(|e| e.to_string())?;
    if !lock.success() || !packed.success() {
        let _ = std::fs::remove_file(&file);
        return Err(t!("exporting.nothing_written").into());
    }
    println!("{}", t!("exporting.boxes", count = boxes));
    Ok(file)
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Names of boxes, all of them, `--locked` and no words at all are an
    /// export. A sentence is not.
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

// END OF FILE
