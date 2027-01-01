// ============================================================================
// File: talkos-core/src/core/assistant/music.rs
// Module: Music (the folder for what plays)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// "Play something random", "skip this one": the AI fills in what to do and
// maybe a name, and this file plays it or tells the player.
//
//   - Two kinds of things: a name or "random" is looked up in what they have,
//     by playing.rs and suggest.rs. Pause, next and the others go to the player
//     that is on, by players.rs.
//   - No name means a random song, and it starts at once.
//   - Looked at: a player says by itself what it does. Only when it says so,
//     the AI gets "done". Nothing is said about a player that keeps quiet.
//   - Close is not stop: to stop the music is a pause here. Closing ends the
//     program.
// ============================================================================

use super::blanks::{self, needed, one_of, text, Did, Takes, MUSIC};
use super::engine::{Assistant, Session};
use super::intent::Intent;
use super::players::{self, OnTheLine};
use super::playing::{self, Play, Wish};
use super::reply::Reply;
use super::suggest;
use super::understand::exactly;
use super::with_tools::{Found, Ran};
use crate::core::desktop::players::Player;
use crate::core::desktop::SystemAction;
use crate::core::files::media::{self, Kind, Match, Wanted};
use crate::t;
use serde_json::Value;
use std::time::{Duration, Instant};

// ============================================================================
// Constants
// ============================================================================

const SHOW: &str = "show what they have";
const DO: &[&str] = &[
    "play",
    "pause",
    "go on",
    "next",
    "close player",
    "mute",
    "unmute",
    SHOW,
];

/// So many names of what they have at most. They are short, and who asks for a
/// suggestion gets a better one out of more.
const NAMES: usize = 40;

/// The blanks of this folder, for the AI.
pub(super) fn inputs() -> Value {
    let what = Takes::Words(|| t!("folders.music_what"));
    blanks::inputs(&[("do", Takes::OneOf(DO)), ("what", what)], &["do"])
}

// ============================================================================
// Which orders in words belong here
// ============================================================================

/// Whether an order in words is one of the things of this folder. "Watch out"
/// and a page on the web are none.
pub(super) fn is_its(order: &str) -> bool {
    let plays = match playing::understand(order) {
        Some(Wish::Play(play)) => play.sure,
        Some(Wish::WhatIsThere(_)) => true,
        _ => false,
    };
    let on_the_player = matches!(
        exactly(order),
        Some(Intent::System(
            SystemAction::Playing(_) | SystemAction::PlayPause | SystemAction::NextTrack
        ))
    );
    let closes = matches!(players::understand(order), Some((players::Wish::Close, _)));
    let mutes = matches!(players::on_the_line(order), Some(OnTheLine::Mute(_)));
    let any = suggest::any_of(order).is_some() || suggest::understand(order).is_some();
    plays || on_the_player || closes || mutes || any
}

// ============================================================================
// Integration Points
// ============================================================================

impl Assistant {
    /// The tool "music".
    pub(super) fn in_music(&mut self, session: &mut Session, input: &Value) -> Ran {
        blanks::as_ran(self.music_by_blanks(session, input))
    }

    fn music_by_blanks(&mut self, session: &mut Session, input: &Value) -> Did {
        let to_do = needed(one_of(MUSIC, input, "do", DO)?, "do")?;
        let what = text(input, "what").unwrap_or_default();
        if to_do == SHOW {
            return Ok(Found::facts(self.all_they_have(&what)));
        }
        let order = match to_do {
            "play" if what.is_empty() => "play a random song".to_string(),
            "play" => ["play ", &what].concat(),
            "pause" => "pause the music".to_string(),
            "go on" => "play the music".to_string(),
            "next" => "next song".to_string(),
            "close player" => "close the player".to_string(),
            "mute" => players::MUTE_IT.to_string(),
            _ => players::UNMUTE_IT.to_string(),
        };
        if let Some(waits) = self.waits_for_a_yes(&order) {
            return waits;
        }
        match to_do {
            "play" => self.plays_this(session, &what),
            "pause" => self.tells_the_player(session, SystemAction::Playing(false)),
            "go on" => self.tells_the_player(session, SystemAction::Playing(true)),
            "next" => self.tells_the_player(session, SystemAction::NextTrack),
            "close player" => {
                let closed = self.close_player("the player");
                let nothing = || Reply::sorry(t!("engine.nothing_is_playing_that_i_can"));
                let reply = closed.unwrap_or_else(nothing);
                self.hands_on(session, reply)
            }
            _ => {
                let reply = self.mute_the_player(to_do == "mute");
                self.hands_on(session, reply)
            }
        }
    }

