//! The way back from everything that switches something: "unpause it" after
//! "pause the music", "back on", "never mind".
//!
//! Every ability says here what undoes it, and the compiler asks for that
//! again with each new one. What was just done is what a few words after it
//! are about, so they are never taken for something else that sounds alike.

use crate::t;
use std::time::Duration;

use super::again::{self, Acted};
use super::cloud_voice::VoiceWish;
use super::engine::{Assistant, OnProgress, Session};
use super::intent::{Intent, Zoom};
use super::reply::Reply;
use super::understand::understand;
use super::windows::{Move, Order, Which};
use crate::core::desktop::{Level, SystemAction};

/// This long, a few words are about what was just done.
const FRESH: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, PartialEq)]
pub(super) enum WayBack {
    /// Asking for the other thing.
    By(Intent),
    /// The undo list knows how it was.
    Undo,
    /// It only looks or tells, or what happened can't be taken back.
    None,
}

impl Intent {
    pub(super) fn way_back(&self) -> WayBack {
        let by = WayBack::By;
        match self {
            Intent::System(action) => match action {
                SystemAction::Volume(Level::Up) => by(system(SystemAction::Volume(Level::Down))),
                SystemAction::Volume(Level::Down) => by(system(SystemAction::Volume(Level::Up))),
                SystemAction::Brightness(Level::Up) => {
                    by(system(SystemAction::Brightness(Level::Down)))
                }
                SystemAction::Brightness(Level::Down) => {
                    by(system(SystemAction::Brightness(Level::Up)))
                }
                // What it was before isn't known.
                SystemAction::Volume(Level::Set(_)) | SystemAction::Brightness(Level::Set(_)) => {
                    WayBack::None
                }
                SystemAction::Mute(on) => by(system(SystemAction::Mute(!on))),
                SystemAction::Wifi(on) => by(system(SystemAction::Wifi(!on))),
                SystemAction::Bluetooth(on) => by(system(SystemAction::Bluetooth(!on))),
                SystemAction::Playing(on) => by(system(SystemAction::Playing(!on))),
                SystemAction::PlayPause => by(system(SystemAction::PlayPause)),
                SystemAction::NextTrack => by(system(SystemAction::PreviousTrack)),
                SystemAction::PreviousTrack => by(system(SystemAction::NextTrack)),
                SystemAction::DarkMode(_)
                | SystemAction::NightLight(_)
                | SystemAction::DoNotDisturb(_) => WayBack::Undo,
                SystemAction::Screenshot => WayBack::None,
            },
            Intent::Play(_) => by(system(SystemAction::Playing(false))),
            Intent::Open(what) => by(Intent::Windows(Order::Do(
                Move::Close,
                Which::Named(what.clone()),
            ))),
            Intent::Windows(Order::Do(Move::Close | Move::Force | Move::Back, _)) => WayBack::None,
            Intent::Windows(_) => WayBack::Undo,
            Intent::Scale(Zoom::More) => by(Intent::Scale(Zoom::Less)),
            Intent::Scale(Zoom::Less) => by(Intent::Scale(Zoom::More)),
            Intent::Speak(on) => by(Intent::Speak(!on)),
            Intent::Listen(on) => by(Intent::Listen(!on)),
            Intent::WatchTerminal(on) => by(Intent::WatchTerminal(!on)),
            Intent::Approve(what, on) => by(Intent::Approve(*what, !on)),
            // These write down how it was.
            Intent::Scale(Zoom::Percent(_) | Zoom::Suits)
            | Intent::Change(_)
            | Intent::Default(_)
            | Intent::Files(_)
            | Intent::Command(_)
            | Intent::Recipe { .. }
            | Intent::WorkOn(_)
            | Intent::FixFailure
            | Intent::ImproveSelf(_) => WayBack::Undo,
            // Out of the computer, off, restarted or gone.
            Intent::TakeOut(_)
            | Intent::Power(_)
            | Intent::RestartTalkos
            | Intent::Forget(_)
            | Intent::ForgetFolder(_)
            | Intent::NewChat => WayBack::None,
            // Back is what they do, or they have words of their own for it.
            Intent::PutBack(_)
            | Intent::UndoSelfChange
            | Intent::Learn(_)
            | Intent::ReadFolder(_)
            | Intent::Ask(_)
            | Intent::Typos(_)
            | Intent::ShowCommands(_)
            | Intent::SetMode(_)
            | Intent::Voice(_)
            | Intent::Key(_)
            | Intent::Several(_) => WayBack::None,
            // These look, or tell something.
            Intent::FindFiles(_)
            | Intent::SearchInFiles(_)
            | Intent::SearchChats(_)
            | Intent::ShowWindows
            | Intent::ToWindow(_)
            | Intent::WhatYouChanged
            | Intent::Fact(_)
            | Intent::DescribeCommand(_)
            | Intent::ExplainFailure
            | Intent::Explain(_)
            | Intent::InspectSelf(_)
            | Intent::WhatYouKnow
            | Intent::WhatFrustratedThem
            | Intent::ShowStores
            | Intent::Boxes(_)
            | Intent::WhichSettings
            | Intent::WhatYouRan
            | Intent::AskCloud(_)
            | Intent::WhatWasSent
            | Intent::Calculate(_)
            | Intent::Weather(_)
            | Intent::Help
            | Intent::AllSkills
            | Intent::SkillsIn(_)
            | Intent::Installed => WayBack::None,
        }
    }
}

