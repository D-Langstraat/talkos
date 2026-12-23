//! The pages of GNOME's Settings, for whatever TalkOS can't change by itself.
//!
//! GNOME says in a file for each page what can be found there, so nothing is
//! listed here: a page that a new Ubuntu adds is known at once.

use std::path::Path;

/// One page, like "Date & Time".
#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub name: String,
    /// What to run, like "gnome-control-center system datetime".
    pub command: String,
    words: Vec<String>,
}

/// Every page this computer has.
pub fn installed() -> Vec<Panel> {
    read(Path::new("/usr/share/applications"))
}

fn read(folder: &Path) -> Vec<Panel> {
    let mut panels: Vec<Panel> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("gnome-") && name.ends_with("-panel.desktop")
        })
        .filter_map(|entry| parse(&std::fs::read_to_string(entry.path()).ok()?))
        .collect();
    panels.sort_by(|a, b| a.name.cmp(&b.name));
    panels
}

fn parse(text: &str) -> Option<Panel> {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    let command = value("Exec")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || " -_".contains(c);
    if !command.starts_with("gnome-control-center ") || !command.chars().all(plain) {
        return None;
    }
    let name = value("Name")?.to_string();
    let words = value("Keywords")
        .unwrap_or_default()
        .split(';')
        .map(|w| w.trim().to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    Some(Panel {
        name,
        command: command.to_string(),
        words,
    })
}

/// The page that fits what someone says best. A word in its name counts more
/// than one it only mentions.
pub fn best<'p>(panels: &'p [Panel], said: &str) -> Option<&'p Panel> {
    const SMALL: &[&str] = &[
        "the", "my", "a", "to", "of", "in", "on", "for", "and", "i", "want", "change", "set",
        "settings", "setting", "make", "can", "you", "please", "it", "is", "computer", "add",
        "new", "turn", "off", "open", "how", "do", "use", "device", "system",
    ];
    let low = said.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2 && !SMALL.contains(w))
        .collect();
    let same = |a: &str, b: &str| {
        let bare = |w: &str| w.trim_end_matches('s').to_string();
        bare(a) == bare(b)
    };
    let score = |panel: &Panel| -> usize {
        let name = panel.name.to_lowercase();
        words
            .iter()
            .map(|word| {
                let named = name
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|n| same(n, word));
                let mentioned = panel.words.iter().any(|w| same(w, word));
                3 * usize::from(named) + 2 * usize::from(mentioned)
            })
            .sum()
    };
    let top = panels.iter().map(score).max().filter(|s| *s > 0)?;
    panels.iter().find(|p| score(p) == top)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(name: &str, page: &str, words: &str) -> Panel {
        parse(&format!(
            "[Desktop Entry]\nName={name}\nExec=gnome-control-center {page}\nKeywords={words}\n"
        ))
        .unwrap()
    }

    #[test]
    fn finds_the_page_from_gnomes_own_words() {
        let panels = [
            panel("Date & Time", "system datetime", "Clock;Timezone;Location;"),
            panel(
                "Printers",
                "printers",
                "Printer;Queue;Print;Paper;Ink;Toner;",
            ),
            panel(
                "Users",
                "system users",
                "Login;Name;Fingerprint;Avatar;Password;",
            ),
            panel("System", "system", "timezone;password;clock;"),
        ];
        for (said, page) in [
            ("change my timezone", "system datetime"),
            ("add a printer", "printers"),
            ("i want to change my password", "system users"),
            ("set up my fingerprint", "system users"),
        ] {
            let found = best(&panels, said).expect(said);
            assert_eq!(found.command, format!("gnome-control-center {page}"));
        }
        assert_eq!(best(&panels, "make me a sandwich"), None);
    }

    #[test]
    fn takes_no_command_that_is_not_a_settings_page() {
        assert_eq!(parse("Name=X\nExec=rm -rf /\n"), None);
        assert_eq!(parse("Name=X\nExec=gnome-control-center a; rm b\n"), None);
    }
}
