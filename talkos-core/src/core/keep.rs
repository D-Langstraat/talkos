// ============================================================================
// File: talkos-core/src/core/keep.rs
// Module: Safe File Writing
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Writes and reads files that hold something of the user.
//
//   - A file changes whole or not at all. A full disk, a power cut or a crash
//     halfway leaves the old one as it was.
//   - A file that can not be read any more is not taken for an empty one,
//     because the next thing kept would write over it. It is set aside under
//     another name, and the assistant tells the user about it.
//   - Used by: the lists and stores of TalkOS, and edits of the user's own
//     files, like undo.
// ============================================================================

use serde::de::DeserializeOwned;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a file is called once it couldn't be read. Clearing a store takes it
/// along.
pub const UNREADABLE: &str = ".unreadable";
/// The new one while it is being written, right beside the old one.
pub const NEW: &str = ".new";

// The files that were set aside and that the user has not heard of yet. It is
// one list for the whole program, so a lock guards it.
static SET_ASIDE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Those that were set aside since the last look.
///
/// The list is empty afterwards, so each file is reported once.
pub fn set_aside() -> Vec<PathBuf> {
    // If another thread crashed while it held the lock, Rust marks the lock as
    // broken. The list itself is still good, so it is used anyway.
    std::mem::take(&mut *SET_ASIDE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Put this in the file, for nobody but its owner. One that is there keeps the
/// rights it has, and a link stays a link.
///
/// `path` is the file and `text` its new contents. The error is passed on, and
/// then the old file is still there.
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    // This follows a link to the real file, so the link itself is not replaced.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let new = beside(&path, NEW);
    let mode = std::fs::metadata(&path).map_or(0o600, |is| is.mode() & 0o777);
    let _ = std::fs::remove_file(&new);
    // First everything goes into a new file beside the old one. `sync_all`
    // waits until it is really on the disk. Only then does `rename` put it in
    // place, and that is one single step.
    let whole = || {
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&new)?;
        file.write_all(text.as_ref())?;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        file.sync_all()?;
        std::fs::rename(&new, &path)
    };
    whole().inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// The same for a list of ours, in a folder that only they can enter.
///
/// The folder is created if it is not there. The error comes back as text.
pub fn write_ours(path: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        super::paths::create_private_dir(folder).map_err(|e| e.to_string())?;
    }
    write(path, text).map_err(|e| e.to_string())
}

/// Reads a JSON file and returns what is kept in it.
///
/// Without a file it returns the empty value of its type. A file that is there
/// but can not be read gives the empty value too, and is set aside first (see
/// `set_aside`).
pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return T::default(),
        Err(e) => e.to_string(),
        Ok(text) => match serde_json::from_str(&text) {
            Ok(kept) => return kept,
            Err(e) => e.to_string(),
        },
    };
    log::warn!("{} can't be read: {why}", path.display());
    let _ = put_aside(path);
    T::default()
}

/// Moves a file out of the way that can't be read, so a new one can begin, and
/// notes it for the next time that something is said to them.
pub fn put_aside(path: &Path) -> std::io::Result<()> {
    let aside = beside(path, UNREADABLE);
    std::fs::rename(path, &aside)?;
    let mut all = SET_ASIDE.lock().unwrap_or_else(|e| e.into_inner());
    all.push(aside);
    Ok(())
}

/// The same for a database, with what SQLite keeps beside it: the newest of it
/// may only be in there.
pub fn put_a_database_aside(path: &Path) -> std::io::Result<()> {
    let old = beside(path, UNREADABLE);
    for ending in ["-wal", "-shm"] {
        let to = beside(&old, ending);
        // One of an earlier time doesn't belong to this database.
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::rename(beside(path, ending), to);
    }
    put_aside(path)
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A written file is private, keeps its rights and its link, and stays as
    /// it was when writing fails.
    #[test]
    fn a_file_changes_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("list.json");
        write(&file, "[1]").unwrap();
        let mode = |file: &Path| std::fs::metadata(file).unwrap().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink("list.json", &link).unwrap();
        write(&link, "[1, 2]").unwrap();
        assert!(link.is_symlink());
        assert_eq!(mode(&file), 0o644);
        assert_eq!(read::<Vec<u8>>(&file), [1, 2]);
        // Where the new one can't be put in its place, the old one stays.
        let folder = dir.path().join("full");
        std::fs::create_dir_all(folder.join("x")).unwrap();
        assert!(write(&folder, "[]").is_err());
        assert!(!dir.path().join("full.new").exists());
    }

    /// Only a broken one is called broken, and it is still there afterwards.
    #[test]
    fn a_damaged_database_is_moved_aside() {
        use crate::core::memory::{is_damaged, MemoryCache};
        let dir = tempfile::tempdir().unwrap();
        let place = dir.path().join("memory.db");
        assert!(!is_damaged(&place), "none at all");
        MemoryCache::at(place.clone()).unwrap();
        assert!(!is_damaged(&place), "a new one");
        std::fs::write(&place, "no database ".repeat(400)).unwrap();
        assert!(is_damaged(&place) && MemoryCache::at(place.clone()).is_err());
        put_a_database_aside(&place).unwrap();
        MemoryCache::at(place).unwrap();
        let old = std::fs::read_to_string(dir.path().join("memory.db.unreadable"));
        assert!(old.unwrap().starts_with("no database"));
    }

    #[test]
    fn what_cannot_be_read_is_set_aside_and_not_lost() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("list.json");
        assert!(read::<Vec<u8>>(&file).is_empty());
        std::fs::write(&file, "[1, 2").unwrap();
        assert!(read::<Vec<u8>>(&file).is_empty());
        write(&file, "[3]").unwrap();
        let aside = dir.path().join("list.json.unreadable");
        assert_eq!(std::fs::read_to_string(&aside).unwrap(), "[1, 2");
        assert!(set_aside().contains(&aside));
    }
}

// END OF FILE
