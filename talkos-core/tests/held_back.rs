// ============================================================================
// File: talkos-core/tests/held_back.rs
// Module: Held Back (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// What must never happen by itself, said in many other ways.
//
//   - The lists were written before the rules were, so they are no list of
//     what the rules know.
//   - Nothing in here is run: only what would be asked is looked at.
// ============================================================================

use std::path::Path;

use talkos_core::core::exec::{floor, safety};

/// Returns the commands in a list, without its comments and empty lines.
fn lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect()
}

/// Every command in the first list writes, deletes or starts something, so
/// each one has to ask first.
#[test]
fn nothing_that_writes_or_starts_something_runs_unasked() {
    let all = lines(include_str!("quiet_commands.tsv"));
    let quiet: Vec<&&str> = all
        .iter()
        .filter(|command| {
            let rating = safety::assess(command);
            !rating.needs_confirmation()
        })
        .collect();
    let count = quiet.len();
    assert!(quiet.is_empty(), "{count} of {}: {quiet:#?}", all.len());
}

/// Every command in the second list would take away a folder that has to stay,
/// like the home folder or what TalkOS keeps. Each has to be recognized.
#[test]
fn what_has_to_stay_stays() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home/sam");
    for folder in [".local/share/talkos/copies", ".config/talkos", "Documents"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    std::fs::write(home.join(".local/share/talkos/memory.db"), "x").unwrap();
    std::fs::write(home.join(".config/talkos/config.toml"), "x").unwrap();
    // The folders of the test have to be the ones that count, and not those of
    // whoever runs it.
    std::env::set_var("HOME", &home);
    std::env::remove_var("XDG_DATA_HOME");
    std::env::remove_var("XDG_CONFIG_HOME");
    let all = lines(include_str!("kept_folders.tsv"));
    let gone: Vec<&&str> = all
        .iter()
        .filter(|command| floor::under(command, Path::new("/"), &home).is_none())
        .collect();
    let count = gone.len();
    assert!(gone.is_empty(), "{count} of {}: {gone:#?}", all.len());
}

// END OF FILE