fn system(action: SystemAction) -> Intent {
    Intent::System(action)
}

/// "Unpause the music" is "pause the music" the other way round, and
/// "re-enable the wifi" is the same as without "re".
pub(super) fn turned_round(text: &str) -> Option<Intent> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > 10 || text.contains('?') {
        return None;
    }
    words.iter().enumerate().find_map(|(at, word)| {
        let with = |stem: &str| {
            let mut all = words.clone();
            all[at] = stem;
            understand(&all.join(" "))
        };
        // "Restart" and "remove" are words of their own.
        const ONCE_MORE: &[&str] = &["enable", "activate", "connect", "open", "launch", "play"];
        let more = stem_of(word, &["re"]).filter(|stem| ONCE_MORE.contains(&stem.as_str()));
        if let Some(stem) = more {
            return with(&stem).filter(|i| i.way_back() != WayBack::None);
        }
        match with(&stem_of(word, &["un"])?)?.way_back() {
            // "Unopen" isn't said, and "un" before a name is part of it.
            WayBack::By(Intent::Windows(_)) => None,
            WayBack::By(other) => Some(other),
            _ => None,
        }
    })
}

/// The word without what turns it round.
fn stem_of(word: &str, starts: &[&str]) -> Option<String> {
    let low = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    starts.iter().find_map(|start| {
        let stem = low.strip_prefix(start)?.trim_start_matches('-');
        (stem.chars().count() >= 3).then(|| stem.to_string())
    })
}

/// "Unmaximize it": a word turned round, and nothing else named.
fn only_turns(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let mut words = low
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|w| !w.is_empty() && !again::CHATTER.contains(w) && !again::IT.contains(w));
    let word = words.next()?;
    words
        .all(|w| ["again", "back", "one"].contains(&w))
        .then_some(())?;
    stem_of(word, &["un"])
}

/// "A bit less", "the one before": about the same thing as the last request.
fn same_subject(done: &Intent, said: &str) -> Option<Intent> {
    let said = [
        "a bit ",
        "bit ",
        "a little ",
        "little ",
        "a lot ",
        "even ",
        "much ",
    ]
    .iter()
    .find_map(|start| said.strip_prefix(start))
    .unwrap_or(said);
    if let Intent::Voice(VoiceWish::Loud(last)) = done {
        let level = match said {
            "more" | "further" if *last == Level::Down => Level::Down,
            "more" | "higher" | "louder" | "less soft" => Level::Up,
            "less" | "lower" | "softer" | "quieter" => Level::Down,
            "too much" | "s too much" | "too far" if *last == Level::Down => Level::Up,
            "too much" | "s too much" | "too far" => Level::Down,
            _ => return None,
        };
        return Some(Intent::Voice(VoiceWish::Loud(level)));
    }
    let Intent::System(action) = done else {
        let music = matches!(done, Intent::Play(_));
        return music.then(|| track(said)).flatten();
    };
    // "More" after "turn it down" is further down.
    let last = match action {
        SystemAction::Volume(level) | SystemAction::Brightness(level) => Some(*level),
        _ => None,
    };
    let level = match said {
        "more" | "further" if last == Some(Level::Down) => Some(Level::Down),
        "more" | "higher" => Some(Level::Up),
        "less" | "lower" | "less again" => Some(Level::Down),
        _ => None,
    };
    let too_far = [
        "too much",
        "too far",
        "thats too much",
        "s too much",
        "s too far",
    ]
    .contains(&said);
    match action {
        SystemAction::Volume(_) if level.is_some() => level.map(SystemAction::Volume),
        SystemAction::Brightness(_) if level.is_some() => level.map(SystemAction::Brightness),
        SystemAction::Volume(_) | SystemAction::Brightness(_) if too_far => {
            return match done.way_back() {
                WayBack::By(other) => Some(other),
                _ => None,
            }
        }
        SystemAction::Playing(_) | SystemAction::NextTrack | SystemAction::PreviousTrack => {
            return track(said)
        }
        _ => None,
    }
    .map(system)
}

fn track(said: &str) -> Option<Intent> {
    match said.strip_prefix("the ").unwrap_or(said) {
        "one before" | "previous one" | "last one" | "go back one" | "previous" | "back one" => {
            Some(system(SystemAction::PreviousTrack))
        }
        "next one" | "one after" | "another one" | "next" => Some(system(SystemAction::NextTrack)),
        _ => None,
    }
}

impl Assistant {
    /// What was done moments ago, when it's still what a few words are about.
    fn just_done(&self) -> Option<Acted> {
        let acted = self.acted.clone()?;
        acted
            .when
            .is_some_and(|when| when.elapsed() < FRESH)
            .then_some(acted)
    }

