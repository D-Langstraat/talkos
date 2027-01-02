//! Which keys do what on this desktop, as it is set right now.
//!
//! Ubuntu keeps its keys in a handful of settings, each with a line that says
//! what it is for. The person's own ones stand beside them, with a command.

use super::combo::Combo;
use crate::core::exec::plan::quote;

const MEDIA: &str = "org.gnome.settings-daemon.plugins.media-keys";
/// Where the person's own keys stand.
const OWN: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
/// The one that opens TalkOS has a name of its own.
pub const OPENS_US: &str = "talkos";

/// Everything that listens to a key. Only reads.
pub const LIST: &str = r#"# what the keys do
for s in org.gnome.desktop.wm.keybindings org.gnome.shell.keybindings org.gnome.mutter.keybindings org.gnome.mutter.wayland.keybindings org.gnome.settings-daemon.plugins.media-keys org.gnome.shell.extensions.dash-to-dock org.gnome.shell.extensions.tiling-assistant; do
  gsettings list-recursively "$s" 2>/dev/null
done
m=org.gnome.settings-daemon.plugins.media-keys
for p in $(gsettings get $m custom-keybindings 2>/dev/null | grep -o "'/[^']*'" | tr -d "'"); do
  printf 'own\t%s\t%s\t%s\t%s\n' "$p" "$(gsettings get "$m.custom-keybinding:$p" binding)" "$(gsettings get "$m.custom-keybinding:$p" name)" "$(gsettings get "$m.custom-keybinding:$p" command)"
done
grep -hE '<schema |<key |<summary>' /usr/share/glib-2.0/schemas/org.gnome.desktop.wm.keybindings.gschema.xml /usr/share/glib-2.0/schemas/org.gnome.shell.gschema.xml /usr/share/glib-2.0/schemas/org.gnome.mutter*.gschema.xml /usr/share/glib-2.0/schemas/org.gnome.settings-daemon.plugins.media-keys.gschema.xml /usr/share/glib-2.0/schemas/org.gnome.shell.extensions.dash-to-dock.gschema.xml /usr/share/glib-2.0/schemas/org.gnome.shell.extensions.tiling-assistant.gschema.xml 2>/dev/null | sed 's/^/for /'"#;

/// Only their own ones, for whoever has to know at once.
pub const OWN_ONES: &str = r#"m=org.gnome.settings-daemon.plugins.media-keys
for p in $(gsettings get $m custom-keybindings 2>/dev/null | grep -o "'/[^']*'" | tr -d "'"); do
  printf 'own\t%s\t\t%s\t%s\n' "$p" "$(gsettings get "$m.custom-keybinding:$p" name)" "$(gsettings get "$m.custom-keybinding:$p" command)"
done"#;

/// One of their own keys says exactly this.
pub fn a_key_says(printed: &str, words: &str) -> bool {
    let command = format!("talkos-overlay --say {}", quote(words));
    let all = read(printed);
    all.iter()
        .any(|key| key.command.as_deref() == Some(&command))
}

/// Something that keys can be set for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// The settings it stands in, or the path of an own one.
    pub schema: String,
    pub name: String,
    /// What it does, in Ubuntu's words or the person's own.
    pub does: String,
    /// The values as they were written down.
    pub set: Vec<String>,
    /// One that the person made, with what it runs.
    pub command: Option<String>,
}

pub(crate) fn texts(value: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\'' && c != '"' {
            continue;
        }
        let mut one = String::new();
        while let Some(next) = chars.next() {
            match next {
                '\\' => one.extend(chars.next()),
                end if end == c => break,
                other => one.push(other),
            }
        }
        all.push(one);
    }
    all
}

