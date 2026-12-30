// ============================================================================
// File: talkos-core/src/core/chat_pictures.rs
// Module: Chat Pictures (storage)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps a copy of every picture that the user puts into a chat.
//
//   - Why a copy: a pasted picture sits in a folder that is emptied at log
//     out, and one from the user's own files may be moved later.
//   - Size: the copies are at most WIDE pixels wide, so years of them fit.
//   - Lifetime: a picture is deleted together with the chat it belongs to.
// ============================================================================

use super::{paths, stores};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The folder in the data folder.
pub const NAME: &str = "pictures";
/// Wide enough to read a page of text on it, a few hundred kilobytes each.
pub const WIDE: u32 = 1600;
/// A new one is written before the message that it belongs to.
const NEW: Duration = Duration::from_secs(60 * 60);

/// Returns the folder that holds the pictures, inside the TalkOS data folder.
/// It is not created here.
pub fn folder() -> PathBuf {
    stores::at(NAME)
}

/// Saves one picture and returns the path of the new file.
///
/// `picture` holds the raw bytes of a JPEG file. If the disk is full or the
/// folder can not be made, the caller gets the error.
pub fn keep(picture: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    paths::create_private_dir(&folder())?;
    let name = uuid::Uuid::new_v4().simple().to_string();
    let path = folder().join(format!("{name}.jpg"));
    let mut file = std::fs::OpenOptions::new();
    // 0o600 means only the owner can read or write the file. It is set while
    // the file is created, so there is no moment when others could open it.
    file.write(true).create_new(true).mode(0o600);
    file.open(&path)?.write_all(picture)?;
    Ok(path)
}

/// Finds the kept pictures that a chat message showed.
///
/// `things` is the JSON text stored with the message. Only paths that lie
/// directly in our own folder are returned, so a picture that belongs to the
/// user is never deleted by mistake. Text that is not JSON gives an empty list.
pub fn named_in(things: &str) -> Vec<PathBuf> {
    let ours = folder();
    let read: serde_json::Value = serde_json::from_str(things).unwrap_or_default();
    let pictures = read["pictures"].as_array().cloned().unwrap_or_default();
    pictures
        .iter()
        .filter_map(|one| one["path"].as_str())
        .map(PathBuf::from)
        .filter(|path| path.parent() == Some(ours.as_path()))
        .collect()
}

/// Deletes the given files. One that is already gone or can not be deleted is
/// skipped without an error.
pub fn delete(pictures: &[PathBuf]) {
    for one in pictures {
        let _ = std::fs::remove_file(one);
    }
}

/// Deletes the kept pictures that no chat has, for example after a power cut
/// between saving a picture and saving its message.
///
/// `still_there` holds the pictures that chats still use. A picture younger
/// than NEW stays too, because its message may not be written yet.
pub fn sweep(still_there: &HashSet<PathBuf>) {
    let Ok(all) = std::fs::read_dir(folder()) else {
        return;
    };
    let old = |path: &Path| {
        let written = std::fs::metadata(path).and_then(|about| about.modified());
        let age = written.map(|at| SystemTime::now().duration_since(at).unwrap_or_default());
        age.is_ok_and(|age| age > NEW)
    };
    let gone = all.flatten().map(|one| one.path());
    let gone: Vec<PathBuf> = gone
        .filter(|path| !still_there.contains(path) && old(path))
        .collect();
    delete(&gone);
}

// END OF FILE
