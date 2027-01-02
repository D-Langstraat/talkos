// ============================================================================
// File: talkos-core/tests/language.rs
// Module: Language (test of the source code)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The language file and the code say the same things, and nothing new is said
// outside of it.
//
//   - What people read stands in talkos-core/lang, and the code fetches it by
//     a key with the macro `t!`.
//   - These tests read the source as plain text. They are no real parser for
//     Rust, and know just enough of it to find the strings.
// ============================================================================

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// ============================================================================
// Internal Helpers: Reading the Code
// ============================================================================

/// Returns the folder of the whole project.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

/// Returns the Rust files of the product, each as its path and its text. The
/// tests at the end of a file are cut off.
fn code() -> Vec<(String, String)> {
    /// Collects all Rust files under `folder` into `all`.
    fn walk(folder: &Path, all: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, all);
            } else if path.extension().is_some_and(|e| e == "rs") {
                all.push(path);
            }
        }
    }
    let mut files = Vec::new();
    for part in ["talkos-core", "talkos-overlay", "talkos-service"] {
        walk(&root().join(part).join("src"), &mut files);
    }
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap();
            let end = text.find("#[cfg(test)]\nmod ").unwrap_or(text.len());
            let name = path.strip_prefix(root()).unwrap().display().to_string();
            (name, text[..end].to_string())
        })
        .collect()
}

/// Finds each string in the code, and returns where it starts and ends, with
/// its quotes.
///
/// Comments and raw strings like r"..." are passed over, and so are single
/// characters, because a quote in one of those begins nothing.
fn strings(code: &str) -> Vec<(usize, usize)> {
    let bytes = code.as_bytes();
    let (mut found, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        match bytes[at] {
            b'/' if bytes.get(at + 1) == Some(&b'/') => {
                at += code[at..].find('\n').unwrap_or(code.len() - at);
            }
            b'r' if matches!(bytes.get(at + 1), Some(b'"' | b'#'))
                && !bytes[at.saturating_sub(1)].is_ascii_alphanumeric() =>
            {
                let marks = bytes[at + 1..].iter().take_while(|b| **b == b'#').count();
                if bytes.get(at + 1 + marks) != Some(&b'"') {
                    at += 1;
                    continue;
                }
                let end = format!("\"{}", "#".repeat(marks));
                let from = at + 2 + marks;
                at = from + code[from..].find(&end).unwrap() + end.len();
            }
            b'"' => {
                let from = at;
                at += 1;
                while bytes[at] != b'"' {
                    // A backslash takes the next letter with it, so a quote
                    // behind it does not end the string.
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                at += 1;
                found.push((from, at));
            }
            // A character, and not the name of a lifetime.
            b'\'' if bytes.get(at + 1) == Some(&b'\\') => {
                at += 3 + code[at + 3..].find('\'').unwrap_or(0);
            }
            b'\'' => {
                let next = code[at + 1..].chars().next().map_or(1, char::len_utf8);
                at += if bytes.get(at + 1 + next) == Some(&b'\'') {
                    next + 2
                } else {
                    1
                };
            }
            _ => at += 1,
        }
    }
    found
}

// ============================================================================
// Internal Helpers: Reading the Texts
// ============================================================================

/// Returns the names of the gaps in a text: "count" for "{count} files".
fn slots(text: &str) -> BTreeSet<String> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}'))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Returns the keys of a language file with the texts under them.
///
/// A key looks like "timer.stop". Each text has a kind: empty for a single
/// text, "one" or "other" where it depends on a number, and "any" for one of a
/// list.
fn texts(file: &Path) -> BTreeMap<String, Vec<(String, String)>> {
    /// Goes through one table and those inside of it. `under` is the key so
    /// far.
    fn walk(under: &str, table: &toml::Table, all: &mut BTreeMap<String, Vec<(String, String)>>) {
        for (name, value) in table {
            let key = if under.is_empty() {
                name.clone()
            } else {
                format!("{under}.{name}")
            };
            match value {
                toml::Value::String(text) => {
                    all.insert(key, vec![(String::new(), text.clone())]);
                }
                toml::Value::Table(kinds) if kinds.contains_key("other") => {
                    let texts = kinds
                        .iter()
                        .map(|(kind, text)| (kind.clone(), text.as_str().unwrap().to_string()));
                    all.insert(key, texts.collect());
                }
                toml::Value::Table(inner) => walk(&key, inner, all),
                toml::Value::Array(list) => {
                    let texts = list
                        .iter()
                        .map(|t| ("any".to_string(), t.as_str().unwrap().into()));
                    all.insert(key, texts.collect());
                }
                other => panic!("{key} is no text: {other}"),
            }
        }
    }
    let mut all = BTreeMap::new();
    let table = std::fs::read_to_string(file).unwrap().parse().unwrap();
    walk("", &table, &mut all);
    all
}

