//! Installed applications, and working out which one someone means.
//!
//! Only applications that are actually installed can be started. A name that
//! matches nothing is reported back; it is never handed to a shell.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::handed_over;
use crate::core::exec::plan::quote;
use crate::core::paths;
use crate::core::text::{edit_distance, is_jumble_of, is_typo_of};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct App {
    /// The desktop file's name without its extension.
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    /// The program it runs, without its folder or arguments.
    pub program: String,
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    One(App),
    /// Equally good matches; the user has to say which.
    Several(Vec<App>),
    Nothing,
}

/// Everyday words for a kind of application, as (words, category). A kind that
/// has no category of its own is looked up in [`USUAL`].
const KINDS: &[(&str, &str)] = &[
    ("browser", "WebBrowser"),
    ("web browser", "WebBrowser"),
    ("internet", "WebBrowser"),
    ("the internet", "WebBrowser"),
    ("terminal", "TerminalEmulator"),
    ("term", "TerminalEmulator"),
    ("console", "TerminalEmulator"),
    ("command line", "TerminalEmulator"),
    ("command prompt", "TerminalEmulator"),
    ("cmd", "TerminalEmulator"),
    ("powershell", "TerminalEmulator"),
    ("shell", "TerminalEmulator"),
    ("settings", "Settings"),
    ("system settings", "Settings"),
    ("control panel", "Settings"),
    ("preferences", "Settings"),
    ("system monitor", "Monitor"),
    ("task manager", "Monitor"),
    ("activity monitor", "Monitor"),
    ("resource monitor", "Monitor"),
    ("taskmgr", "Monitor"),
    ("disks", "Disks"),
    ("disk manager", "Disks"),
    ("disk management", "Disks"),
    ("disk utility", "Disks"),
    ("log viewer", "Logs"),
    ("event viewer", "Logs"),
    ("editor", "TextEditor"),
    ("text editor", "TextEditor"),
    ("notepad", "TextEditor"),
    ("gedit", "TextEditor"),
    ("files", "FileManager"),
    ("file manager", "FileManager"),
    ("explorer", "FileManager"),
    ("file explorer", "FileManager"),
    ("finder", "FileManager"),
    ("calculator", "Calculator"),
    ("calc", "Calculator"),
    ("mail", "Email"),
    ("email", "Email"),
    ("calendar", "Calendar"),
    ("app store", "PackageManager"),
    ("app center", "PackageManager"),
    ("software center", "PackageManager"),
    ("store", "PackageManager"),
    ("software", "PackageManager"),
    ("word", "WordProcessor"),
    ("word processor", "WordProcessor"),
    ("excel", "Spreadsheet"),
    ("spreadsheet", "Spreadsheet"),
    ("powerpoint", "Presentation"),
    ("music player", "Player"),
    ("video player", "Player"),
];

/// What Ubuntu itself uses for a kind, best first. When several fit, one of
/// these is meant.
const USUAL: &[(&str, &[&str])] = &[
    (
        "TerminalEmulator",
        &["org.gnome.Ptyxis", "org.gnome.Terminal"],
    ),
    ("TextEditor", &["org.gnome.TextEditor", "org.gnome.gedit"]),
    ("FileManager", &["org.gnome.Nautilus"]),
    ("Calculator", &["org.gnome.Calculator"]),
    ("Settings", &["org.gnome.Settings", "gnome-control-center"]),
    (
        "Monitor",
        &[
            "net.nokyan.Resources",
            "org.gnome.SystemMonitor",
            "gnome-system-monitor",
        ],
    ),
    ("Disks", &["org.gnome.DiskUtility"]),
    ("Logs", &["org.gnome.Logs"]),
    (
        "PackageManager",
        &[
            "snap-store_snap-store",
            "snap-store_ubuntu-software",
            "org.gnome.Software",
        ],
    ),
];

fn usual(kind: &str) -> &'static [&'static str] {
    USUAL
        .iter()
        .find(|(name, _)| *name == kind)
        .map_or(&[], |(_, ids)| ids)
}

/// The kind of program that a word stands for, also with a slip of the
/// fingers in it: "ternamal". Returns the word spelled right, and the kind.
pub fn kind_of(said: &str) -> Option<(&'static str, &'static str)> {
    let said = clean(said);
    KINDS
        .iter()
        .find(|(words, _)| *words == said)
        .or_else(|| {
            KINDS
                .iter()
                .filter(|(words, _)| is_near(&said, words))
                .min_by_key(|(words, _)| edit_distance(&said, words))
        })
        .copied()
}

