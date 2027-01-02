// ============================================================================
// File: talkos-core/src/core/manual/others.rs
// Module: Packages, Notes and Settings
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Reads what else on this computer says what it is.
//
//   - Packages: the description of each one that is installed, from the list
//     that dpkg keeps.
//   - Notes: the README and the like that came with a package.
//   - Settings: what each setting does, from the schema files.
//
// Each function gets text and returns pages. The files are read in `mod.rs`.
// ============================================================================

use super::page::one_line;
use super::{Kind, Page, Part};
use crate::t;

/// Parts of the system that nobody asks about by name.
const NOT_ASKED_FOR: &[&str] = &[
    "libs",
    "libdevel",
    "oldlibs",
    "debug",
    "introspection",
    "localization",
    "kernel",
    "python",
    "perl",
];

/// Lists the packages in dpkg's own list that are worth a page: the name, and
/// a number that changes with the version.
///
/// Left out are packages that are not installed and the kinds in
/// NOT_ASKED_FOR.
pub fn packages(status: &str) -> Vec<(&str, i64)> {
    // Returns where the value of a field begins and ends in the block. A field
    // only counts at the start of a line.
    let field = |block: &'_ str, name: &str| -> Option<(usize, usize)> {
        let at = match block.starts_with(name) {
            true => 0,
            false => block.find(&format!("\n{name}"))? + 1,
        };
        let from = at + name.len();
        let end = block[from..]
            .find('\n')
            .map_or(block.len(), |end| from + end);
        Some((from, end))
    };
    status
        .split("\n\n")
        .filter_map(|block| {
            let get = |name: &str| field(block, name).map(|(from, end)| block[from..end].trim());
            let section = get("Section: ").unwrap_or_default();
            let section = section.rsplit('/').next().unwrap_or_default();
            if get("Status: ") != Some("install ok installed") || NOT_ASKED_FOR.contains(&section) {
                return None;
            }
            let version = get("Version: ").unwrap_or_default();
            // Makes one number out of the letters of the version. The index
            // only needs to see that it is another one, so it does not have to
            // be a good hash.
            let number = version
                .bytes()
                .fold(7i64, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
            Some((get("Package: ")?, number))
        })
        .collect()
}

/// Returns the page of the package `name` from dpkg's list, or `None` if it is
/// not there or has no description.
pub fn package(status: &str, name: &str) -> Option<Page> {
    let head = ["Package: ", name, "\n"].concat();
    let from = match status.starts_with(&head) {
        true => 0,
        false => status.find(&format!("\n{head}"))? + 1,
    };
    let block = status[from..].split("\n\n").next()?;
    let (_, told) = block.split_once("\nDescription: ")?;
    let mut lines = told.split('\n');
    let about = lines.next()?.trim().to_string();
    // The rest is set in by a space, and " ." is an empty line.
    let more = lines.take_while(|line| line.starts_with(' '));
    let mut text = String::new();
    for line in more {
        match line.trim() {
            "." => text.push('\n'),
            line if line.starts_with(['*', '-']) => {
                text.push('\n');
                text.push_str(line);
            }
            line => {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push(' ');
                }
                text.push_str(line);
            }
        }
    }
    let text = match text.trim().is_empty() {
        true => about.clone(),
        false => text.trim().to_string(),
    };
    Some(Page {
        kind: Kind::Package,
        title: name.to_string(),
        about,
        parts: vec![Part {
            title: String::new(),
            text,
        }],
    })
}

/// Turns a file from `/usr/share/doc` into a page, in parts along its own
/// headings.
///
/// `package` and `name` (of the file) make the title. A heading starts with "#"
/// or has a line of signs under it.
pub fn notes(package: &str, name: &str, text: &str) -> Page {
    let lines: Vec<&str> = text.lines().collect();
    let is_a_line = |line: &str| {
        let line = line.trim();
        line.len() > 2
            && line
                .chars()
                .all(|c| c == '=' || c == '-' || c == '~' || c == '*')
    };
    let mut parts = Vec::new();
    let mut now = Part::default();
    for (at, line) in lines.iter().enumerate() {
        let hashed = line.starts_with('#') && line.trim_start_matches('#').starts_with(' ');
        let under =
            !line.trim().is_empty() && lines.get(at + 1).is_some_and(|next| is_a_line(next));
        if hashed || under {
            let title = line.trim_matches(|c: char| c == '#' || c.is_whitespace());
            let done = std::mem::replace(
                &mut now,
                Part {
                    title: title.to_string(),
                    text: String::new(),
                },
            );
            parts.push(done);
        } else if !is_a_line(line) {
            let line = one_line(line);
            if !line.is_empty() {
                now.text.push_str(&line);
                now.text.push('\n');
            }
        }
    }
    parts.push(now);
    for part in &mut parts {
        part.text.truncate(part.text.trim_end().len());
    }
    parts.retain(|part| !part.text.is_empty());
    let name = name.trim_end_matches(".gz").trim_end_matches(".md");
    Page {
        kind: Kind::Notes,
        title: [package, name].join(", "),
        about: String::new(),
        parts,
    }
}

