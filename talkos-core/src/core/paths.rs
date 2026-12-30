// ============================================================================
// File: talkos-core/src/core/paths.rs
// Module: Paths
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says where TalkOS keeps things on disk.
//
//   - State lives in the user's data folder and settings in their config
//     folder, never in the folder TalkOS happened to be started from.
//   - The data folder, the config folder and the socket each have a variable
//     that changes them. So tests, containers and installs side by side stay
//     apart.
// ============================================================================

use std::env;
use std::path::{Path, PathBuf};

/// Returns the folder that the variable `var` names. If it is not set or empty,
/// this is a folder "talkos" inside `fallback`, or inside `.talkos` in the home
/// folder.
fn dir(var: &str, fallback: Option<PathBuf>) -> PathBuf {
    match env::var_os(var) {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => fallback
            .unwrap_or_else(|| home_dir().join(".talkos"))
            .join("talkos"),
    }
}

/// The user's home folder, or `/` when the environment names none.
pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Databases, logs and history (`~/.local/share/talkos`).
pub fn data_dir() -> PathBuf {
    dir("TALKOS_DATA_DIR", dirs::data_dir())
}

/// Settings and the cloud key (`~/.config/talkos`).
pub fn config_dir() -> PathBuf {
    dir("TALKOS_CONFIG_DIR", dirs::config_dir())
}

/// The socket the TalkOS service listens on. It sits in the per-user runtime
/// directory, which only that user can enter.
pub fn socket_path() -> PathBuf {
    if let Some(path) = env::var_os("TALKOS_SOCKET").filter(|p| !p.is_empty()) {
        return PathBuf::from(path);
    }
    runtime_dir().join("talkos.sock")
}

/// For what lives as long as they are signed in. Only they can enter it, and
/// where there is none, their own folder serves: never one that is shared.
pub fn runtime_dir() -> PathBuf {
    env::var_os("XDG_RUNTIME_DIR")
        .filter(|p| !p.is_empty())
        .map_or_else(data_dir, PathBuf::from)
}

/// Turn `~` and `~/x` into a real path. Anything else is left alone.
pub fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => home_dir(),
        Some(rest) if rest.starts_with('/') => home_dir().join(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
    }
}

/// The path as it is on the disk, whichever letters somebody wrote small. With
/// two that differ only in that, nobody can tell which one was meant.
pub fn in_any_case(path: &Path) -> Option<PathBuf> {
    let mut found = PathBuf::new();
    for part in path.components() {
        let next = found.join(part);
        if next.exists() {
            found = next;
            continue;
        }
        let said = part.as_os_str().to_string_lossy().to_lowercase();
        let names = std::fs::read_dir(&found).ok()?.flatten();
        let mut same = names.filter(|e| e.file_name().to_string_lossy().to_lowercase() == said);
        found = same.next()?.path();
        if same.next().is_some() {
            return None;
        }
    }
    Some(found)
}

/// Show a path the way people write it, with `~` for the home folder.
///
/// This is for showing only. `expand_home` turns it back into a real path.
pub fn friendly(path: &Path) -> String {
    match path.strip_prefix(home_dir()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Create a directory only its owner can read.
///
/// The folders above it are made too if they are missing. A folder that is
/// already there gets the same rights: 0o700 means that only the owner can
/// enter, read and write.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tilde stands for the home folder only when it is alone or before a
    /// slash.
    #[test]
    fn tilde_expands_only_as_a_whole_first_component() {
        assert_eq!(expand_home("~"), home_dir());
        assert_eq!(expand_home("~/Music"), home_dir().join("Music"));
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
        assert_eq!(expand_home("/etc"), PathBuf::from("/etc"));
    }

    /// A path that is made friendly can be turned back into the same path.
    #[test]
    fn friendly_paths_round_trip() {
        let path = home_dir().join("Documents/plan.md");
        assert_eq!(friendly(&path), "~/Documents/plan.md");
        assert_eq!(expand_home(&friendly(&path)), path);
        assert_eq!(friendly(&home_dir()), "~");
    }

    #[test]
    fn a_path_is_found_in_any_case() {
        let dir = tempfile::tempdir().unwrap();
        let attic = dir.path().join("Documents/Attic");
        std::fs::create_dir_all(&attic).unwrap();
        let said = dir.path().join("documents/attic");
        assert_eq!(in_any_case(&said), Some(attic));
        assert_eq!(in_any_case(&dir.path().join("documents/cellar")), None);
        std::fs::create_dir_all(dir.path().join("Documents/ATTIC")).unwrap();
        assert_eq!(in_any_case(&said), None, "it could be either");
    }
}

// END OF FILE