/// Stricter than a typo in a sentence, because one word alone has nothing
/// around it that shows what is meant. "Story" is not the store.
fn is_near(typed: &str, meant: &str) -> bool {
    let (long, first) = (meant.chars().count(), |text: &str| text.chars().next());
    let letters = typed.chars().all(|c| c.is_alphabetic() || c == ' ');
    if long < 5 || !letters || first(typed) != first(meant) {
        return false;
    }
    let mut left: Vec<char> = meant.chars().collect();
    let extra = typed
        .chars()
        .filter(|c| match left.iter().position(|l| l == c) {
            Some(i) => {
                left.remove(i);
                false
            }
            None => true,
        })
        .count();
    if long < 7 {
        // One letter too many, too few, or two swapped. Not another letter.
        return is_typo_of(typed, meant) && (extra == 0 || left.is_empty());
    }
    is_typo_of(typed, meant) || is_jumble_of(typed, meant)
}

/// The program that someone means who says its name and nothing else.
pub fn only_a_name(text: &str, installed: &[App]) -> Option<String> {
    let said = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    let said = said.trim_end_matches(" please").trim_end_matches(',');
    let name = ["the ", "a ", "my "]
        .iter()
        .find_map(|start| said.strip_prefix(start))
        .unwrap_or(said);
    let exactly = installed.iter().find(|app| app.name.to_lowercase() == name);
    if let Some(app) = exactly {
        return Some(app.name.clone());
    }
    if let Some((words, _)) = kind_of(name) {
        return Some(words.to_string());
    }
    installed
        .iter()
        .find(|app| is_near(name, &app.name.to_lowercase()))
        .map(|app| app.name.clone())
}

/// What Ubuntu itself would install for a kind of program.
pub fn package_for(name: &str) -> Option<&'static str> {
    let (_, kind) = kind_of(name)?;
    Some(match kind {
        "WebBrowser" => "firefox",
        "TerminalEmulator" => "gnome-terminal",
        "TextEditor" => "gnome-text-editor",
        "FileManager" => "nautilus",
        "Calculator" => "gnome-calculator",
        "Email" => "thunderbird",
        "Calendar" => "gnome-calendar",
        "WordProcessor" => "libreoffice-writer",
        "Spreadsheet" => "libreoffice-calc",
        "Presentation" => "libreoffice-impress",
        "Player" => "vlc",
        "Settings" => "gnome-control-center",
        "Monitor" => "gnome-system-monitor",
        "Disks" => "gnome-disk-utility",
        "Logs" => "gnome-logs",
        "PackageManager" => "gnome-software",
        _ => return None,
    })
}

/// Read every installed application.
pub fn installed() -> Vec<App> {
    let mut folders =
        vec![dirs::data_dir().unwrap_or_else(|| paths::home_dir().join(".local/share"))];
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let shared = if shared.is_empty() {
        "/usr/local/share:/usr/share".to_string()
    } else {
        shared
    };
    folders.extend(shared.split(':').map(PathBuf::from));
    folders.push("/var/lib/snapd/desktop".into());
    folders.push("/var/lib/flatpak/exports/share".into());
    folders.push(paths::home_dir().join(".local/share/flatpak/exports/share"));
    read_folders(folders.iter().map(|f| f.join("applications")))
}

/// Read desktop files. An earlier folder wins over a later one, which is how
/// people override a system entry.
pub fn read_folders(folders: impl Iterator<Item = PathBuf>) -> Vec<App> {
    let mut apps: BTreeMap<String, Option<App>> = BTreeMap::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.path();
            if file.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let id = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            apps.entry(id.clone()).or_insert_with(|| {
                let text = std::fs::read_to_string(&file).ok()?;
                parse(&id, &file, &text)
            });
        }
    }
    apps.into_values().flatten().collect()
}

