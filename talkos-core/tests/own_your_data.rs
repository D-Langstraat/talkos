// ============================================================================
// File: talkos-core/tests/own_your_data.rs
// Module: Own Your Data (test)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// People control their own data: every store is listed and can be cleared.
//
//   - The list is STORES in talkos_core::core::stores. Whatever TalkOS keeps
//     has to be on it, because the menu and the clearing go by it.
// ============================================================================

use std::path::{Path, PathBuf};

use talkos_core::core::paths;
use talkos_core::core::stores::{self, Part, STORES};

/// Collects all Rust files under `folder` into `found`.
fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for path in std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|e| e.path())
    {
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

/// Only two files may make a path in the data folder. A file made there
/// without going through the list would never be shown or cleared.
#[test]
fn only_the_list_of_stores_makes_paths_in_the_data_folder() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for part in [
        "talkos-core/src",
        "talkos-service/src",
        "talkos-shell/src",
        "talkos-overlay/src",
        "llm",
    ] {
        rust_files(&root.join(part), &mut files);
    }
    assert!(files.len() > 50);
    for file in files {
        if file.ends_with("core/paths.rs") || file.ends_with("core/stores.rs") {
            continue;
        }
        // Without spaces and line ends, so that it is found however the code
        // is laid out.
        let text: String = std::fs::read_to_string(&file)
            .unwrap()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        for way in [
            "data_dir().join",
            "=data_dir()",
            "=paths::data_dir()",
            "join(\"talkos\")",
        ] {
            assert!(
                !text.contains(way),
                "{} makes a path in the data folder. Add the store to core/stores.rs and use stores::at.",
                file.display()
            );
        }
    }
}

/// Fills every store, clears all or a part, and looks at what is left. Only
/// the note on how the desktop was before may stay, because it is the way
/// back.
#[test]
fn clearing_leaves_nothing_but_the_way_back() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("TALKOS_DATA_DIR", dir.path());
    let fill = || {
        for store in STORES {
            let path = stores::at(store.name);
            if store.name.contains('.') {
                std::fs::write(&path, "robin lives in Oslo").unwrap();
                // The database writes new things into a second file with this
                // ending first, so that one has to go too.
                std::fs::write(format!("{}-wal", path.display()), "robin").unwrap();
            } else {
                std::fs::create_dir_all(path.join("deep")).unwrap();
                std::fs::write(
                    path.join("deep/one.log"),
                    "said: robin lives in Oslo\nfine\n",
                )
                .unwrap();
            }
        }
    };
    let left = || -> Vec<String> {
        std::fs::read_dir(paths::data_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| !name.starts_with("desktop-before.json"))
            .collect()
    };

    fill();
    assert_eq!(stores::list().len(), STORES.len());
    assert!(stores::strays().is_empty());
    stores::clear_all().unwrap();
    assert_eq!(left(), Vec::<String>::new());

    // One kind at a time.
    fill();
    stores::clear(&[Part::Search]).unwrap();
    assert!(!left()
        .iter()
        .any(|n| n.starts_with("files.db") || n == "semantic_index"));
    assert!(left().contains(&"memory.db".to_string()));

    // Forgetting one thing reaches the logs.
    // The database is no real one here. That is said, and the logs are clean.
    assert!(stores::scrub_records("Robin lives in Oslo").is_err());
    let log = std::fs::read_to_string(stores::at("logs").join("deep/one.log")).unwrap();
    assert_eq!(log, "fine\n");

    std::fs::write(dir.path().join("surprise.txt"), "x").unwrap();
    assert_eq!(stores::strays(), ["surprise.txt"]);
}

// END OF FILE
