// ============================================================================
// File: talkos-core/src/core/assistant/aloud.rs
// Module: Read Aloud (words for the voice)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns a sentence from the way it is written into the way it is said. On the
// screen a path is exact, and read out sign by sign it is noise. So
// "Moved ~/Desktop/plan.txt to ~/plan.txt." becomes "Moved plan from your
// desktop to your home folder."
//
//   - How it fits in: speech.rs sends each answer through aloud() before the
//     voice gets it. The text on the screen does not change.
//   - What it covers: paths, web addresses, commands, sizes, versions and
//     key names.
//   - Limit: a path with spaces in it is found by looking at the disk, or by
//     its shape when it is gone. See paths_whole().
// ============================================================================

use crate::core::paths;
use crate::t;

/// The places everybody has a name for, below the home folder.
const PLACES: &[(&str, &str)] = &[
    ("Desktop", "aloud.desktop"),
    ("Documents", "aloud.documents"),
    ("Downloads", "aloud.downloads"),
    ("Pictures", "aloud.pictures"),
    ("Music", "aloud.music"),
    ("Videos", "aloud.videos"),
];

// ============================================================================
// Internal Helpers: Paths
// ============================================================================

/// Returns what people call one of the PLACES, in the language that is set, or
/// None for any other folder name.
fn place_called(name: &str) -> Option<&'static str> {
    // t! needs the key as a fixed text, so each one is written out here.
    Some(match PLACES.iter().find(|(own, _)| *own == name)?.1 {
        "aloud.desktop" => t!("aloud.desktop"),
        "aloud.documents" => t!("aloud.documents"),
        "aloud.downloads" => t!("aloud.downloads"),
        "aloud.pictures" => t!("aloud.pictures"),
        "aloud.music" => t!("aloud.music"),
        _ => t!("aloud.videos"),
    })
}

/// A name as people say it: without its ending, and with spaces.
///
/// An ending counts as one when it has 1 to 5 letters or digits and at least
/// one letter, so "2.5" keeps its number.
fn name(own: &str) -> String {
    let own = own.trim_start_matches('.');
    let bare = match own.rsplit_once('.') {
        Some((stem, end))
            if !stem.is_empty()
                && (1..=5).contains(&end.len())
                && end.chars().all(char::is_alphanumeric)
                && end.chars().any(char::is_alphabetic) =>
        {
            stem
        }
        _ => own,
    };
    bare.replace(['_', '-'], " ")
        .replace('.', " ")
        .trim()
        .to_string()
}

/// A path in two parts, ready to be put into a sentence.
struct Spot {
    /// None for a place that has a name of its own.
    what: Option<String>,
    /// What people call the folder that it is in, or the place itself.
    place: String,
}

/// Splits a path into its name and the place where it lies.
///
/// `path` may begin with "~" or be a full one. Only the last folder is named,
/// because a voice that reads all of them helps nobody.
fn spot(path: &str) -> Spot {
    let path = path.trim_end_matches('/');
    let home = paths::home_dir().to_string_lossy().into_owned();
    let below = match path
        .strip_prefix("~")
        .or_else(|| path.strip_prefix(home.as_str()))
    {
        // "/home/sam2" begins like "/home/sam" too. Only a slash, or the end,
        // makes it a path below the home folder.
        Some(rest) if rest.is_empty() || rest.starts_with('/') => Some(rest),
        _ => None,
    };
    let own = |place: &str| Spot {
        what: None,
        place: place.to_string(),
    };
    if path.is_empty() {
        return own(t!("aloud.the_top"));
    }
    let parts: Vec<&str> = below
        .unwrap_or(path)
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let Some((last, folders)) = parts.split_last() else {
        return own(t!("aloud.home"));
    };
    let place = match (below.is_some(), folders) {
        (true, []) => match place_called(last) {
            Some(place) => return own(place),
            None => t!("aloud.home").to_string(),
        },
        (true, [one]) if place_called(one).is_some() => {
            place_called(one).unwrap_or_default().to_string()
        }
        (false, []) => t!("aloud.the_top").to_string(),
        (_, [.., folder]) => t!("aloud.the_folder", name = name(folder)),
    };
    Spot {
        what: Some(name(last)),
        place,
    }
}

