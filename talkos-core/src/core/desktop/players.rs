//! Programs that play something, whether they have a window or not.
//!
//! A music player goes on when its window is closed, so the list of windows
//! says nothing about it. Every player tells over the session bus (MPRIS)
//! what it plays and what it lets others do, and that is asked here.

use serde::{Deserialize, Serialize};

/// One that runs right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Player {
    /// How the session bus calls it, like "rhythmbox" or "vlc.instance42".
    pub bus: String,
    /// How it calls itself.
    pub name: String,
    /// Its desktop file, without the ending.
    pub entry: String,
    pub can_quit: bool,
    pub plays: bool,
    pub paused: bool,
    pub title: String,
    pub by: String,
    pub of: String,
}

/// What is on, for the line that shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnAir {
    /// "Tin Roof by The Brass Otters"
    pub text: String,
    /// The program that plays it.
    pub name: String,
    pub plays: bool,
    /// It lets others close it.
    pub can_quit: bool,
}

/// Asks all of them at once. Only reads.
pub const LIST: &str = "playerctl -l 2>/dev/null | while read -r p; do \
     printf 'player\t%s\n' \"$p\"; \
     playerctl -p \"$p\" status 2>/dev/null </dev/null; \
     playerctl -p \"$p\" metadata --format 'song\t{{title}}\t{{artist}}\t{{album}}' 2>/dev/null </dev/null; \
     gdbus call --session --timeout 2 --dest \"org.mpris.MediaPlayer2.$p\" \
     --object-path /org/mpris/MediaPlayer2 \
     --method org.freedesktop.DBus.Properties.GetAll org.mpris.MediaPlayer2 2>/dev/null </dev/null; done";

/// The text of a property, out of `'Identity': <'Rhythmbox'>`.
fn property(all: &str, name: &str) -> Option<String> {
    let (_, rest) = all.split_once(&format!("'{name}': <"))?;
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let mut said = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => said.extend(chars.next()),
            c if c == quote => return Some(said),
            c => said.push(c),
        }
    }
    None
}

/// What [`LIST`] printed.
pub fn read(printed: &str) -> Vec<Player> {
    let mut all: Vec<Player> = Vec::new();
    // What a player says that isn't kept is nobody else's.
    let mut kept = false;
    for line in printed.lines() {
        let parts: Vec<&str> = line.split('\t').map(str::trim).collect();
        if parts[0] == "player" && parts.len() == 2 {
            let bus = parts[1].to_string();
            // Nothing else can be a name on the bus, and it goes in commands.
            let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
            kept = !bus.is_empty() && bus.chars().all(fine) && !bus.starts_with('-');
            if kept {
                all.push(Player {
                    name: capital(bus.split('.').next().unwrap_or(&bus)),
                    bus,
                    ..Player::default()
                });
            }
            continue;
        }
        let Some(one) = all.last_mut().filter(|_| kept) else {
            continue;
        };
        let known = |part: &str| match part.eq_ignore_ascii_case("unknown") {
            true => String::new(),
            false => part.to_string(),
        };
        match parts.as_slice() {
            ["Playing"] => one.plays = true,
            ["Paused"] => one.paused = true,
            ["song", title, by, of] => {
                (one.title, one.by, one.of) = (known(title), known(by), known(of));
            }
            [all] if all.starts_with("({'") || all.starts_with("({\"") => {
                one.can_quit = all.contains("'CanQuit': <true>");
                one.entry = property(all, "DesktopEntry").unwrap_or_default();
                if let Some(name) = property(all, "Identity").filter(|n| !n.is_empty()) {
                    one.name = name;
                }
            }
            _ => {}
        }
    }
    all
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

impl Player {
    /// "Tin Roof by The Brass Otters". Empty when it doesn't say.
    pub fn song(&self) -> String {
        match (self.title.is_empty(), self.by.is_empty()) {
            (true, _) => String::new(),
            (_, true) => self.title.clone(),
            _ => format!("{} by {}", self.title, self.by),
        }
    }

    pub fn pause(&self) -> String {
        format!("playerctl -p {} pause", self.bus)
    }

    pub fn go_on(&self) -> String {
        format!("playerctl -p {} play", self.bus)
    }

    pub fn next(&self) -> String {
        format!("playerctl -p {} next", self.bus)
    }

    /// Asked to leave, which it may answer with a question of its own.
    pub fn quit(&self) -> String {
        self.call("Quit")
    }

    /// Asked to show its window.
    pub fn show(&self) -> String {
        self.call("Raise")
    }

    fn call(&self, what: &str) -> String {
        format!(
            "gdbus call --session --timeout 3 --dest org.mpris.MediaPlayer2.{} \
             --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.{what}",
            self.bus
        )
    }

    /// Whether a window belongs to it, by the name of its app.
    pub fn owns(&self, app: &str) -> bool {
        let app = app.to_lowercase();
        let name = self.name.to_lowercase();
        !app.is_empty() && (app == name || name.contains(&app) || app.contains(&name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_player_tells_about_itself() {
        let all = read(
            "player\trhythmbox\nPlaying\nsong\tTin Roof\tThe Brass Otters\tHarbor Songs\n\
             ({'CanQuit': <true>, 'CanRaise': <true>, 'DesktopEntry': <'org.gnome.Rhythmbox3'>, 'Identity': <\"Rob's Player\">},)\n\
             player\tfirefox.instance_1_9\nPaused\nsong\tA film\t\t\n\
             player\tbad;name\nPlaying\n",
        );
        // What can't be a name on the bus is left out, and says nothing here.
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(all[0].name, "Rob's Player");
        assert_eq!(all[0].entry, "org.gnome.Rhythmbox3");
        assert!(all[0].can_quit && all[0].plays && !all[0].paused);
        assert_eq!(all[0].song(), "Tin Roof by The Brass Otters");
        assert_eq!((all[1].name.as_str(), all[1].can_quit), ("Firefox", false));
        assert!(all[1].paused && !all[1].plays);
        assert_eq!(all[1].song(), "A film");
    }
}