fn parse(id: &str, file: &Path, text: &str) -> Option<App> {
    let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if let Some((key, value)) = line.split_once('=').filter(|_| in_entry) {
            fields.entry(key.trim()).or_insert(value.trim());
        }
    }
    let get = |key: &str| fields.get(key).copied().unwrap_or_default();
    let list = |key: &str| -> Vec<String> {
        get(key)
            .split(';')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    let hidden = get("NoDisplay") == "true" || get("Hidden") == "true";
    if hidden || get("Type") != "Application" || get("Name").is_empty() {
        return None;
    }
    let program = get("Exec")
        .split_whitespace()
        .find(|w| !w.contains('=') && *w != "env")
        .unwrap_or_default()
        .trim_matches('"');
    Some(App {
        id: id.to_string(),
        name: get("Name").to_string(),
        generic_name: get("GenericName").to_string(),
        keywords: list("Keywords"),
        categories: list("Categories"),
        program: program.rsplit('/').next().unwrap_or(program).to_string(),
        file: file.to_path_buf(),
    })
}

/// Work out which application `said` means.
pub fn find(apps: &[App], said: &str) -> Found {
    let said = clean(said);
    if said.is_empty() {
        return Found::Nothing;
    }
    let mut best = 0;
    let mut hits: Vec<App> = Vec::new();
    for app in apps {
        let score = score(app, &said);
        if score == 0 || score < best {
            continue;
        }
        if score > best {
            best = score;
            hits.clear();
        }
        hits.push(app.clone());
    }
    hits.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    if let Some((_, kind)) = kind_of(&said).filter(|_| hits.len() > 1) {
        let best = usual(kind)
            .iter()
            .find_map(|id| hits.iter().find(|app| app.id == *id));
        if let Some(app) = best {
            return Found::One(app.clone());
        }
    }
    // The same application can be installed twice, as a package and a snap.
    hits.dedup_by(|a, b| a.name == b.name);
    match hits.len() {
        0 => Found::Nothing,
        1 => Found::One(hits.remove(0)),
        _ => Found::Several(hits),
    }
}

fn clean(said: &str) -> String {
    let said = said.trim().to_lowercase();
    let mut said = said.as_str();
    for start in ["the ", "my ", "a ", "an "] {
        said = said.strip_prefix(start).unwrap_or(said);
    }
    for end in [" app", " application", " program"] {
        said = said.strip_suffix(end).unwrap_or(said);
    }
    said.trim().to_string()
}

fn score(app: &App, said: &str) -> u8 {
    let name = app.name.to_lowercase();
    let generic = app.generic_name.to_lowercase();
    let short_id = app.id.rsplit('.').next().unwrap_or_default().to_lowercase();
    if name == said || short_id == said || app.program.to_lowercase() == said {
        return 100;
    }
    if generic == said {
        return 90;
    }
    let kind = KINDS.iter().find(|(words, _)| *words == said);
    if kind.is_some_and(|(_, kind)| {
        app.categories.iter().any(|c| c == kind) || usual(kind).contains(&app.id.as_str())
    }) {
        return 80;
    }
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let name_words = words(&name);
    let said_words = words(said);
    if said_words.iter().all(|w| name_words.contains(w)) {
        return 70;
    }
    if said.chars().count() >= 3 && name.starts_with(said) {
        return 60;
    }
    if app.keywords.iter().any(|k| k.to_lowercase() == said) {
        return 40;
    }
    if is_typo_of(said, &name) || is_typo_of(said, &app.program.to_lowercase()) {
        return 30;
    }
    0
}

/// The command that starts an application on its own.
pub fn launch_command(app: &App) -> String {
    handed_over(&format!(
        "gio launch {}",
        quote(&app.file.to_string_lossy())
    ))
}

/// The command that opens a file, folder or web address in its usual program.
pub fn open_command(target: &str) -> String {
    // Only Files itself knows this place.
    if target.starts_with("starred:") {
        return handed_over(&format!("nautilus --new-window {}", quote(target)));
    }
    handed_over(&format!("gio open {}", quote(target)))
}

/// The application's own command, as its desktop file has it, for a file or
/// address when there is one. `None` for what has to run inside a terminal.
pub fn own_command(app: &App, target: Option<&str>) -> Option<String> {
    let text = std::fs::read_to_string(&app.file).ok()?;
    own_command_in(&text, &app.name, target.map(quote), false)
}

/// The same for many files at once. `None` when it takes only one.
pub fn own_command_for(app: &App, targets: &[String]) -> Option<String> {
    let text = std::fs::read_to_string(&app.file).ok()?;
    let all: Vec<String> = targets.iter().map(|t| quote(t)).collect();
    own_command_in(&text, &app.name, Some(all.join(" ")), true)
}

