//! What plays while nobody sees the program that plays it.
//!
//! A music player goes on without a window. As long as one does, the window of
//! TalkOS has a line for it, with buttons. Looked at every few seconds while
//! something is on, and seldom else.

use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use talkos_core::core::assistant::players::unseen;
use talkos_core::core::assistant::windows::list_command;
use talkos_core::core::desktop::players::{is_muted, streams_of, OnAir, Player, LIST, STREAMS};

use crate::looked_at::LookedAt;
use crate::protocol::OnPlayer;

const WHILE_ON: Duration = Duration::from_secs(3);
const ELSE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Air {
    now: Mutex<Option<(Player, OnAir)>>,
    /// Someone pressed a button, so it is worth a look at once.
    pressed: Condvar,
    looked_at: LookedAt,
}

fn ask(command: &str) -> String {
    let asked = Command::new("timeout")
        .args(["5", "bash", "-c", command])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    asked.map_or(String::new(), |out| {
        String::from_utf8_lossy(&out.stdout).into_owned()
    })
}

/// Which command does what the button says.
fn command_for(player: &Player, what: OnPlayer) -> String {
    match what {
        OnPlayer::Pause => player.pause(),
        OnPlayer::GoOn => player.go_on(),
        OnPlayer::Next => player.next(),
        OnPlayer::Mute | OnPlayer::Unmute => {
            let streams = streams_of(player, &ask(STREAMS));
            player.mute(&streams, what == OnPlayer::Mute)
        }
        OnPlayer::Quit => player.quit(),
    }
}

/// Whether nobody hears it, although it plays.
fn muted(player: &Player) -> bool {
    let first = streams_of(player, &ask(STREAMS)).into_iter().next();
    first.is_some_and(|id| is_muted(&ask(&format!("wpctl get-volume {id}"))))
}

impl Air {
    pub fn on(&self) -> Option<OnAir> {
        // It may have ended while nobody looked.
        if !self.looked_at.now() {
            return None;
        }
        let now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.as_ref().map(|(_, on_air)| on_air.clone())
    }

    /// A button beside it. It goes to the player that the line was about.
    pub fn press(&self, what: OnPlayer) {
        let player = {
            let now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
            now.as_ref().map(|(player, _)| player.clone())
        };
        if let Some(player) = player {
            ask(&command_for(&player, what));
            self.pressed.notify_all();
        }
    }

    pub fn watch(&self) {
        loop {
            self.looked_at.wait();
            let printed = ask(LIST);
            // Which windows are open only matters when something is on.
            let on = match printed.trim().is_empty() {
                true => None,
                false => unseen(&printed, &ask(&list_command())),
            };
            let on = on.map(|(player, line)| {
                let muted = muted(&player);
                (player, OnAir { muted, ..line })
            });
            let every = match on {
                Some(_) => WHILE_ON,
                None => ELSE,
            };
            let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
            *now = on;
            let waited = self.pressed.wait_timeout(now, every);
            drop(waited.unwrap_or_else(PoisonError::into_inner));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_goes_to_the_player_on_the_line() {
        let player = Player {
            bus: "rhythmbox".into(),
            ..Player::default()
        };
        for (what, ends) in [
            (OnPlayer::Pause, "-p rhythmbox pause"),
            (OnPlayer::GoOn, "-p rhythmbox play"),
            (OnPlayer::Next, "-p rhythmbox next"),
            (OnPlayer::Quit, "org.mpris.MediaPlayer2.Quit"),
        ] {
            let command = command_for(&player, what);
            assert!(command.ends_with(ends), "{command}");
            assert!(command.contains("rhythmbox"), "{command}");
        }
        let air = Air::default();
        assert!(air.on().is_none());
        // Nothing on, nothing to press.
        air.press(OnPlayer::Quit);
    }
}