/// Returns the English texts, which are the ones that all others follow.
fn english() -> BTreeMap<String, Vec<(String, String)>> {
    texts(&root().join("talkos-core/lang/en/says.toml"))
}

// ============================================================================
// Internal Helpers: What Is Said
// ============================================================================

/// Finds every `t!` in the code, and returns the file, the key, and the names
/// of what it fills in.
fn said() -> Vec<(String, String, BTreeSet<String>)> {
    let mut all = Vec::new();
    for (file, code) in code() {
        let strings = strings(&code);
        for (i, (from, to)) in strings.iter().enumerate() {
            let before = code[..*from].trim_end();
            let is_said = before
                .strip_suffix("t!(")
                .is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
            if !is_said {
                continue;
            }
            // From here on it reads to the bracket that closes the `t!`.
            // `depth` counts the brackets that were opened in between, and
            // `word` is what may become a name.
            let (mut depth, mut at, mut next) = (0, *to, i + 1);
            let (mut names, mut word) = (BTreeSet::new(), String::new());
            let bytes = code.as_bytes();
            loop {
                // A string is jumped over as a whole, so a comma or a bracket
                // in it does not count.
                if strings.get(next).is_some_and(|(from, _)| *from == at) {
                    at = strings[next].1;
                    next += 1;
                    continue;
                }
                match bytes[at] {
                    b')' | b']' | b'}' if depth == 0 => break,
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => depth -= 1,
                    b',' if depth == 0 => word.clear(),
                    b'=' if depth == 0
                        && !word.starts_with('\0')
                        && !matches!(bytes[at + 1], b'=' | b'>') =>
                    {
                        names.insert(word.trim().to_string());
                        word.clear();
                        // What follows is the value, up to the next comma.
                        word.push('\0');
                    }
                    c if depth == 0 && !word.starts_with('\0') => word.push(c as char),
                    _ => {}
                }
                at += 1;
            }
            all.push((file.clone(), code[from + 1..to - 1].to_string(), names));
        }
    }
    all
}

// ============================================================================
// Testing
// ============================================================================