/// The app's own command with an option before what it opens.
pub fn command_with(app: &App, option: &str, target: Option<&str>) -> String {
    let target = target.map(quote);
    let own = std::fs::read_to_string(&app.file).ok().and_then(|text| {
        let whole = [Some(option.to_string()), target.clone()];
        let whole: Vec<String> = whole.into_iter().flatten().collect();
        // Flatpak marks where files begin, and an option isn't one.
        if text.contains("@@") {
            let command = own_command_in(&text, &app.name, target.clone(), false)?;
            return Some(command.replacen("@@", &format!("{option} @@"), 1));
        }
        own_command_in(&text, &app.name, Some(whole.join(" ")), false)
    });
    let own = own.map(|command| match command.matches(option).count() {
        // It opens a new window by itself.
        2 => command.replacen(&format!("{option} "), "", 1),
        _ => command,
    });
    own.unwrap_or_else(|| {
        let program = program_of(&app.file).unwrap_or_else(|| app.program.clone());
        let target = target.map_or(String::new(), |t| format!(" {t}"));
        format!("{} {option}{target}", quote(&program))
    })
}

fn own_command_in(text: &str, name: &str, target: Option<String>, many: bool) -> Option<String> {
    // Only the application itself, not the actions under it.
    let mut own = text
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['));
    let mut exec = None;
    if own.any(|line| {
        if let Some(command) = line.strip_prefix("Exec=") {
            exec.get_or_insert(command);
        }
        line == "Terminal=true" || line.starts_with("Path=/")
    }) {
        return None;
    }
    let exec = exec?.replace("\\\\", "\\");
    let mut out = String::new();
    let mut used = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'u' | 'f' if many => return None,
            'u' | 'U' | 'f' | 'F' => {
                used = true;
                out.push_str(target.as_deref().unwrap_or_default());
            }
            'c' => out.push_str(&quote(name)),
            '%' => out.push('%'),
            _ => {}
        }
    }
    // A program that takes no files would open without it.
    (used || target.is_none()).then(|| out.trim().to_string())
}