    // -- what they have ---------------------------------------------------------

    /// What they have, counted and then by name. A word like "films" narrows it.
    fn all_they_have(&self, what: &str) -> String {
        let low = what.to_lowercase();
        let says = |any: &[&str]| any.iter().any(|word| low.contains(word));
        let kind = match () {
            _ if says(&["film", "movie", "show", "serie", "video", "episode"]) => Some(Kind::Video),
            _ if says(&["music", "song", "album"]) => Some(Kind::Audio),
            _ => None,
        };
        let (mut items, _) = self.media();
        items.retain(|item| kind.is_none_or(|kind| item.kind == kind));
        let there = playing::summary(&items);
        if there.is_empty() {
            return t!("playing.i_dont_see_any_music_or").to_string();
        }
        let mut lines = vec![[&there, "."].concat()];
        lines.extend(playing::names(&items).into_iter().take(NAMES));
        lines.join("\n")
    }

    // -- play -------------------------------------------------------------------

    fn plays_this(&mut self, session: &mut Session, what: &str) -> Did {
        let quietly = &mut |_| {};
        let any = suggest::at_random(what);
        // Nothing comes back when something they have is really called that.
        let at_random = any.and_then(|any| self.play_any(session, any, quietly));
        let (reply, play) = match at_random {
            Some(reply) => (reply, None),
            None => {
                let by_name = || Play {
                    name: what.to_string(),
                    sure: true,
                    ..Play::default()
                };
                let play = playing::named(what, true).unwrap_or_else(by_name);
                (self.play(session, play.clone(), quietly), Some(play))
            }
        };
        // "Which one?" goes to the AI. The chat may say it already.
        let which_one = reply.asks && session.pending.is_none() && reply.choices.len() > 1;
        if which_one {
            let all: Vec<String> = reply.choices.iter().map(|one| one.label.clone()).collect();
            return Err(blanks::several_fit(&all));
        }
        if let Some(play) = play.filter(|_| !reply.ok && !reply.asks) {
            let (items, _) = self.media();
            let wanted = Wanted::read(&play.name);
            if matches!(media::find(&items, &wanted), Match::Nothing) && !items.is_empty() {
                return Err(blanks::not_there(what, &playing::names(&items)));
            }
        }
        // Many at once are only counted, so the song that is on goes along.
        let many = reply.ok && !reply.asks && self.what_is_on().is_some();
        let reply = match many {
            true => self.with_what_is_on(reply),
            false => reply,
        };
        self.hands_on(session, reply)
    }

    // -- the player -------------------------------------------------------------

    /// What plays right now, as the player says it.
    fn what_is_on(&self) -> Option<Player> {
        self.players().into_iter().find(|player| player.plays)
    }

    /// Adds the song that is on to what was done.
    fn with_what_is_on(&mut self, mut reply: Reply) -> Reply {
        let on = self.what_plays().text;
        reply.text = [reply.text.trim(), &on].join(" ");
        reply
    }

    /// Pause, go on and next. The player is asked afterwards whether it did.
    fn tells_the_player(&mut self, session: &mut Session, action: SystemAction) -> Did {
        let before = self.players();
        let was = before.first().map(Player::song);
        let reply = self.act(session, Intent::System(action.clone()), &mut |_| {});
        if !reply.ok || reply.asks {
            return self.hands_on(session, reply);
        }
        let did = |all: &[Player]| match action {
            SystemAction::Playing(false) => !all.iter().any(|player| player.plays),
            SystemAction::NextTrack => {
                let on = all.iter().find(|player| player.plays);
                on.is_some_and(|player| Some(player.song()) != was)
            }
            _ => all.iter().any(|player| player.plays),
        };
        let started = Instant::now();
        let patience = Duration::from_secs(4).min(self.patience);
        while !did(&self.players()) {
            if started.elapsed() >= patience {
                return Ok(blanks::not_seen());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let reply = match action {
            SystemAction::Playing(false) => reply,
            _ => self.with_what_is_on(reply),
        };
        self.hands_on(session, reply)
    }
}

// END OF FILE