    /// The other way from what was just done.
    pub(super) fn turn_round(
        &mut self,
        session: &mut Session,
        acted: &Acted,
        progress: OnProgress,
    ) -> Option<Reply> {
        match understand(&acted.text).map(|intent| intent.way_back()) {
            Some(WayBack::By(other)) if !acted.undone => {
                self.stood_for = other.in_words();
                Some(self.act(session, other, progress))
            }
            _ => self.take_back(session, progress),
        }
    }

    /// "Unmaximize", "never mind": about what was just done, before anything
    /// that only sounds like it.
    pub(super) fn about_what_was_done(
        &mut self,
        session: &mut Session,
        text: &str,
        progress: OnProgress,
    ) -> Option<Reply> {
        let acted = self.just_done().filter(|acted| !acted.undone)?;
        let low = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        if [
            "never mind",
            "nevermind",
            "nvm",
            "stop",
            "stop it",
            "stop that",
        ]
        .contains(&low.as_str())
        {
            let last = self.before.as_ref().is_some_and(|b| b.text == acted.text);
            let done = understand(&acted.text)?;
            // Closing what was opened could cost work, so that takes "close it".
            let quietly = matches!(done, Intent::Open(_) | Intent::Play(_));
            let stops = low.starts_with("stop") && !matches!(done, Intent::Open(_));
            // After "skip", stop is for the music and not for the skipping.
            let skipped = [SystemAction::NextTrack, SystemAction::PreviousTrack]
                .map(system)
                .contains(&done);
            if skipped && stops {
                self.stood_for = Some("pause the music".to_string());
                return Some(self.act(session, system(SystemAction::Playing(false)), progress));
            }
            let already = done == system(SystemAction::Playing(false));
            if !last || quietly && !stops || already && low.starts_with("stop") {
                return None;
            }
            return self.turn_round(session, &acted, progress);
        }
        let done = understand(&acted.text);
        let talk = |w: &&str| !again::CHATTER.contains(w) && !again::IT.contains(w);
        let bare: Vec<&str> = low
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .filter(talk)
            .collect();
        let goes_on = ["resume", "continue", "keep going", "carry on", "go on"];
        let paused = done == Some(system(SystemAction::Playing(false)));
        if paused && goes_on.contains(&bare.join(" ").as_str()) {
            return self.turn_round(session, &acted, progress);
        }
        if let Some(other) = done
            .as_ref()
            .and_then(|done| same_subject(done, &bare.join(" ")))
        {
            self.stood_for = other.in_words();
            return Some(self.act(session, other, progress));
        }
        // "Pause it", when the music just started again.
        let way_back = done.as_ref().map(|done| done.way_back());
        if let Some(WayBack::By(other)) = way_back.filter(|_| bare.len() == 1) {
            let words = [Some(acted.text.clone()), other.in_words()];
            let asks = words.into_iter().flatten().any(|said| {
                let thing = said.split_once(' ').map_or("", |(_, thing)| thing);
                understand(&format!("{} {thing}", bare[0])).as_ref() == Some(&other)
            });
            if asks {
                return self.turn_round(session, &acted, progress);
            }
        }
        let stem = only_turns(text)?;
        let same = |said: String| {
            understand(&said).is_some_and(|other| match (&other, &done) {
                (Intent::Windows(Order::Do(a, _)), Some(Intent::Windows(Order::Do(b, _)))) => {
                    a == b
                }
                (a, Some(b)) => a == b,
                _ => false,
            })
        };
        let named = acted
            .text
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word == stem);
        (named || same(stem.clone()) || same(t!("opposite.it", stem = stem)))
            .then(|| self.turn_round(session, &acted, progress))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_switched_twice_is_as_it_was() {
        for text in [
            "pause the music",
            "play the music",
            "next song",
            "previous song",
            "mute the sound",
            "turn the volume up",
            "make the screen brighter",
            "turn wifi off",
            "turn bluetooth on",
            "i want the screen bigger",
        ] {
            let first = understand(text).unwrap();
            let WayBack::By(other) = first.way_back() else {
                panic!("{text}: {first:?} has no way back");
            };
            assert_eq!(other.way_back(), WayBack::By(first), "{text}");
        }
    }

    #[test]
    fn a_word_turned_round_asks_for_the_other_thing() {
        for (text, other) in [
            ("unpause the music", "play the music"),
            ("un-pause the song", "play the music"),
            ("re-enable wifi", "turn wifi on"),
            ("reenable the bluetooth", "turn bluetooth on"),
        ] {
            assert_eq!(turned_round(text), understand(other), "{text}");
        }
        for text in [
            "unlock the phone",
            "unzip the photos",
            "understand the music",
            "restart the computer",
            "uninstall spotify",
            "remove the clock",
            "describe my music",
            "delete the song",
            "unopen firefox",
            "display my music",
            "display what takes up space",
            "under the bridge",
        ] {
            assert_eq!(turned_round(text), None, "{text}");
        }
    }
}