/// "on your desktop", "in your home folder".
fn at(place: &str) -> String {
    match place == t!("aloud.desktop") {
        true => t!("aloud.on", place = place),
        false => t!("aloud.in", place = place),
    }
}

/// Returns one path in words: "plan on your desktop", or just the place.
fn whole(path: &str) -> String {
    let spot = spot(path);
    match spot.what {
        Some(what) => format!("{what} {}", at(&spot.place)),
        None => spot.place,
    }
}

/// "~/Desktop/a.txt to ~/a.txt": from where to where, the name only once.
fn from_and_to(from: &str, to: &str) -> String {
    let (a, b) = (spot(from), spot(to));
    let Some(what) = a.what else {
        return t!("aloud.to", from = a.place, to = whole(to));
    };
    match b.what {
        // Another name in the same place, or both are new.
        Some(other) if other != what && a.place == b.place => {
            t!("aloud.to", from = what, to = other)
        }
        // A folder that it goes into.
        Some(other) if other != what => t!(
            "aloud.from_to",
            what = what,
            from = a.place,
            to = format!("{other} {}", at(&b.place))
        ),
        _ => t!("aloud.from_to", what = what, from = a.place, to = b.place),
    }
}

/// A word without the signs around it, and those before and after.
fn bare(word: &str) -> (&str, &str, &str) {
    let front = word.len() - word.trim_start_matches(['"', '\'', '(', '[', '`']).len();
    let rest = &word[front..];
    let inner = rest.trim_end_matches(['"', '\'', ')', ']', '`', ',', ';', ':', '!', '?']);
    let inner = match inner.strip_suffix('.') {
        Some(short) if !short.is_empty() && !short.ends_with('.') => short,
        _ => inner,
    };
    (&word[..front], inner, &rest[inner.len()..])
}

/// Whether a word is a path from the home folder or from the top of the disk.
fn is_path(word: &str) -> bool {
    word == "~"
        || word.starts_with("~/")
        || word.len() > 1 && word.starts_with('/') && !word.starts_with("//")
}

/// Whether a word is a web address.
fn is_address(word: &str) -> bool {
    word.contains("://") || word.starts_with("www.")
}

// ============================================================================
// Internal Helpers: Commands and Words
// ============================================================================

/// Whether what stands in quotes or marks is Bash.
fn is_bash(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    let signs = text.contains(['|', '$', '>', '<', '&', ';', '{', '*']);
    let options = words.iter().skip(1).any(|w| {
        w.starts_with('-') && w.len() > 1 && !w[1..].starts_with(|c: char| c.is_ascii_digit())
    });
    let program = words.first().is_some_and(|w| {
        [
            "sudo",
            "cd",
            "ls",
            "rm",
            "cp",
            "mv",
            "cat",
            "chmod",
            "chown",
            "apt",
            "apt-get",
            "mkdir",
            "systemctl",
            "journalctl",
            "git",
            "gio",
            "gsettings",
            "touch",
        ]
        .contains(w)
    });
    signs || options || program && words.len() > 1
}

/// Bash in marks or quotes becomes "the command on your screen".
fn without_bash(text: &str) -> String {
    let mut said = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['`', '"']) {
        let sign = &rest[at..=at];
        let after = &rest[at + 1..];
        let Some(end) = after.find(sign) else { break };
        let inside = &after[..end];
        said.push_str(&rest[..at]);
        match is_bash(inside) {
            true => said.push_str(t!("aloud.the_command")),
            false => said.push_str(&format!("\"{inside}\"")),
        }
        rest = &after[end + 1..];
    }
    said.push_str(rest);
    said
}

/// Returns the full word for a short unit such as "MB", or None.
fn unit(word: &str) -> Option<&'static str> {
    Some(match word {
        "KB" | "kB" | "KiB" => t!("aloud.kilobytes"),
        "MB" | "MiB" => t!("aloud.megabytes"),
        "GB" | "GiB" => t!("aloud.gigabytes"),
        "TB" | "TiB" => t!("aloud.terabytes"),
        "MHz" => t!("aloud.megahertz"),
        "GHz" => t!("aloud.gigahertz"),
        _ => return None,
    })
}

