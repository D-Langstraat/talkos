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
    /// Nobody hears it, although it plays.
    #[serde(default)]
    pub muted: bool,
}

/// Everything that makes a sound, with the numbers to reach it by.
pub const STREAMS: &str = "wpctl status 2>/dev/null";

/// The numbers of what this player sends to the speakers. `wpctl status` has
/// them under "Streams:", each program with its channels one step further in.
pub fn streams_of(player: &Player, status: &str) -> Vec<u32> {
    let sound = status.split("\nVideo").next().unwrap_or_default();
    let Some((_, streams)) = sound.split_once("Streams:") else {
        return Vec::new();
    };
    let mut all = Vec::new();
    let mut last: Option<u32> = None;
    for line in streams.lines() {
        let line = line.trim_start_matches(|c: char| !c.is_ascii_digit());
        let Some((id, name)) = line.split_once(". ") else {
            continue;
        };
        // Its channels come after it. One that listens has inputs only.
        let channel =
            name.contains(['>', '<']) || name.contains("output_") || name.contains("input_");
        match channel {
            true if name.contains("output_") => all.extend(last.take()),
            true => {}
            false => last = id.parse().ok().filter(|_| player.owns(name.trim())),
        }
    }
    all
}

/// "Volume: 0.40 [MUTED]"
pub fn is_muted(printed: &str) -> bool {
    printed.contains("[MUTED]")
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

    /// Only its own sound, with the numbers from [`streams_of`].
    pub fn mute(&self, streams: &[u32], on: bool) -> String {
        let each = streams
            .iter()
            .map(|id| format!("wpctl set-mute {id} {}", u8::from(on)));
        each.collect::<Vec<_>>().join("; ")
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
    fn only_what_it_plays_is_muted() {
        let status = "PipeWire 'pipewire-0' [1.6.2, ines@boat]\n\nAudio\n ├─ Devices:\n │      44. Built-in Audio [alsa]\n\
                      ├─ Sinks:\n │  *   50. Built-in Audio Analog Stereo [vol: 0.40]\n │\n └─ Streams:\n        \
                      70. Rhythmbox\n             71. output_FL       > Built-in Audio:playback_FL\t[active]\n             \
                      72. output_FR       > Built-in Audio:playback_FR\t[active]\n        80. Firefox\n             \
                      81. input_FL        < Built-in Audio:capture_FL\n        90. Firefox\n             \
                      91. output_FL       > Built-in Audio:playback_FL\n\nVideo\n └─ Streams:\n        99. Rhythmbox\n";
        let named = |name: &str| Player {
            name: name.into(),
            ..Player::default()
        };
        let rhythmbox = named("Rhythmbox");
        assert_eq!(streams_of(&rhythmbox, status), [70]);
        assert_eq!(
            streams_of(&named("Firefox"), status),
            [90],
            "not what listens"
        );
        assert!(streams_of(&named("VLC"), status).is_empty());
        assert_eq!(
            rhythmbox.mute(&[70, 90], true),
            "wpctl set-mute 70 1; wpctl set-mute 90 1"
        );
        assert!(is_muted("Volume: 0.40 [MUTED]") && !is_muted("Volume: 0.40"));
    }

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
