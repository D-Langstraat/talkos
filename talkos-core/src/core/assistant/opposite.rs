// ============================================================================
// File: talkos-core/src/core/assistant/opposite.rs
// Module: Opposite (the way back)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// The way back from everything that switches something: "unpause it" after
// "pause the music", "back on", "never mind".
//
//   - Every ability says here what undoes it. The `match` below has no part
//     for "all others", so the compiler asks for that again with each new
//     ability.
//   - What was just done is what a few words after it are about, so they are
//     never taken for something else that sounds alike.
// ============================================================================

use super::again::Acted;
use super::engine::{Assistant, OnProgress, Session};
use super::intent::{Intent, Zoom};
use super::reply::Reply;
use super::understand::understand;
use super::windows::{Move, Order, Which};
use crate::core::desktop::{Level, SystemAction};

/// How something that was done can be taken back.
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
    /// Returns what undoes this request.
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
            | Intent::SearchKey(_)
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
            | Intent::WhatHeRead(_)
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

/// Returns the request for an action of the system. It only saves writing.
fn system(action: SystemAction) -> Intent {
    Intent::System(action)
}

impl Assistant {
    /// Does the other way from what was just done and returns the answer, or
    /// None if there is nothing to take back.
    ///
    /// If that was undone already or has no opposite request, the undo list is
    /// used.
    pub(super) fn turn_round(
        &mut self,
        session: &mut Session,
        acted: &Acted,
        progress: OnProgress,
    ) -> Option<Reply> {
        match understand(&acted.text).map(|intent| intent.way_back()) {
            Some(WayBack::By(other)) if !acted.undone => Some(self.act(session, other, progress)),
            _ => self.take_back(session, progress),
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// The way back of the way back is the first request again.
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
}

// END OF FILE
