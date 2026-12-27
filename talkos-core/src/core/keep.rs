//! Files that hold something of theirs change whole or not at all. A full disk,
//! a power cut or a crash halfway leaves the old one as it was.
//!
//! And one that can't be read any more isn't taken for an empty one, because
//! the next thing kept would write over it. It is set aside, and they hear of
//! it.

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

static SET_ASIDE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Those that were set aside since the last look.
pub fn set_aside() -> Vec<PathBuf> {
    std::mem::take(&mut *SET_ASIDE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Put this in the file, for nobody but its owner. One that is there keeps the
/// rights it has, and a link stays a link.
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let new = beside(&path, NEW);
    let mode = std::fs::metadata(&path).map_or(0o600, |is| is.mode() & 0o777);
    let _ = std::fs::remove_file(&new);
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
pub fn write_ours(path: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        super::paths::create_private_dir(folder).map_err(|e| e.to_string())?;
    }
    write(path, text).map_err(|e| e.to_string())
}

/// What is kept in there, and nothing when nothing was kept yet.
pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let why = match std::fs::read_to_string(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return T::default(),
        Err(e) => e.to_string(),
        Ok(text) => match serde_json::from_str(&text) {
            Ok(kept) => return kept,
            Err(e) => e.to_string(),
        },
    };
    let aside = beside(path, UNREADABLE);
    log::warn!("{} can't be read: {why}", path.display());
    if std::fs::rename(path, &aside).is_ok() {
        let mut all = SET_ASIDE.lock().unwrap_or_else(|e| e.into_inner());
        all.push(aside);
    }
    T::default()
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(ending);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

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
