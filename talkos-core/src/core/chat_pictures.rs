//! Pictures that somebody put into a chat, kept with the chat.
//!
//! A pasted one lies in a folder that is empty after a log out, and one from
//! their files may move. So the chat has a copy of its own, small enough that
//! years of them fit. It is deleted with the chat it is in.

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

pub fn folder() -> PathBuf {
    stores::at(NAME)
}

/// Write a JPEG file down, for its owner alone.
pub fn keep(picture: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    paths::create_private_dir(&folder())?;
    let name = uuid::Uuid::new_v4().simple().to_string();
    let path = folder().join(format!("{name}.jpg"));
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create_new(true).mode(0o600);
    file.open(&path)?.write_all(picture)?;
    Ok(path)
}

/// Those of ours that are named in what a message showed.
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

pub fn delete(pictures: &[PathBuf]) {
    for one in pictures {
        let _ = std::fs::remove_file(one);
    }
}

/// Delete what no chat has, like after a power cut between the two.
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