/// "switch-applications" without a line of its own is still readable.
fn readable(name: &str) -> String {
    let plain = name.trim_end_matches("-static").replace('-', " ");
    let mut letters = plain.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// What [`LIST`] printed.
pub fn read(printed: &str) -> Vec<Key> {
    let mut all: Vec<Key> = Vec::new();
    // What each is for comes after them.
    let mut schema = String::new();
    let mut name = String::new();
    let between = |line: &str, from: &str, to: &str| {
        let (_, rest) = line.split_once(from)?;
        rest.split_once(to).map(|(found, _)| found.to_string())
    };
    for line in printed.lines() {
        if let Some(rest) = line.strip_prefix("own\t") {
            // One that is only half there still keeps its place in the list.
            let mut parts = rest.splitn(4, '\t');
            let mut next = || parts.next().unwrap_or_default();
            let (path, binding, called, command) = (next(), next(), next(), next());
            let first = |value: &str| texts(value).into_iter().next().unwrap_or_default();
            all.push(Key {
                schema: path.to_string(),
                name: String::new(),
                does: first(called),
                set: vec![first(binding)],
                command: Some(first(command)),
            });
        } else if let Some(about) = line.strip_prefix("for ") {
            if about.contains("<schema ") {
                schema = between(about, " id=\"", "\"").unwrap_or_default();
            } else if about.contains("<key ") {
                name = between(about, " name=\"", "\"").unwrap_or_default();
            }
            if let Some(what) = between(about, "<summary>", "</summary>") {
                let what = what
                    .trim_start_matches("Keybinding ")
                    .trim_start_matches("to ")
                    .replace("&amp;", "&")
                    .replace(['\u{201c}', '\u{201d}'], "\"");
                let one = all
                    .iter_mut()
                    .find(|k| k.schema == schema && k.name == name);
                if let Some(one) = one {
                    one.does = what;
                }
            }
        } else {
            let mut parts = line.splitn(3, ' ');
            let (Some(schema), Some(name), Some(value)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            // Numbers and switches stand there too.
            let is_list = value.starts_with('[') || value.starts_with("@as");
            if !schema.starts_with("org.gnome.") || !is_list || name == "custom-keybindings" {
                continue;
            }
            let set = texts(value);
            // The dock and the tiles keep other lists as well.
            if schema.contains(".extensions.") && !set.iter().all(|one| one.starts_with('<')) {
                continue;
            }
            all.push(Key {
                schema: schema.into(),
                name: name.into(),
                does: readable(name),
                set,
                command: None,
            });
        }
    }
    all
}

impl Key {
    pub fn is_on(&self, combo: &Combo) -> bool {
        self.set
            .iter()
            .any(|one| Combo::read(one).as_ref() == Some(combo))
    }

    /// The command that opens TalkOS.
    pub fn opens_us(&self) -> bool {
        self.command.is_some() && self.schema.trim_end_matches('/').ends_with(OPENS_US)
    }

    /// The words of an own key of ours, as they will be said.
    pub fn says(&self) -> Option<&str> {
        let command = self.command.as_deref()?;
        command
            .contains("talkos-overlay --say")
            .then_some(&self.does)
    }

    fn values(&self, set: &[String]) -> String {
        if self.command.is_some() {
            let one = set.first().cloned().unwrap_or_default();
            return format!(
                "gsettings set {MEDIA}.custom-keybinding:{} binding {}",
                self.schema,
                quote(&one)
            );
        }
        let all: Vec<String> = set.iter().map(|one| format!("'{one}'")).collect();
        let value = match all.is_empty() {
            true => "@as []".to_string(),
            false => format!("[{}]", all.join(", ")),
        };
        format!(
            "gsettings set {} {} {}",
            self.schema,
            self.name,
            quote(&value)
        )
    }

    /// The command that sets it back to what it is now.
    pub fn as_it_is(&self) -> String {
        self.values(&self.set)
    }

    pub fn without(&self, combo: &Combo) -> String {
        let left: Vec<String> = self
            .set
            .iter()
            .filter(|one| Combo::read(one).as_ref() != Some(combo))
            .cloned()
            .collect();
        self.values(&left)
    }

    /// One more key for it. Those it has stay.
    pub fn with(&self, combo: &Combo) -> String {
        let mut all: Vec<String> = self.set.iter().filter(|s| !s.is_empty()).cloned().collect();
        all.push(combo.accelerator());
        self.values(&all)
    }

    /// What Ubuntu ships it with.
    pub fn usual(&self) -> String {
        format!("gsettings reset {} {}", self.schema, self.name)
    }
}

/// Commands that make these keys say something to TalkOS from anywhere.
pub fn say_commands(all: &[Key], combo: &Combo, what: &str) -> (Vec<String>, Vec<String>) {
    let mut number = 1;
    let path = loop {
        let path = format!("{OWN}{OPENS_US}-{number}/");
        if !all.iter().any(|key| key.schema == path) {
            break path;
        }
        number += 1;
    };
    let one = |name: &str, value: &str| {
        format!(
            "gsettings set {MEDIA}.custom-keybinding:{path} {name} {}",
            quote(value)
        )
    };
    let mut paths: Vec<&str> = all
        .iter()
        .filter(|key| key.command.is_some())
        .map(|key| key.schema.as_str())
        .collect();
    let before = paths_command(&paths);
    paths.push(&path);
    // The key comes last, because GNOME takes it the moment it is set.
    let set = vec![
        one("name", what),
        one("command", &format!("talkos-overlay --say {}", quote(what))),
        one("binding", ""),
        paths_command(&paths),
        one("binding", &combo.accelerator()),
    ];
    let back = vec![
        one("binding", ""),
        before,
        format!("gsettings reset-recursively {MEDIA}.custom-keybinding:{path}"),
    ];
    (set, back)
}

fn paths_command(paths: &[&str]) -> String {
    let all: Vec<String> = paths.iter().map(|path| format!("'{path}'")).collect();
    let value = match all.is_empty() {
        true => "@as []".to_string(),
        false => format!("[{}]", all.join(", ")),
    };
    format!("gsettings set {MEDIA} custom-keybindings {}", quote(&value))
}

/// Takes an own key off the list, and how it comes back.
pub fn drop_commands(all: &[Key], key: &Key) -> (Vec<String>, Vec<String>) {
    let own: Vec<&str> = all
        .iter()
        .filter(|k| k.command.is_some())
        .map(|k| k.schema.as_str())
        .collect();
    let left: Vec<&str> = own.iter().copied().filter(|p| *p != key.schema).collect();
    (
        // Its settings stay, so that it can come back as it was.
        vec![key.values(&[]), paths_command(&left)],
        vec![paths_command(&own), key.as_it_is()],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINTED: &str =
        "org.gnome.desktop.wm.keybindings switch-applications ['<Super>Tab', '<Alt>Tab']\n\
        org.gnome.desktop.wm.keybindings show-desktop @as []\n\
        org.gnome.settings-daemon.plugins.media-keys screensaver ['<Super>l']\n\
        org.gnome.settings-daemon.plugins.media-keys volume-step 6\n\
        org.gnome.settings-daemon.plugins.media-keys custom-keybindings ['/x/talkos/']\n\
        own\t/x/talkos/\t'<Super>space'\t'TalkOS'\t'talkos-overlay'\n\
        for   <schema id=\"org.gnome.settings-daemon.plugins.media-keys\" path=\"/x/\">\n\
        for     <key name=\"screensaver\" type=\"as\">\n\
        for       <summary>Lock screen</summary>\n";

    #[test]
    fn what_a_key_does_is_found_in_the_settings() {
        let all = read(PRINTED);
        assert_eq!(all.len(), 4, "{all:?}");
        let on = |accelerator: &str| {
            let combo = Combo::read(accelerator).unwrap();
            all.iter().find(|key| key.is_on(&combo))
        };
        assert_eq!(on("<Super>L").unwrap().does, "Lock screen");
        let apps = on("<Super>Tab").unwrap();
        assert_eq!(apps.does, "Switch applications");
        assert!(on("<Super>space").unwrap().opens_us());
        assert!(on("<Super>x").is_none());

        let tab = Combo::read("<Super>Tab").unwrap();
        assert_eq!(
            apps.without(&tab),
            "gsettings set org.gnome.desktop.wm.keybindings switch-applications \
             '['\\''<Alt>Tab'\\'']'"
        );
        assert!(apps.as_it_is().contains("<Super>Tab"));
    }

    #[test]
    fn a_key_of_ones_own_says_something_and_can_go_again() {
        let mut all = read(PRINTED);
        let combo = Combo::read("<Control><Alt>m").unwrap();
        let (set, back) = say_commands(&all, &combo, "play the kites' music");
        assert!(set[1].contains("talkos-overlay --say"), "{set:?}");
        assert!(set[3].contains("/x/talkos/") && set[3].contains("talkos-1/"));
        assert!(set[4].ends_with("binding '<Control><Alt>m'"), "{set:?}");
        assert!(back[1].contains("/x/talkos/") && !back[1].contains("talkos-1/"));
        all.push(Key {
            schema: format!("{OWN}talkos-1/"),
            name: String::new(),
            does: "play music".into(),
            set: vec!["<Control><Alt>m".into()],
            command: Some("talkos-overlay --say 'play music'".into()),
        });
        // The next one gets a place of its own.
        assert!(say_commands(&all, &combo, "x").0[0].contains("talkos-2/"));
        assert_eq!(all.last().unwrap().says(), Some("play music"));
        // The key says just what it was made for. Anything else that a program
        // puts there is not theirs.
        let printed =
            "own\t/x/talkos-1/\t''\t'play music'\t\"talkos-overlay --say 'play music'\"\n";
        assert!(a_key_says(printed, "play music"));
        assert!(!a_key_says(printed, "play music; rm -r ~/Music"));
        assert!(!a_key_says(printed, "play"));
        assert!(!a_key_says("", "play music"));
        let (gone, again) = drop_commands(&all, all.last().unwrap());
        assert!(!gone[1].contains("talkos-1/") && again[0].contains("talkos-1/"));
    }
}
