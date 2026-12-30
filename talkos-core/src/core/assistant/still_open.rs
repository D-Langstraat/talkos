//! A file that is open in the text editor while something here changes it.
//!
//! The editor asks then which of the two it should be. As long as nobody has
//! typed anything there that isn't saved, there is only one answer. When
//! somebody has, that is said before anything is written.

use super::engine::Assistant;
use super::finish::seems_unsaved;
use super::folder_levels;
use crate::core::exec::plan::quote;
use crate::core::exec::runner;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const RELOAD: &str = include_str!("reload.js");
/// It waits until somebody comes back to the window, and ends by itself.
const PATIENCE: Duration = Duration::from_secs(16 * 60);
/// How many of them wait at the same time.
const MOST: usize = 4;
static WAITING: AtomicUsize = AtomicUsize::new(0);

fn name_of(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// "notes.txt (~/Desktop) - Text Editor", with a sign before it while it isn't
/// saved.
fn shows(title: &str, name: &str) -> bool {
    let title = title.trim().trim_start_matches(['*', '•', '●']).trim();
    title.strip_prefix(name).is_some_and(|rest| {
        let next = rest.trim_start_matches(' ');
        next.is_empty() || next.starts_with(['(', '-', '–', '—'])
    })
}

impl Assistant {
    /// The name of a file that this would change, and that somebody is still
    /// typing in.
    pub(super) fn is_typed_in(&self, commands: &[String], cwd: &Path) -> Option<String> {
        let mut files = folder_levels::changed_by(commands, cwd);
        files.retain(|file| file.is_file());
        if files.is_empty() {
            return None;
        }
        let open = self.windows();
        files.iter().map(|file| name_of(file)).find(|name| {
            open.iter()
                .any(|window| seems_unsaved(&window.title) && shows(&window.title, name))
        })
    }

    /// These have something else in them now. Where one is open and nothing is
    /// lost by it, its window shows that by itself.
    pub(super) fn show_what_changed(&self, files: &[PathBuf]) {
        let names: Vec<String> = files
            .iter()
            .filter(|file| file.is_file())
            .map(|file| name_of(file))
            .collect();
        if names.is_empty() {
            return;
        }
        let open = self.windows();
        let is_open = |name: &&String| {
            open.iter()
                .any(|window| shows(&window.title, name) && !seems_unsaved(&window.title))
        };
        let names: Vec<String> = names
            .iter()
            .filter(is_open)
            .map(|name| quote(name))
            .collect();
        if names.is_empty() {
            return;
        }
        let command = format!("gjs -c {} {}", quote(RELOAD), names.join(" "));
        let (run, home) = (self.parts.runner.clone(), self.parts.home.clone());
        if WAITING.fetch_add(1, Ordering::Relaxed) >= MOST {
            WAITING.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        std::thread::spawn(move || {
            runner::without_showing(|| run.run(&command, &home, PATIENCE));
            WAITING.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_known_by_the_file_in_its_title() {
        for title in [
            "notes.txt (~/Desktop) - Text Editor",
            "• notes.txt (~/Desktop) - Text Editor",
            "notes.txt - Text Editor",
            "notes.txt",
        ] {
            assert!(shows(title, "notes.txt"), "{title}");
        }
        for title in [
            "my notes.txt - Text Editor",
            "notes.txt.bak - Text Editor",
            "Files",
        ] {
            assert!(!shows(title, "notes.txt"), "{title}");
        }
    }
}