/// Each key in the code has a text with exactly the gaps that get filled, and
/// each text is used by something.
#[test]
fn everything_that_is_said_has_its_text() {
    let texts = english();
    let said = said();
    assert!(said.len() > 1000, "{}", said.len());
    let mut wrong = Vec::new();
    for (file, key, fills) in &said {
        let Some(all) = texts.get(key) else {
            wrong.push(format!("{file}: no text for {key}"));
            continue;
        };
        for (_, text) in all {
            // A text for one may leave the number out.
            let asks = slots(text);
            if !asks.is_subset(fills) || all.len() == 1 && asks != *fills {
                wrong.push(format!("{file}: {key} has {asks:?}, and gets {fills:?}"));
            }
        }
        if all.len() > 1 && !fills.contains("count") {
            wrong.push(format!("{file}: {key} depends on a count, and gets none"));
        }
    }
    let mut used: BTreeSet<&String> = said.iter().map(|(_, key, _)| key).collect();
    // Some are looked up by a key from a list, or from the name of a piece.
    let code: String = code().into_iter().map(|(_, text)| text).collect();
    let names_in_code: BTreeSet<String> = strings(&code)
        .into_iter()
        .map(|(from, to)| {
            let words = code[from..to].to_lowercase().replace('\'', "");
            let words = words.split(|c: char| !c.is_ascii_alphanumeric());
            let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
            words.join("_")
        })
        .collect();
    used.extend(texts.keys().filter(|key| {
        let (part, name) = key.split_once('.').unwrap();
        match part {
            "in_the_window" => code.contains(&format!("\"{}\"", name.split('.').next().unwrap())),
            // By the English name in a list, or a part of it.
            "can" | "skills" | "holds" | "boxes" | "boxes_more" | "kinds_of_files" | "file_is"
            | "by_itself" | "same_name" | "tool_names" | "tool_about" | "tool_off" => {
                let name = name.trim_end_matches("_in_short");
                names_in_code.contains(name)
            }
            _ => code.contains(&format!("\"{key}\"")),
        }
    }));
    for key in texts.keys().filter(|key| !used.contains(key)) {
        wrong.push(format!("nobody says {key}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Another language may lack a text, and then English is shown. What it has
/// must fit.
#[test]
fn other_languages_fit_the_english_one() {
    let english = english();
    let names = |path: &Path| -> BTreeSet<String> {
        let facts: toml::Table = std::fs::read_to_string(path).unwrap().parse().unwrap();
        facts.keys().cloned().collect()
    };
    for entry in std::fs::read_dir(root().join("talkos-core/lang")).unwrap() {
        let folder = entry.unwrap().path();
        if !folder.is_dir() {
            continue;
        }
        for file in ["paco.toml", "system.toml"] {
            let known = names(&root().join("talkos-core/lang/en").join(file));
            let theirs = names(&folder.join(file));
            let new: Vec<_> = theirs.difference(&known).collect();
            assert!(new.is_empty(), "{}: {new:?}", folder.display());
        }
        let path = folder.join("says.toml");
        for (key, all) in texts(&path) {
            let at = format!("{}: {key}", path.display());
            let ours = english
                .get(&key)
                .unwrap_or_else(|| panic!("{at} isn't in English"));
            let known: BTreeSet<String> = ours.iter().flat_map(|(_, t)| slots(t)).collect();
            for (_, text) in &all {
                assert!(slots(text).is_subset(&known), "{at}: {text}");
                // What is added to a sentence keeps its space.
                let edge = |t: &str| (t.starts_with(' '), t.ends_with(' '));
                assert_eq!(edge(text), edge(&ours[0].1), "{at}: {text:?}");
            }
        }
    }
}

/// Reads like something for people, and not like code, a path or a query.
///
/// It is a guess: a capital letter in front, at least two words, and none of
/// the signs that code has.
fn is_a_sentence(text: &str) -> bool {
    let words = text.split_whitespace().filter(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphabetic());
        w.len() > 1 && w.chars().all(|c| c.is_alphabetic() || c == '\'')
    });
    // "xargs -0 -n 3" is a line for a shell.
    let is_option = |w: &str| w.len() == 2 && w.starts_with('-') && w != "--";
    let start = text.trim_start_matches([' ', '"']).chars().next();
    start.is_some_and(|c| c.is_uppercase() || c == '{')
        && words.count() >= 2
        && !text.split(' ').any(is_option)
        && ![
            "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "VACUUM", "$(", "&&", "=\"",
        ]
        .iter()
        .any(|sign| text.contains(sign))
}

/// What is still said in the code, counted for each file. The list may only
/// get shorter: a new sentence goes into the language file. After moving some,
/// run this with `UPDATE_THE_LIST=1`.
#[test]
fn nothing_new_is_said_outside_of_the_language_file() {
    let list = root().join("talkos-core/lang/still_in_the_code.tsv");
    let mut now = BTreeMap::new();
    for (file, code) in code() {
        let count = strings(&code)
            .into_iter()
            .filter(|(from, to)| is_a_sentence(&code[from + 1..to - 1]))
            .count();
        if count > 0 {
            now.insert(file, count);
        }
    }
    if std::env::var_os("UPDATE_THE_LIST").is_some() {
        let lines: String = now.iter().map(|(f, n)| format!("{n}\t{f}\n")).collect();
        std::fs::write(&list, lines).unwrap();
        return;
    }
    let before: BTreeMap<String, usize> = std::fs::read_to_string(&list)
        .unwrap()
        .lines()
        .map(|line| {
            let (count, file) = line.split_once('\t').unwrap();
            (file.to_string(), count.parse().unwrap())
        })
        .collect();
    let more: Vec<String> = now
        .iter()
        .filter(|(file, count)| before.get(*file).copied().unwrap_or(0) < **count)
        .map(|(file, count)| {
            let was = before.get(file).copied().unwrap_or(0);
            format!("{file}: {count}, was {was}")
        })
        .collect();
    assert!(
        more.is_empty(),
        "New sentences belong in talkos-core/lang/en/says.toml, with t!(\"part.name\"):\n{}",
        more.join("\n")
    );
}

// END OF FILE
