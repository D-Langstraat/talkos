// ============================================================================
// File: talkos-core/tests/one_computer.rs
// Module: One Computer (test of the source code)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// To whoever sits in front of it, TalkOS and what is under it are one thing.
// Paco speaks as the computer. So what he says names Ubuntu only where the
// question is about that, or where it has to be right.
//
//   - How: the texts in the source code are read and searched for the name.
//   - Limit: the language files in talkos-core/lang are not read here.
// ============================================================================

use std::path::Path;

/// Where the name belongs, and why.
const ALLOWED: &[(&str, &str)] = &[
    ("Ask Ubuntu", "the name of a website"),
    ("based on Ubuntu", "someone asks what this is"),
    ("Ubuntu 26.04 LTS", "a version, as the system writes it"),
    // Said to the model, which has to write commands that work here.
    ("to their Ubuntu computer", "for the model"),
    ("on an Ubuntu computer with Bash", "for the model"),
    ("about their own Ubuntu computer", "for the model"),
    ("about their Ubuntu computer", "for the model"),
    ("in this Ubuntu computer", "for the model"),
    ("don't call the system Ubuntu", "for the model"),
];

/// Collects all Rust files under `folder` into `all`.
fn sources(folder: &Path, all: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, all);
        } else if path.extension().is_some_and(|e| e == "rs") {
            all.push(path);
        }
    }
}

/// Returns the texts in a file of Rust, without comments and without its
/// tests.
///
/// It goes from quote to quote and is no real parser, so now and then
/// something that is no text comes along. That does no harm here.
fn texts(code: &str) -> Vec<String> {
    let code = code.split("#[cfg(test)]\nmod tests").next().unwrap_or(code);
    let code: String = code
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut found = Vec::new();
    let mut letters = code.chars().peekable();
    while let Some(c) = letters.next() {
        // A quote as a letter opens nothing.
        if c == '\'' && letters.peek() == Some(&'"') {
            letters.next();
            continue;
        }
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = letters.next() {
            match c {
                '"' => break,
                '\\' => match letters.next() {
                    // The line goes on after the spaces.
                    Some('\n') => while letters.next_if(|c| c.is_whitespace()).is_some() {},
                    Some(other) => text.push(other),
                    None => break,
                },
                other => text.push(other),
            }
        }
        found.push(text);
    }
    found
}

/// No text with the word Ubuntu in it is outside of the list above. That many
/// texts were read shows that the search itself still works.
#[test]
fn paco_speaks_as_the_computer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for part in [
        "talkos-core/src",
        "talkos-overlay/src",
        "talkos-service/src",
        "talkos-shell/src",
    ] {
        sources(&root.join(part), &mut files);
    }
    let mut others = Vec::new();
    let mut read = 0;
    for file in files {
        for text in texts(&std::fs::read_to_string(&file).unwrap()) {
            read += 1;
            let whole_word = text
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word == "Ubuntu");
            // One word alone is a name to look for, not something said.
            let said = text.contains(' ');
            if whole_word && said && !ALLOWED.iter().any(|(part, _)| text.contains(part)) {
                others.push(format!("{}: {text}", file.display()));
            }
        }
    }
    assert!(read > 5_000, "only {read} texts were read");
    assert!(others.is_empty(), "{others:#?}");
}

// END OF FILE
