//! "Close the player", "show the player", "where is the music coming from?"
//!
//! A program that plays goes on without a window, so these ask the players
//! themselves. "The player" is the one that plays, or the one used last.

use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use super::windows::Window;
use crate::core::desktop::apps::{self, App, Found};
use crate::core::desktop::players::{self, OnAir, Player};
use crate::core::exec::plan::{quote, Plan};
use crate::t;
use std::time::Duration;

/// Whether this means whatever plays, and not one of the programs by name.
pub(super) fn means_the_player(said: &str) -> bool {
    const AROUND: &[&str] = &[
        "a",
        "app",
        "application",
        "my",
        "of",
        "program",
        "that",
        "the",
        "this",
        "window",
    ];
    const PLAYS: &[&str] = &[
        "audio", "film", "media", "movie", "music", "player", "radio", "song", "sound", "tune",
        "video",
    ];
    let low = said.to_lowercase().replace("what's playing", "player");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let plays = |w: &&str| PLAYS.contains(&w.trim_end_matches('s')) || PLAYS.contains(w);
    words.iter().any(plays) && words.iter().all(|w| plays(w) || AROUND.contains(w))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Wish {
    Close,
    Show,
}

/// "Quit the music player", "bring the player back". "Stop the music" is a
/// pause, and the program stays.
pub(super) fn understand(text: &str) -> Option<(Wish, String)> {
    const CLOSES: &[&str] = &["close", "exit", "kill", "quit", "shut"];
    const STOPS: &[&str] = &["end", "stop", "turn"];
    const SHOWS: &[&str] = &[
        "bring", "find", "get", "go", "open", "reopen", "see", "show", "switch", "where",
    ];
    // What only goes along with one of them.
    const SMALL: &[&str] = &[
        "again",
        "back",
        "completely",
        "down",
        "for",
        "front",
        "in",
        "is",
        "me",
        "now",
        "off",
        "out",
        "please",
        "s",
        "the",
        "to",
        "up",
    ];
    let low = text.to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let (verb, rest) = words.split_first()?;
    let said: Vec<&str> = rest
        .iter()
        .copied()
        .filter(|w| !SMALL.contains(w))
        .collect();
    let said = said.join(" ");
    if !means_the_player(&said) {
        return None;
    }
    let program = ["player", "app", "program", "application"]
        .iter()
        .any(|w| said.contains(w));
    match () {
        _ if CLOSES.contains(verb) => Some((Wish::Close, said)),
        _ if STOPS.contains(verb) && program => Some((Wish::Close, said)),
        _ if SHOWS.contains(verb) && program => Some((Wish::Show, said)),
        _ => None,
    }
}

/// What the button on the line for what plays says, and how to have it back.
/// Whatever else somebody says for it is for whoever reads it.
pub const HIDE_IT: &str = "hide the player line";
pub const SHOW_IT: &str = "show the player line";
pub(super) const MUTE_IT: &str = "mute only the player";
pub(super) const UNMUTE_IT: &str = "unmute only the player";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OnTheLine {
    Hide(bool),
    Mute(bool),
}

pub(super) fn on_the_line(text: &str) -> Option<OnTheLine> {
    let said = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    match said.as_str() {
        HIDE_IT => Some(OnTheLine::Hide(true)),
        SHOW_IT => Some(OnTheLine::Hide(false)),
        MUTE_IT => Some(OnTheLine::Mute(true)),
        UNMUTE_IT => Some(OnTheLine::Mute(false)),
        _ => None,
    }
}

/// "Where is the music coming from", "which app is playing this".
pub(super) fn asks_where_from(low: &str) -> bool {
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    let sounds = has(&[
        "audio", "music", "noise", "playing", "plays", "singing", "song", "sound", "tune",
    ]);
    let place = has(&["where"]) && has(&["coming", "comes", "from"]);
    let program = has(&["app", "application", "player", "program"])
        && has(&["what", "which"])
        && has(&["making", "makes", "playing", "plays"]);
    sounds && (place || program) && words.len() <= 12
}

impl Assistant {
    /// The line for what plays, in his own window.
    pub(super) fn the_player_line(&mut self, wish: OnTheLine) -> Reply {
        let on = match wish {
            OnTheLine::Hide(on) => on,
            OnTheLine::Mute(on) => return self.mute_the_player(on),
        };
        self.settings.window.hides_player = on;
        if let Err(e) = self.settings.save() {
            return Reply::sorry(t!("copying.i_couldnt_keep_that", e = e));
        }
        let reply = match on {
            true => Reply::say(t!("players.line_is_hidden"))
                .choice(t!("players.show_the_line"), SHOW_IT),
            false => {
                Reply::say(t!("players.line_is_back")).choice(t!("players.hide_the_line"), HIDE_IT)
            }
        };
        reply.for_anyone()
    }

    pub(super) fn mute_the_player(&mut self, on: bool) -> Reply {
        let plays = self.players().into_iter().find(|p| p.plays || p.paused);
        let Some(player) = plays else {
            return Reply::say(t!("playing.nothing_is_playing_right_now"));
        };
        let streams = players::streams_of(&player, &self.look_up(players::STREAMS).stdout);
        let done = !streams.is_empty() && self.run_quietly(&player.mute(&streams, on)).success();
        let name = player.name;
        match (done, on) {
            (false, _) => Reply::sorry(t!("players.cant_mute", name = name)),
            (_, true) => {
                Reply::say(t!("players.muted", name = name)).choice(t!("window.unmute"), UNMUTE_IT)
            }
            (_, false) => Reply::say(t!("players.unmuted", name = name)),
        }
    }

    /// Everything that can play and runs, the one that is meant first: what
    /// plays now, then the one used last, then what waits.
    pub(super) fn players(&self) -> Vec<Player> {
        let mut all = players::read(&self.look_up(players::LIST).stdout);
        let last = self.last_player.borrow().clone();
        all.sort_by_key(|p| (!p.plays, Some(&p.bus) != last.as_ref(), !p.paused));
        if let Some(first) = all.first().filter(|p| p.plays) {
            self.last_player.replace(Some(first.bus.clone()));
        }
        all
    }

    /// The one that someone means, by what it does or by its name.
    fn meant_player(&self, said: &str) -> Option<Player> {
        let general = means_the_player(said);
        let app = match general {
            true => None,
            false => match apps::find(&(self.parts.apps)(), said) {
                Found::One(app) => Some(app.name),
                _ => None,
            },
        };
        let named = |p: &Player| {
            p.name.eq_ignore_ascii_case(said.trim()) || app.as_ref().is_some_and(|app| p.owns(app))
        };
        self.players().into_iter().find(|p| general || named(p))
    }

    fn app_of(&self, player: &Player) -> Option<App> {
        let entry = player.entry.trim_end_matches(".desktop");
        let all = (self.parts.apps)();
        let by_file = all.iter().find(|a| !entry.is_empty() && a.id == entry);
        by_file
            .or_else(|| all.iter().find(|a| player.owns(&a.name)))
            .cloned()
    }

    /// It plays as one of many things it does, so closing it would take the
    /// rest along.
    fn is_a_browser(&self, player: &Player) -> bool {
        self.app_of(player)
            .is_some_and(|app| app.categories.iter().any(|c| c == "WebBrowser"))
    }

    /// `None` when nothing that plays is meant.
    pub(super) fn close_player(&mut self, said: &str) -> Option<Reply> {
        let player = self.meant_player(said)?;
        if self.is_a_browser(&player) {
            // By its name it is closed like any other window.
            if !means_the_player(said) {
                return None;
            }
            self.run_quietly(&player.pause());
            return Some(
                Reply::say(t!("players.in_a_browser", name = player.name))
                    .choice(t!("playing.go_on"), "play the music"),
            );
        }
        if !player.can_quit {
            return None;
        }
        let is = |kind: &str| {
            self.app_of(&player)
                .is_some_and(|app| app.categories.iter().any(|c| c == kind))
        };
        let what = match means_the_player(said) {
            false => player.name.clone(),
            true if is("Video") && !is("Audio") => {
                t!("players.the_video_player", name = player.name)
            }
            true => t!("players.the_music_player", name = player.name),
        };
        self.run_quietly(&player.quit());
        for _ in 0..12 {
            if !self.players().iter().any(|p| p.bus == player.bus) {
                return Some(Reply::say(t!("players.closed", what = what)));
            }
            std::thread::sleep(self.patience.min(Duration::from_millis(200)));
        }
        // It has something to ask first, or it doesn't listen.
        self.run_quietly(&player.show());
        Some(Reply::sorry(t!("players.still_open", what = what)).stepping_aside())
    }

    /// Its window, also when it has none right now.
    pub(super) fn show_player(&mut self, said: &str) -> Option<Reply> {
        let player = self.meant_player(said)?;
        let here = Reply::say(t!("windows.heres", app = player.name)).stepping_aside();
        let app = self.app_of(&player);
        let of = |open: Vec<Window>| {
            let mine = |w: &&Window| match &app {
                Some(app) => w.app == app.name || player.owns(&w.app),
                None => player.owns(&w.app),
            };
            open.iter().find(mine).map(|w| w.id)
        };
        if let Some(id) = of(self.windows()) {
            return self.act_on(id, "show").then_some(here);
        }
        let asked = self.run_quietly(&player.show()).success();
        for _ in 0..8 {
            if !asked {
                break;
            }
            if let Some(id) = of(self.windows()) {
                self.act_on(id, "show");
                return Some(here);
            }
            std::thread::sleep(self.patience.min(Duration::from_millis(200)));
        }
        // Started again, it shows the window it has.
        app.map(|app| self.launch_app(&app))
    }

    /// An app that was asked to close, and has no window that could be.
    pub(super) fn quit_without_a_window(
        &mut self,
        session: &mut Session,
        said: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let Found::One(app) = apps::find(&(self.parts.apps)(), said) else {
            return None;
        };
        // The name of a process ends after 15 letters.
        let name: String = app.program.chars().take(15).collect();
        // What runs every app of its kind is nobody's own program.
        let shared = [
            "env", "sh", "bash", "python3", "gjs", "flatpak", "snap", "java",
        ];
        if name.is_empty() || shared.contains(&name.as_str()) {
            return None;
        }
        let who = format!("-u \"$(id -u)\" -x {}", quote(&name));
        if !self.look_up(&format!("pgrep {who}")).success() {
            return None;
        }
        let summary = t!("players.quit_it", name = app.name);
        let mut reply = self.propose(
            session,
            Plan::new(summary, vec![format!("pkill {who}")]),
            progress,
        );
        if reply.asks {
            reply.text = t!("players.runs_unseen", name = app.name);
        }
        Some(reply)
    }

    /// What is on, as the players tell it, and which of them plays it.
    pub(super) fn what_plays(&mut self) -> Reply {
        let all = self.players();
        let says = |p: &&Player| !p.title.is_empty();
        let one = all
            .iter()
            .find(|p| p.plays && says(p))
            .or_else(|| all.iter().find(|p| p.plays))
            .or_else(|| all.iter().find(|p| p.paused && says(p)));
        let Some(one) = one else {
            return Reply::say(t!("playing.nothing_is_playing_right_now"));
        };
        let song = match (one.song(), one.of.as_str()) {
            (song, "") => song,
            (song, _) if song.is_empty() => song,
            (song, of) => t!("players.from_the_album", song = song, of = of),
        };
        let reply = Reply::say(match (one.plays, song.is_empty()) {
            (true, false) => t!("players.plays_it", song = song, name = one.name),
            (true, true) => t!("players.plays_something", name = one.name),
            (false, _) => t!("players.waits", song = song, name = one.name),
        });
        let reply = match one.plays {
            false => reply.choice(t!("playing.go_on"), "play the music"),
            true => reply
                .choice(t!("playing.pause"), "pause the music")
                .choice(t!("playing.next_song"), "next song"),
        };
        reply.choice(t!("playing.show_the_player"), "show the player")
    }
}

/// What to show of a player that nobody sees: it plays or waits, and none of
/// its windows is in sight. One on another desktop isn't.
pub fn unseen(printed: &str, windows: &str) -> Option<(Player, OnAir)> {
    let open = super::windows::read_windows(windows);
    let seen = |p: &Player| open.iter().any(|w| w.is_in_sight() && p.owns(&w.app));
    // A page in a browser that was paused is over for most people.
    let waits = |p: &Player| p.paused && p.can_quit;
    let mut all = players::read(printed);
    all.sort_by_key(|p| !p.plays);
    let one = all
        .into_iter()
        .find(|p| (p.plays || waits(p)) && !seen(p))?;
    let on_air = OnAir {
        text: one.song(),
        name: one.name.clone(),
        plays: one.plays,
        can_quit: one.can_quit,
        muted: false,
    };
    Some((one, on_air))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_is_whatever_plays() {
        for said in [
            "the player",
            "player",
            "the music player",
            "my music app",
            "the video",
            "that song",
            "music",
            "the media player window",
            "what's playing",
        ] {
            assert!(means_the_player(said), "{said}");
        }
        for said in [
            "the browser",
            "card player manual",
            "music folder",
            "the window",
            "tax app",
        ] {
            assert!(!means_the_player(said), "{said}");
        }
    }

    #[test]
    fn the_program_is_told_from_the_sound() {
        for (said, wish) in [
            ("quit the music player", Some(Wish::Close)),
            ("shut the music app down", Some(Wish::Close)),
            ("close the music", Some(Wish::Close)),
            ("turn off the player", Some(Wish::Close)),
            ("stop that music program completely", Some(Wish::Close)),
            ("show me the player", Some(Wish::Show)),
            ("where's the music player?", Some(Wish::Show)),
            ("bring the player window back", Some(Wish::Show)),
            // These pause, find files, or are about something else.
            ("stop the music", None),
            ("turn off the sound", None),
            ("open my music", None),
            ("show the video", None),
            ("close the music folder", None),
            ("find a card player", None),
            ("install a music player", None),
        ] {
            assert_eq!(understand(said).map(|w| w.0), wish, "{said}");
        }
    }

    #[test]
    fn where_the_music_comes_from() {
        for said in [
            "where is the music coming from",
            "where does that sound come from",
            "which app is playing this",
            "what program plays the music right now",
            "so where's this noise coming from?",
        ] {
            assert!(asks_where_from(said), "{said}");
        }
        for said in [
            "where is my music",
            "where is the song folder",
            "where are the kites from",
            "which app opens music",
            "what is playing",
        ] {
            assert!(!asks_where_from(said), "{said}");
        }
    }

    #[test]
    fn only_what_nobody_sees_gets_a_line() {
        let plays = "player\trhythmbox\nPlaying\nsong\tTin Roof\tThe Brass Otters\t\n\
                     ({'CanQuit': <true>, 'Identity': <'Rhythmbox'>},)\n";
        let hidden = "([(uint64 3, 'Rhythmbox', 'Music', 'hidden')],)";
        let shown = "([(uint64 3, 'Rhythmbox', 'Music', '')],)";
        assert!(unseen(plays, shown).is_none());
        let away = "([(uint64 3, 'Rhythmbox', 'Music', 'elsewhere')],)";
        for windows in [hidden, away, "(@a(tsss) [],)"] {
            let (_, line) = unseen(plays, windows).unwrap();
            assert_eq!(line.text, "Tin Roof by The Brass Otters");
            assert!(line.plays && line.can_quit);
        }
        assert!(unseen("", hidden).is_none());
        let page = "player\tfirefox.i1\nPaused\nsong\tA film\t\t\n";
        assert!(unseen(page, hidden).is_none());
    }
}
