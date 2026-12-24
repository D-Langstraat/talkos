//! "Home", "downloads", "trash": only a name, like in a search box, and it
//! opens. And a browser in a private window, which must never turn into a
//! normal one.

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::detached;
use crate::core::exec::plan::quote;
use crate::core::text::is_typo_of;

/// "Repairs for me so I can sort my bills" is called Repairs. People go on
/// talking after a name, and a name ends where that starts.
pub(super) fn only_the_name(said: &str) -> String {
    const ENDS: &[&str] = &[
        "so", "because", "since", "cause", "cos", "please", "yeah", "um", "uh", "okay", "ok",
        "thanks", "which", "where", "whenever", "as",
    ];
    const GOES_ON: &[&str] = &[
        "then", "open", "put", "save", "show", "make", "also", "move", "i", "it", "tell", "let",
        "please", "place", "add",
    ];
    let quoted = said.trim_start().starts_with(['"', '\u{201c}']);
    let words: Vec<&str> = said.split_whitespace().collect();
    let plain = |i: usize| -> String {
        let word: Option<&&str> = words.get(i);
        word.map_or(String::new(), |w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
    };
    let end = (0..words.len()).find_map(|i| {
        let (word, next) = (plain(i), plain(i + 1));
        let stops = i > 0
            && (ENDS.contains(&word.as_str())
                || word == "for" && ["me", "us", "it"].contains(&next.as_str())
                || word == "you" && next == "know"
                || word == "and" && GOES_ON.contains(&next.as_str()));
        if stops {
            return Some(i);
        }
        words[i].ends_with([',', ';']).then_some(i + 1)
    });
    match end.filter(|_| !quoted) {
        Some(end) => words[..end]
            .join(" ")
            .trim_end_matches([',', ';'])
            .to_string(),
        None => said.trim().to_string(),
    }
}

/// What people call the usual folders.
const FOLDERS: &[(&str, &str)] = &[
    ("home", "home"),
    ("home folder", "home"),
    ("home directory", "home"),
    ("~", "home"),
    ("downloads", "downloads"),
    ("download", "downloads"),
    ("dl", "downloads"),
    ("documents", "documents"),
    ("document", "documents"),
    ("docs", "documents"),
    ("desktop", "desktop"),
    ("pictures", "pictures"),
    ("picture", "pictures"),
    ("photos", "pictures"),
    ("images", "pictures"),
    ("pics", "pictures"),
    ("music", "music"),
    ("songs", "music"),
    ("videos", "videos"),
    ("movies", "videos"),
    ("trash", "trash"),
    ("trash can", "trash"),
    ("trash bin", "trash"),
    ("recycle bin", "trash"),
    ("wastebasket", "trash"),
    ("rubbish", "trash"),
];

/// The usual folder that a name alone means.
pub(super) fn folder_named(text: &str) -> Option<&'static str> {
    let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let low = low.trim_end_matches(" please");
    let name = ["go to ", "the ", "my "]
        .iter()
        .fold(low, |said, start| said.strip_prefix(start).unwrap_or(said));
    let name = name.strip_suffix(" folder").unwrap_or(name);
    let exact = FOLDERS.iter().find(|(said, _)| *said == name);
    let near = || {
        // Four letters say little, so there only two that changed places.
        let swapped = |said: &str| {
            let sorted = |s: &str| {
                let mut letters: Vec<char> = s.chars().collect();
                letters.sort_unstable();
                letters
            };
            said.len() == name.len() && sorted(said) == sorted(name) && said[..1] == name[..1]
        };
        FOLDERS.iter().find(|(said, _)| {
            name.is_ascii()
                && !name.is_empty()
                && if said.len() < 6 {
                    said.len() > 3 && swapped(said)
                } else {
                    is_typo_of(name, said)
                }
        })
    };
    exact.or_else(near).map(|(_, folder)| *folder)
}

