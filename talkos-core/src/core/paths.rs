//! Where TalkOS keeps things on disk.
//!
//! State lives in the user's data directory and settings in their config
//! directory, never in the folder TalkOS happened to be started from. Each
//! location has an environment override so tests, containers and side-by-side
//! installs stay apart.

use std::env;
use std::path::{Path, PathBuf};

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

/// Show a path the way people write it, with `~` for the home folder.
pub fn friendly(path: &Path) -> String {
    match path.strip_prefix(home_dir()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Create a directory only its owner can read.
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

    #[test]
    fn tilde_expands_only_as_a_whole_first_component() {
        assert_eq!(expand_home("~"), home_dir());
        assert_eq!(expand_home("~/Music"), home_dir().join("Music"));
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
        assert_eq!(expand_home("/etc"), PathBuf::from("/etc"));
    }

    #[test]
    fn friendly_paths_round_trip() {
        let path = home_dir().join("Documents/plan.md");
        assert_eq!(friendly(&path), "~/Documents/plan.md");
        assert_eq!(expand_home(&friendly(&path)), path);
        assert_eq!(friendly(&home_dir()), "~");
    }
}
