// ============================================================================
// File: talkos-service/tests/privacy.rs
// Module: Privacy (test of the source code)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Keeps the promise in the README true: code that can reach another computer
// lives in a handful of named files, and a new one has to be added here on
// purpose, where a reviewer will see it.
//
//   - How: every Rust file of the project is read as text and searched for the
//     names of what can open a connection. Comments count too.
//   - Limit: programs that TalkOS starts, like a browser, are not covered.
// ============================================================================

use std::path::Path;

/// Who may open connections, and why.
///
/// The path is from the root of the project.
const MAY_CONNECT: &[(&str, &str)] = &[
    (
        "talkos-core/tests/people/mod.rs",
        "a test that asks the model on this computer",
    ),
    ("llm/ollama/src/lib.rs", "the model on this computer"),
    (
        "llm/cloud/src/lib.rs",
        "the cloud model, only with a permit from the gate",
    ),
    (
        "talkos-core/src/core/assistant/get_model.rs",
        "the model and the program that runs it, after a yes",
    ),
    (
        "talkos-core/src/core/assistant/episodes.rs",
        "the episodes of a show, after a yes",
    ),
    (
        "talkos-core/src/core/encyclopedia.rs",
        "its tests, which answer for a site on this computer",
    ),
    (
        "talkos-core/src/core/web_page.rs",
        "one page of the web: of an encyclopedia or a free picture after a yes or a standing one, \
         or a page whose address someone gave",
    ),
    (
        "talkos-core/src/core/web_search.rs",
        "a search of the web with a key of the person's own, after a yes or a standing one",
    ),
    (
        "talkos-core/src/core/skills/builtin/system_weather.rs",
        "the weather, when asked for it",
    ),
    (
        "talkos-core/src/core/tts/openai_backend.rs",
        "the cloud voice, when switched on",
    ),
    ("talkos-core/src/testing.rs", "a fake server for tests"),
    (
        "talkos-core/src/core/exec/only_looking/mod.rs",
        "its tests, which listen on this computer to see that nobody who only looks gets through",
    ),
    (
        "talkos-service/tests/service.rs",
        "a test with a fake model on this computer",
    ),
    (
        "talkos-core/tests/people/meanings.rs",
        "a test that asks the Ollama on this computer, when there is one",
    ),
];

/// Collects all Rust files under `folder` into `found`. What the compiler made
/// and hidden folders are left out.
fn rust_files(folder: &Path, found: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() && name != "target" && !name.starts_with('.') {
            rust_files(&path, found);
        } else if name.ends_with(".rs") {
            found.push(path);
        }
    }
}

/// No file outside of MAY_CONNECT names anything that can open a connection.
#[test]
fn only_named_files_can_reach_the_network() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    rust_files(root, &mut files);
    assert!(files.len() > 50);
    let ways_out = [
        "reqwest",
        "TcpStream",
        "UdpSocket",
        "TcpListener",
        "hyper::",
        "ureq",
        "tungstenite",
    ];
    for file in files {
        let name = file
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if name == "talkos-service/tests/privacy.rs" || MAY_CONNECT.iter().any(|(f, _)| *f == name)
        {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for way in ways_out {
            assert!(
                !text.contains(way),
                "{name} uses {way}, and it isn't on the list"
            );
        }
    }
}

/// A permit for the cloud can be made in one place only, the gate. Whoever has
/// one has therefore been through it.
#[test]
fn a_permit_is_only_made_in_the_gate() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    rust_files(root, &mut files);
    let makers: Vec<_> = files
        .iter()
        .filter(|f| !f.ends_with("tests/privacy.rs"))
        .filter(|f| std::fs::read_to_string(f).unwrap().contains("Permit(())"))
        .collect();
    assert_eq!(makers.len(), 1);
    assert!(makers[0].ends_with("assistant/gate.rs"));
}

// END OF FILE
