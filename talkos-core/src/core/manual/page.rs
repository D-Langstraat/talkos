// ============================================================================
// File: talkos-core/src/core/manual/page.rs
// Module: Help Pages (Mallard)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns a help page of the desktop into plain text.
//
//   - The format is Mallard, which is XML with a word for each thing: a
//     button, a key, a step.
//   - How: it goes from tag to tag and keeps a list of those that are open.
//     That is less than a real XML reader does, and enough for these pages.
//   - `one_line` and `plain` are used by the other readers in this folder.
// ============================================================================

use super::Part;

/// What holds nothing for a reader.
const SKIPPED: &[&str] = &[
    "comment", "info", "media", "credit", "cite", "links", "tests",
];
/// These begin a line of their own.
const BLOCKS: &[&str] = &[
    "p", "title", "item", "note", "code", "screen", "desc", "td", "tr",
];

/// Reads a help page and returns its title, and the parts under their own
/// titles.
///
/// The one line about the page stands first in the text. Returns `None` for a
/// page without a title.
pub fn read(text: &str) -> Option<(String, Vec<Part>)> {
    let mut parts: Vec<Part> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    // What is said in one line about the whole page stands in "info".
    let mut about = String::new();
    let mut title = String::new();
    let mut now = Part::default();
    let mut said = String::new();
    // One entry for each list that is open: the number of the last step, or
    // `None` for a list without numbers.
    let mut steps: Vec<Option<usize>> = Vec::new();
    let mut keys = 0;
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let words = &rest[..at];
        let inside = |tag: &str| open.iter().any(|o| o == tag);
        let is_about = open.last().is_some_and(|o| o == "desc") && inside("info");
        if is_about {
            about.push_str(&plain(words));
        } else if !open.iter().any(|o| SKIPPED.contains(&o.as_str())) {
            said.push_str(&plain(words));
        }
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, rest)| rest);
            continue;
        }
        let Some((tag, after)) = rest[1..].split_once('>') else {
            break;
        };
        rest = after;
        let closes = tag.starts_with('/');
        let alone = tag.ends_with('/') || tag.starts_with(['?', '!']);
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_string();
        if alone {
            continue;
        }
        if closes {
            // Closes everything up to the tag with this name, so that one that
            // was never closed can not stay open.
            while open.pop().is_some_and(|o| o != name) {}
            match name.as_str() {
                "title" if !open.iter().any(|o| SKIPPED.contains(&o.as_str())) => {
                    let words = one_line(&std::mem::take(&mut said));
                    // The title of a note or a list belongs to its text.
                    match open.last().map(String::as_str) {
                        Some("page") => title = words,
                        Some("section") => now.title = words,
                        _ => add(&mut now.text, &words),
                    }
                }
                "keyseq" => keys = 0,
                "steps" | "list" | "terms" | "tree" => {
                    steps.pop();
                }
                "section" => {
                    finish(&mut now, &mut said, &mut parts);
                }
                _ if BLOCKS.contains(&name.as_str()) => {
                    let words = one_line(&std::mem::take(&mut said));
                    add(&mut now.text, &words);
                }
                _ => {}
            }
            continue;
        }
        match name.as_str() {
            "section" => finish(&mut now, &mut said, &mut parts),
            "steps" => steps.push(Some(0)),
            "list" | "terms" | "tree" => steps.push(None),
            "item" => {
                let sign = match steps.last_mut() {
                    Some(Some(nth)) => {
                        *nth += 1;
                        format!("{nth}. ")
                    }
                    _ => "- ".to_string(),
                };
                said.push_str(&sign);
            }
            // Keys that are pressed together are joined with a plus sign.
            "key" if open.last().is_some_and(|o| o == "keyseq") => {
                if keys > 0 {
                    said.push('+');
                }
                keys += 1;
            }
            _ => {}
        }
        open.push(name);
    }
    finish(&mut now, &mut said, &mut parts);
    if title.is_empty() {
        return None;
    }
    let about = one_line(&about);
    if !about.is_empty() {
        match parts.first_mut().filter(|first| first.title.is_empty()) {
            Some(first) => first.text = format!("{about}\n{}", first.text),
            None => parts.insert(
                0,
                Part {
                    title: String::new(),
                    text: about,
                },
            ),
        }
    }
    parts.retain(|part| !part.text.trim().is_empty());
    Some((title, parts))
}

/// Closes the part that was being read, and adds it to `parts`. `said` is text
/// that is not in it yet. Both are empty after it.
fn finish(now: &mut Part, said: &mut String, parts: &mut Vec<Part>) {
    let words = one_line(&std::mem::take(said));
    add(&mut now.text, &words);
    let done = std::mem::take(now);
    if !done.text.is_empty() || !done.title.is_empty() {
        parts.push(done);
    }
}

/// Adds a line to a text. An empty one, or a dash alone, is left out.
fn add(text: &mut String, line: &str) {
    if line.is_empty() || line == "-" {
        return;
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(line);
}

/// Returns the text on one line, with single spaces.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Returns the text with the signs that XML has to write in another way, like
/// "&lt;" for "<".
pub(super) fn plain(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&nbsp;", " "),
        ("&#160;", " "),
        // This one is last, so that "&amp;lt;" becomes "&lt;" and not "<".
        ("&amp;", "&"),
    ]
    .iter()
    .fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Title, keys, steps, sections and notes come out as text, and what is not
    /// for readers is gone.
    #[test]
    fn a_help_page_reads_like_a_page() {
        let page = r##"<?xml version="1.0"?>
<page xmlns="http://projectmallard.org/1.0/" type="topic" id="kettle">
  <info><link type="guide" xref="x"/><credit><name>Someone</name></credit>
    <desc>Boil water &amp; keep it warm.</desc></info>
  <title>Use the kettle</title>
  <comment><p>Not for readers.</p></comment>
  <p>Press <gui>Boil</gui> or
     <keyseq><key>Super</key><key>K</key></keyseq>.</p>
  <steps><title>To clean it:</title>
    <item><p>Empty it.</p></item>
    <item><p>Fill it with <em>vinegar</em>.</p></item>
  </steps>
  <section id="cold"><title>When it stays cold</title>
    <list><item><p>Check the plug.</p></item></list>
    <note><p>Never open it.</p></note>
  </section>
</page>"##;
        let (title, parts) = read(page).unwrap();
        assert_eq!(title, "Use the kettle");
        assert_eq!(
            parts[0].text,
            "Boil water & keep it warm.\nPress Boil or Super+K.\nTo clean it:\n1. Empty it.\n\
             2. Fill it with vinegar."
        );
        assert_eq!(parts[1].title, "When it stays cold");
        assert_eq!(parts[1].text, "- Check the plug.\nNever open it.");
        assert_eq!(parts.len(), 2);
    }
}

// END OF FILE