/// The browser that a private window is asked for in; empty is the usual one.
pub(super) fn private_window(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |word: &str| words.contains(&word);
    let private = has("incognito")
        || has("inprivate")
        || has("private")
            && [
                "window", "mode", "browsing", "tab", "browser", "firefox", "chrome", "chromium",
                "edge", "brave",
            ]
            .iter()
            .any(|w| has(w));
    let asks = [
        "what", "how", "why", "is", "does", "explain", "when", "can't",
    ]
    .iter()
    .any(|w| words.first() == Some(w));
    if !private || asks || words.len() > 12 {
        return None;
    }
    const AROUND: &[&str] = &[
        "open",
        "start",
        "launch",
        "run",
        "go",
        "give",
        "me",
        "make",
        "use",
        "i",
        "want",
        "need",
        "to",
        "a",
        "an",
        "the",
        "my",
        "new",
        "in",
        "into",
        "with",
        "as",
        "please",
        "can",
        "could",
        "you",
        "incognito",
        "inprivate",
        "private",
        "window",
        "mode",
        "browsing",
        "tab",
        "browser",
        "web",
        "internet",
        "up",
        "browse",
        "privately",
        "session",
    ];
    let left: Vec<&str> = words
        .iter()
        .filter(|w| !AROUND.contains(w))
        .copied()
        .collect();
    (left.len() <= 3).then(|| left.join(" "))
}

/// How each browser is asked for one, by the program it runs.
fn private_option(app: &App) -> Option<&'static str> {
    let is = |name: &str| app.program.contains(name) || app.id.contains(name);
    Some(if is("edge") {
        "--inprivate"
    } else if is("firefox") || is("librewolf") || is("waterfox") {
        "--private-window"
    } else if is("chrom") || is("brave") || is("vivaldi") {
        "--incognito"
    } else if is("opera") {
        "--private"
    } else if is("epiphany") {
        "--incognito-mode"
    } else {
        return None;
    })
}

impl Assistant {
    pub(super) fn open_private(&mut self, browser: &str) -> Reply {
        let installed = (self.parts.apps)();
        let is_browser = |app: &App| app.categories.iter().any(|c| c == "WebBrowser");
        let app = if browser.is_empty() {
            let usual = self.look_up("xdg-settings get default-web-browser").stdout;
            let id = usual.trim().trim_end_matches(".desktop").to_string();
            installed
                .iter()
                .find(|a| a.id == id)
                .or_else(|| installed.iter().find(|a| is_browser(a)))
                .cloned()
        } else {
            match apps::find(&installed, browser) {
                Found::One(app) => Some(app),
                _ => None,
            }
        };
        let Some(app) = app else {
            return Reply::sorry(if browser.is_empty() {
                "There's no browser here yet, so I opened nothing.".to_string()
            } else {
                format!("I can't find {browser} here, so I opened nothing.")
            });
        };
        let program = apps::program_of(&app.file)
            .or_else(|| (!app.program.is_empty()).then(|| app.program.clone()));
        let command = private_option(&app).zip(program);
        let Some((option, program)) = command else {
            return Reply::sorry(format!(
                "I don't know how to get a private window in {}, so I opened nothing.",
                app.name
            ));
        };
        let program = quote(&program);
        self.launch(
            &format!("a private window in {}", app.name),
            &format!(
                "command -v {program} >/dev/null && {}",
                detached(&format!("{program} {option}"))
            ),
        )
    }

    pub(super) fn open_named_folder(&mut self, folder: &str) -> Option<Reply> {
        if folder == "trash" {
            return Some(self.launch_target("the trash", "trash:///"));
        }
        let path = self.known_folder(folder)?;
        Some(self.launch_target(&format!("your {folder} folder"), &path.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_alone_is_a_folder() {
        for (said, folder) in [
            ("home", Some("home")),
            ("Home", Some("home")),
            ("hoem", Some("home")),
            ("my home folder", Some("home")),
            ("downloads", Some("downloads")),
            ("downlods", Some("downloads")),
            ("dowloads", Some("downloads")),
            ("docs", Some("documents")),
            ("pictures", Some("pictures")),
            ("Trash.", Some("trash")),
            ("thanks", None),
            ("hello", None),
            ("yes", None),
            ("some", None),
            ("come", None),
            ("dome", None),
            ("home is where the heart is", None),
            ("", None),
        ] {
            assert_eq!(folder_named(said), folder, "{said}");
        }
    }

    #[test]
    fn private_windows_are_understood() {
        for (said, browser) in [
            ("open firefox in incognito mode", Some("firefox")),
            ("firefox incognito", Some("firefox")),
            ("open a private window", Some("")),
            ("open chrome in private mode", Some("chrome")),
            (
                "can you open a new incognito tab in chromium",
                Some("chromium"),
            ),
            ("i want to browse privately in a private window", Some("")),
            ("what is incognito mode", None),
            ("open my private folder", None),
        ] {
            assert_eq!(private_window(said).as_deref(), browser, "{said}");
        }
    }
}