/// Turns a schema file into a page: each setting with what it does.
///
/// Settings without a description are left out. Returns `None` if nothing is
/// left.
pub fn settings(text: &str) -> Option<Page> {
    // Returns the text between two signs. A schema is XML, but always in the
    // same shape, so this is enough to read it.
    let between = |text: &str, from: &str, to: &str| -> Option<String> {
        let (_, rest) = text.split_once(from)?;
        Some(super::page::plain(rest.split_once(to)?.0))
    };
    let mut parts = Vec::new();
    let mut title = String::new();
    for schema in text.split("<schema ").skip(1) {
        let id = between(schema, "id=\"", "\"")?;
        if title.is_empty() {
            title = id.clone();
        }
        for key in schema.split("<key ").skip(1) {
            let key = key.split("</key>").next().unwrap_or_default();
            let Some(name) = between(key, "name=\"", "\"") else {
                continue;
            };
            let short = between(key, "<summary>", "</summary>").unwrap_or_default();
            let long = between(key, "<description>", "</description>").unwrap_or_default();
            let default = between(key, "<default>", "</default>").unwrap_or_default();
            if short.is_empty() && long.is_empty() {
                continue;
            }
            parts.push(Part {
                title: [id.as_str(), &name].join(" "),
                text: t!(
                    "in_manuals.a_setting",
                    short = one_line(&short).trim_end_matches('.'),
                    long = one_line(&long),
                    default = one_line(&default)
                ),
            });
        }
    }
    (!parts.is_empty()).then(|| Page {
        kind: Kind::Setting,
        title,
        about: String::new(),
        parts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "Package: kettle\nStatus: install ok installed\nSection: utils\n\
        Version: 1.2\nDescription: boils water\n Boils it and\n keeps it warm.\n .\n It can:\n  \
        * whistle\nHomepage: x\n\nPackage: libkettle1\nStatus: install ok installed\n\
        Section: libs\nVersion: 1.2\nDescription: the same as a library\n\n\
        Package: pot\nStatus: deinstall ok config-files\nSection: utils\nVersion: 3\n\
        Description: warms soup\n";

    /// Only a package that is installed and asked for is listed, and its
    /// description reads like text.
    #[test]
    fn a_package_says_what_it_is() {
        let all: Vec<&str> = packages(STATUS).into_iter().map(|(name, _)| name).collect();
        assert_eq!(all, ["kettle"]);
        let page = package(STATUS, "kettle").unwrap();
        assert_eq!(page.about, "boils water");
        assert_eq!(
            page.parts[0].text,
            "Boils it and keeps it warm.\nIt can:\n* whistle"
        );
    }

    /// Both kinds of headings begin a new part.
    #[test]
    fn notes_fall_apart_at_their_headings() {
        let text = "The kettle\n==========\nIt boils.\n\n## Care\nWipe it.\n";
        let page = notes("kettle", "README.md.gz", text);
        assert_eq!(page.title, "kettle, README");
        let parts: Vec<(&str, &str)> = page
            .parts
            .iter()
            .map(|p| (p.title.as_str(), p.text.as_str()))
            .collect();
        assert_eq!(parts, [("The kettle", "It boils."), ("Care", "Wipe it.")]);
    }

    /// A setting has its name, its description and what it is from the start.
    #[test]
    fn a_setting_says_what_it_does() {
        let text = "<schemalist><schema id=\"org.kettle\" path=\"/x/\"><key name=\"warm\" type=\"b\">\
             <default>true</default><summary>Keep warm</summary>\
             <description>Whether it stays &quot;on&quot;.</description></key></schema></schemalist>";
        let page = settings(text).unwrap();
        assert_eq!(page.parts[0].title, "org.kettle warm");
        assert_eq!(
            page.parts[0].text,
            "Keep warm. Whether it stays \"on\".\nFrom the start it is: true"
        );
    }
}

// END OF FILE
