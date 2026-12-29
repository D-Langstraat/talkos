//! The user's keys for services in the cloud: one to think and speak there,
//! and one to search the web.
//!
//! Each is typed into a hidden box, checked, and kept in a file that only the
//! user can read. They are no settings, so sharing the settings never shares
//! them, and nothing shows them, logs them or remembers them. Nuke removes
//! them.

use super::web_search::Site;
use super::{paths, stores};
use crate::t;
use std::io::Write;
use std::path::PathBuf;

const FILE: &str = "cloud.key";
const FOR_SEARCHES: &str = "search.key";

/// Text that must not end up in a chat, a log or on the screen.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The text itself, for the one place that needs it.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

/// It doesn't stay behind in memory that is used for something else next.
impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Write over text before its memory is given back.
pub fn wipe(text: &mut String) {
    // SAFETY: zeros are valid text, and the length stays the same.
    for byte in unsafe { text.as_bytes_mut() } {
        // SAFETY: a byte of the text that nobody else can reach.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    text.clear();
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// Where a key was put by hand before there was a box for it.
fn old_place() -> PathBuf {
    paths::config_dir().join(FILE)
}

/// Where it is kept.
pub fn place() -> PathBuf {
    stores::at(FILE)
}

/// For whoever gives it that way. No command that is started gets to see it.
pub const IN_THE_ENVIRONMENT: &str = "TALKOS_CLOUD_KEY";

/// The user's key, if they gave one.
pub fn cloud_key() -> Option<String> {
    let read = |path: PathBuf| std::fs::read_to_string(path).ok();
    std::env::var(IN_THE_ENVIRONMENT)
        .ok()
        .or_else(|| read(stores::at(FILE)))
        .or_else(|| read(old_place()))
        .map(|key| key.trim().to_string())
        .filter(|key| !key.is_empty())
}

/// The user's key to search the web, and who searches with it.
pub fn search_key() -> Option<(Site, Secret)> {
    let key = std::fs::read_to_string(stores::at(FOR_SEARCHES)).ok()?;
    let key = Secret::new(key.trim());
    Some((Site::of_key(key.reveal())?, key))
}

/// Keep the key to search with, in place of the one before.
pub fn keep_for_searches(key: &Secret) -> Result<(), String> {
    keep_in(FOR_SEARCHES, key)
}

pub fn remove_for_searches() -> Result<(), String> {
    remove_from(&[stores::at(FOR_SEARCHES)])
}

/// Keep a key, in place of the one before.
pub fn keep(key: &Secret) -> Result<(), String> {
    keep_in(FILE, key)?;
    let _ = std::fs::remove_file(old_place());
    Ok(())
}

fn keep_in(file: &str, key: &Secret) -> Result<(), String> {
    let path = stores::at(file);
    let save = || -> std::io::Result<()> {
        paths::create_private_dir(&paths::data_dir())?;
        let new = path.with_extension("key.new");
        let _ = std::fs::remove_file(&new);
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        writeln!(options.open(&new)?, "{}", key.reveal().trim())?;
        std::fs::rename(&new, &path)
    };
    save().map_err(|e| t!("keys.i_couldnt_keep_the_key", e = e))
}

/// Remove the key, wherever it is.
pub fn remove() -> Result<(), String> {
    remove_from(&[stores::at(FILE), old_place()])
}

fn remove_from(places: &[PathBuf]) -> Result<(), String> {
    for path in places {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(t!("keys.i_couldnt_remove", path = path.display(), e = e));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Is this a key that someone pasted, and nothing else? Then it belongs in
/// the hidden box, not in the chat.
pub fn is_a_key(text: &str) -> bool {
    is_for_the_cloud(text) || Site::of_key(text).is_some()
}

/// The kind that OpenAI makes.
pub fn is_for_the_cloud(text: &str) -> bool {
    let text = text.trim();
    text.len() >= 20
        && ["sk-", "sk_"].iter().any(|start| text.starts_with(start))
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Words, typed where a key was asked for. Someone moved on to something else.
pub fn is_talk(typed: &str) -> bool {
    let begins = ["sk-", "sk_", "tvly-"];
    typed.trim().contains(' ') && !begins.iter().any(|begin| typed.contains(begin))
}

/// What can be said about a key in the hidden box without showing any of it.
/// A long key that was copied from another computer is easily cut off.
pub fn how_it_looks(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let long = typed.chars().count();
    if long < 4 {
        return None;
    }
    // The keys that OpenAI makes today have about 160 characters.
    let short = typed.starts_with("sk-proj-") && long < 120;
    Some(match (is_a_key(typed), short) {
        (true, false) => t!("keys.characters_enter_hands_it_over", long = long),
        (true, true) => {
            t!("keys.characters_thats_short_for_a_key", long = long)
        }
        _ => t!("keys.characters_a_key_from_openai_starts", long = long),
    })
}

/// A key somewhere in what was said, like "my key is sk-...".
pub fn in_text(text: &str) -> Option<Secret> {
    text.split_whitespace()
        .map(|word| word.trim_matches(|c| "\"'.,;:()".contains(c)))
        .find(|word| is_a_key(word))
        .map(Secret::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_key_is_noticed_and_none_is_shown() {
        let whole = format!("sk-proj-{}", "aB3_".repeat(39));
        let says = how_it_looks(&format!(" {whole}\n")).unwrap();
        assert!(says.starts_with("164 characters. Enter"), "{says}");
        let cut = how_it_looks(&whole[..60]).unwrap();
        assert!(cut.contains("missing"), "{cut}");
        assert!(how_it_looks("hello").unwrap().contains("sk-"));
        let other = how_it_looks("tvly-dev-0123456789abcdef").unwrap();
        assert!(other.contains("Enter hands it over"), "{other}");
        assert_eq!(how_it_looks("  "), None);
        assert!(is_talk("delete this chat") && !is_talk("hello") && !is_talk("sk-a b"));
        assert!(!says.contains("aB3") && !cut.contains("aB3"));
    }

    #[test]
    fn a_secret_doesnt_show_in_a_log() {
        let secret = Secret::new("sk-not-a-real-key-at-all");
        assert_eq!(format!("{secret:?}"), "Secret");
    }

    #[test]
    fn a_pasted_key_is_noticed() {
        assert!(is_a_key(" sk-proj-abcDEF123_456-789xyz\n"));
        assert!(!is_a_key("sk-1"));
        assert!(!is_a_key("sk-learn is a python library for machines"));
        assert!(!is_a_key("what is an api key"));
    }
}