/// One word that is no path.
///
/// Returns it the way it is said. A word that needs no change comes back as it
/// is.
fn word_aloud(word: &str) -> String {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if is_address(word) {
        let host = word.split("://").last().unwrap_or(word);
        let host = host.split(['/', '?', '#']).next().unwrap_or(host);
        return host
            .trim_start_matches("www.")
            .replace('.', t!("aloud.dot"));
    }
    if let Some(unit) = unit(word) {
        return unit.to_string();
    }
    if word.contains('%') && digits(word.trim_end_matches('%')) {
        return word.to_string();
    }
    // "1280x800"
    if let Some((a, b)) = word.split_once('x').filter(|(a, b)| digits(a) && digits(b)) {
        return t!("aloud.by", a = a, b = b);
    }
    let dots = word.matches('.').count();
    // "0.5.7", but not 2.5, which every voice can say.
    if dots > 1 && word.split('.').all(digits) {
        return word.replace('.', t!("aloud.point"));
    }
    if word.contains('.') && word.split('.').all(|part| !part.is_empty()) {
        let end = word.rsplit('.').next().unwrap_or_default();
        if ["org", "com", "net", "io", "dev", "gov", "edu"].contains(&end) {
            return word.replace('.', t!("aloud.dot"));
        }
        if !word.split('.').all(digits) && (1..=5).contains(&end.len()) && !word.contains(':') {
            return name(word);
        }
    }
    // "Ctrl+Alt+M"
    if word.len() > 2 && word.contains('+') && word.starts_with(|c: char| c.is_ascii_uppercase()) {
        return word.replace('+', " ").replace("Ctrl", "Control");
    }
    word.to_string()
}

// ============================================================================
// Public API
// ============================================================================

/// Any answer, ready to be spoken.
///
/// `text` is an answer as it stands on the screen. Commands go first, then each
/// line word by word, and at the end the signs that nobody says.
pub(super) fn aloud(text: &str) -> String {
    let text = without_bash(text).replace(['*', '#', '`'], "");
    let text = text
        .replace(['\u{2192}'], " to ")
        .replace("->", " to ")
        .replace("and/or", "and or");
    let mut lines = Vec::new();
    for line in text.lines() {
        let words = paths_whole(line);
        let mut said: Vec<String> = Vec::new();
        let mut i = 0;
        while i < words.len() {
            let (front, inner, end) = bare(&words[i]);
            if is_path(inner) {
                // "a to b" with two paths is said as one move, so the word
                // after next is looked at too.
                let next = (words.get(i + 1).map(String::as_str) == Some("to"))
                    .then(|| words.get(i + 2))
                    .flatten()
                    .map(|w| bare(w))
                    .filter(|(_, to, _)| is_path(to) && end.is_empty());
                match next {
                    Some((_, to, last)) => {
                        said.push(format!("{}{last}", from_and_to(inner, to)));
                        i += 3;
                    }
                    None => {
                        said.push(format!("{front}{}{end}", whole(inner)));
                        i += 1;
                    }
                }
                continue;
            }
            said.push(format!("{front}{}{end}", word_aloud(inner)));
            i += 1;
        }
        lines.push(said.join(" "));
    }
    // What is left of signs that nobody says.
    let said: String = lines
        .join("\n")
        .replace("\u{b0}F", t!("aloud.degrees"))
        .replace("\u{b0}C", t!("aloud.degrees"))
        .chars()
        .map(|c| match c {
            '/' | '\\' | '|' | '~' | '<' | '>' | '{' | '}' | '=' | '_' => ' ',
            c => c,
        })
        .filter(|c| !"*`#^\"".contains(*c))
        .collect();
    let mut plain = String::with_capacity(said.len());
    for c in said.chars() {
        if c == ' ' && plain.ends_with(' ') {
            continue;
        }
        plain.push(c);
    }
    plain
        .replace(" .", ".")
        .replace(" ,", ",")
        .trim()
        .to_string()
}