/// The program behind an application, with its folder when that is given.
pub fn program_of(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let exec = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("Exec="))?;
    let program = exec
        .split_whitespace()
        .find(|w| !w.contains('=') && *w != "env")?;
    Some(program.trim_matches('"').to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A desktop with the applications the tests talk about.
    pub(crate) fn sample() -> Vec<App> {
        let app = |id: &str, name: &str, generic: &str, category: &str, program: &str| App {
            id: id.into(),
            name: name.into(),
            generic_name: generic.into(),
            keywords: vec![],
            categories: vec![category.into()],
            program: program.into(),
            file: format!("/usr/share/applications/{id}.desktop").into(),
        };
        vec![
            app("firefox", "Firefox", "Web Browser", "WebBrowser", "firefox"),
            app(
                "org.gnome.Calculator",
                "Calculator",
                "",
                "Calculator",
                "gnome-calculator",
            ),
            app("org.gnome.Nautilus", "Files", "", "FileManager", "nautilus"),
            app(
                "org.gnome.TextEditor",
                "Text Editor",
                "",
                "TextEditor",
                "gnome-text-editor",
            ),
            app(
                "org.gnome.Settings",
                "Settings",
                "",
                "Settings",
                "gnome-control-center",
            ),
            app(
                "libreoffice-calc",
                "LibreOffice Calc",
                "Spreadsheet",
                "Spreadsheet",
                "libreoffice",
            ),
            app(
                "libreoffice-writer",
                "LibreOffice Writer",
                "Word Processor",
                "WordProcessor",
                "libreoffice",
            ),
            app(
                "org.gnome.Terminal",
                "Terminal",
                "",
                "TerminalEmulator",
                "gnome-terminal",
            ),
        ]
    }

    fn one(said: &str) -> String {
        match find(&sample(), said) {
            Found::One(app) => app.name,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn understands_everyday_names() {
        assert_eq!(one("firefox"), "Firefox");
        assert_eq!(one("my browser"), "Firefox");
        assert_eq!(one("the internet"), "Firefox");
        assert_eq!(one("the calculator app"), "Calculator");
        assert_eq!(one("excel"), "LibreOffice Calc");
        assert_eq!(one("word"), "LibreOffice Writer");
        assert_eq!(one("notepad"), "Text Editor");
        assert_eq!(one("file explorer"), "Files");
        assert_eq!(one("writer"), "LibreOffice Writer");
        assert_eq!(one("gnome-terminal"), "Terminal");
    }

    #[test]
    fn reads_the_command_of_a_desktop_file() {
        let editor = "[Desktop Entry]\nName=Text Editor\nExec=gnome-text-editor %U\n\
                      DBusActivatable=true\n[Desktop Action new-window]\n\
                      Exec=gnome-text-editor --new-window\n";
        let run = |text: &str, target: Option<&str>| {
            own_command_in(text, "Some App", target.map(quote), false)
        };
        assert_eq!(run(editor, None).as_deref(), Some("gnome-text-editor"));
        assert_eq!(
            run(editor, Some("/home/me/a b.txt")).as_deref(),
            Some("gnome-text-editor '/home/me/a b.txt'")
        );
        let odd = "[Desktop Entry]\nExec=env A=1 \"/opt/my app/run\" -n %c --at 5%% %i";
        assert_eq!(
            run(odd, None).as_deref(),
            Some("env A=1 \"/opt/my app/run\" -n 'Some App' --at 5%")
        );
        assert_eq!(run(odd, Some("x")), None);
        let inside = "[Desktop Entry]\nExec=htop\nTerminal=true\n";
        assert_eq!(run(inside, None), None);
    }

    #[test]
    fn forgives_typos_in_longer_names() {
        assert_eq!(one("firefxo"), "Firefox");
        assert_eq!(one("calculater"), "Calculator");
    }

    #[test]
    fn a_name_alone_means_the_program() {
        let said = |text: &str| only_a_name(text, &sample());
        assert_eq!(said("calculator").as_deref(), Some("Calculator"));
        assert_eq!(said("The browser, please").as_deref(), Some("browser"));
        assert_eq!(said("Firefox").as_deref(), Some("Firefox"));
        for slip in ["term", "ternamal", "temrinal", "terminl", "termnial"] {
            assert_eq!(
                said(slip)
                    .as_deref()
                    .map(str::to_lowercase)
                    .as_deref()
                    .map(|w| w.starts_with("term")),
                Some(true),
                "{slip}"
            );
        }
        for (slip, meant) in [
            ("calculater", "calculator"),
            ("setings", "settings"),
            ("fiels", "files"),
            ("notpad", "notepad"),
            ("broswer", "browser"),
            ("task manger", "task manager"),
            ("sytem monitor", "system monitor"),
            ("fierfox", "Firefox"),
        ] {
            assert_eq!(said(slip).as_deref(), Some(meant));
        }
        // Real words of their own.
        for word in [
            "story", "tiles", "finger", "stone", "termite", "sam", "worm", "male",
        ] {
            assert_eq!(said(word), None, "{word}");
        }
        assert_eq!(said("calculator?"), None);
        assert_eq!(said("hello"), None);
        assert_eq!(said("firefox is slow"), None);
    }

    #[test]
    fn asks_when_two_fit_and_admits_when_none_does() {
        assert!(matches!(find(&sample(), "libreoffice"), Found::Several(apps) if apps.len() == 2));
        assert_eq!(find(&sample(), "photoshop"), Found::Nothing);
        assert_eq!(find(&sample(), "firefox; rm -rf ~"), Found::Nothing);
        assert_eq!(find(&sample(), ""), Found::Nothing);
    }

    #[test]
    fn reads_desktop_files_and_respects_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let (user, system) = (dir.path().join("user"), dir.path().join("system"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        let entry = |name: &str, extra: &str| {
            format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=env A=1 /usr/bin/thing %U\n{extra}\n\
                 [Desktop Action new]\nName=New Window\n"
            )
        };
        std::fs::write(system.join("a.desktop"), entry("System A", "")).unwrap();
        std::fs::write(user.join("a.desktop"), entry("My A", "")).unwrap();
        std::fs::write(system.join("b.desktop"), entry("B", "NoDisplay=true")).unwrap();
        std::fs::write(system.join("notes.txt"), "x").unwrap();
        let apps = read_folders([user, system].into_iter());
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].name, "My A");
        assert_eq!(apps[0].program, "thing");
    }
}