// ============================================================================
// Internal Helpers: Finding Paths
// ============================================================================

/// The words of a line, with a path that has spaces in it as one. What is
/// really there says where it ends.
///
/// Up to 8 words are tried together. The longest that exists, or that looks
/// like one name, wins.
fn paths_whole(line: &str) -> Vec<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let mut all = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut took = 1;
        if is_path(bare(words[i]).1) {
            for n in 2..=8.min(words.len() - i) {
                let together = words[i..i + n].join(" ");
                let path = bare(&together).1;
                let ends = path.rsplit('/').next().unwrap_or_default();
                let there = paths::expand_home(path).exists();
                // Gone from there, but plainly one name: "Low Tide.mp3".
                let one_name = ends.contains('.')
                    && !words[i..i + n - 1]
                        .iter()
                        .any(|w| bare(w).1.contains('.') || !bare(w).2.is_empty())
                    && !words[i + 1..i + n].contains(&"to");
                if there || one_name {
                    took = n;
                }
            }
        }
        all.push(words[i..i + took].join(" "));
        i += took;
    }
    all
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks whole sentences, as written and as said.
    #[test]
    fn said_as_a_person_would() {
        for (written, said) in [
            (
                "Moved ~/Desktop/plan.txt to ~/plan.txt.",
                "Moved plan from your desktop to your home folder.",
            ),
            (
                "Moved ~/plan.txt to ~/Documents/Taxes.",
                "Moved plan from your home folder to Taxes in your documents.",
            ),
            (
                "Renamed ~/Documents/a_b.txt to ~/Documents/final.txt.",
                "Renamed a b to final.",
            ),
            ("Made ~/Desktop/notes.txt.", "Made notes on your desktop."),
            (
                "~/Music/Pale Kites/Low Tide.mp3 is playing.",
                "Low Tide in the folder Pale Kites is playing.",
            ),
            ("It's in ~/Downloads.", "It's in your downloads."),
            ("0.5.6 is in now.", "0 point 5 point 6 is in now."),
            ("That's 1.3 GB.", "That's 1.3 gigabytes."),
            (
                "Run `sudo apt-get install -y vlc` for that.",
                "Run the command on your screen for that.",
            ),
            (
                "More is at https://example.org/a/b?c=1.",
                "More is at example dot org.",
            ),
            ("Press Ctrl+Alt+M.", "Press Control Alt M."),
            (
                "The screen is 1280x800 now.",
                "The screen is 1280 by 800 now.",
            ),
            (
                "It's 7:55 AM, and 3 of 4 are done.",
                "It's 7:55 AM, and 3 of 4 are done.",
            ),
            (
                "/etc/hosts was changed.",
                "hosts in the folder etc was changed.",
            ),
        ] {
            assert_eq!(aloud(written), said, "{written}");
        }
    }

    /// Every sentence of his with something in each place: no sign in it that
    /// a voice would spell out.
    #[test]
    fn no_sentence_of_his_is_read_sign_by_sign() {
        let samples = [
            "~/Desktop/plan_b.txt",
            "/home/sam/My Files/a.tar.gz",
            "sudo rm -rf \"$HOME/x\"",
            "0.5.7",
            "https://example.org/x_y",
            "1.3 GB",
            "14",
        ];
        let mut bad = Vec::new();
        for text in crate::core::lang::every_sentence() {
            for sample in samples {
                let mut filled = String::new();
                let mut rest = text.as_str();
                while let Some((before, after)) = rest.split_once('{') {
                    filled.push_str(before);
                    filled.push_str(sample);
                    rest = after.split_once('}').map_or("", |(_, rest)| rest);
                }
                filled.push_str(rest);
                let said = aloud(&filled);
                if said.contains(['~', '/', '\\', '|', '<', '>', '{', '}', '`', '_', '=']) {
                    bad.push(format!("{filled} -> {said}"));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "{} {:#?}",
            bad.len(),
            &bad[..bad.len().min(20)]
        );
    }
}

// END OF FILE
