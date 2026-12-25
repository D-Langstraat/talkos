//! Everything that can be set, for the menu behind the time.
//!
//! A choice here is a sentence that does the same when it is typed. So the
//! menu and asking are one thing and can't drift apart, and a test says every
//! one of these sentences and looks whether the menu shows it.

use crate::core::lang;
use crate::t;
use serde::{Deserialize, Serialize};

use super::commands::{keep_in_words, See};
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::settings::{AiMode, BringsUp, Housekeeping, Keep, Showing, Typos};
use crate::core::theme::{self, Theme};

/// What the menu shows, read at the moment it opens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    /// The computer itself: network, sound, notifications and power. In sight
    /// as soon as the menu opens.
    #[serde(default)]
    pub computer: Vec<Row>,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub label: String,
    pub kind: Kind,
    pub choices: Vec<Choice>,
    /// How it is now. `None` when that is none of the choices.
    pub now: Option<usize>,
    /// A small button in front of it, like "Mute" for a slider.
    #[serde(default)]
    pub beside: Option<Choice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Off is the first choice and on the second.
    Switch,
    /// One of a few.
    Pick,
    /// From little to much.
    Slide,
    /// Leads to a question or a list of its own.
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    /// The same thing in words.
    pub say: String,
}

/// How many commands the slider can keep. Any other number by asking.
const AMOUNTS: &[u32] = &[1, 10, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 50_000];

fn row(label: &str, kind: Kind, choices: &[(&str, &str)], now: Option<usize>) -> Row {
    Row {
        label: label.to_string(),
        kind,
        choices: choices
            .iter()
            .map(|(label, say)| Choice {
                label: (*label).to_string(),
                say: (*say).to_string(),
            })
            .collect(),
        now,
        beside: None,
    }
}

fn switch(label: &str, off: &str, on: &str, now: bool) -> Row {
    let choices = [(t!("menu.off"), off), (t!("menu.on"), on)];
    row(label, Kind::Switch, &choices, Some(usize::from(now)))
}

fn pick(label: &str, choices: &[(&str, &str)], now: Option<usize>) -> Row {
    row(label, Kind::Pick, choices, now)
}

fn commands_to_keep(keep: Keep) -> Row {
    let mut amounts: Vec<Keep> = AMOUNTS.iter().copied().map(Keep::Newest).collect();
    amounts.push(Keep::NoLimit);
    // One that was asked for by its number has its own place in between.
    if !amounts.contains(&keep) {
        amounts.push(keep);
        amounts.sort_by_key(|keep| match keep {
            Keep::Newest(most) => *most,
            Keep::NoLimit => u32::MAX,
        });
    }
    Row {
        label: t!("menu.commands_to_keep").to_string(),
        kind: Kind::Slide,
        now: amounts.iter().position(|one| *one == keep),
        choices: amounts
            .into_iter()
            .map(|keep| Choice {
                label: match keep {
                    Keep::Newest(most) => most.to_string(),
                    Keep::NoLimit => t!("menu.no_limit").to_string(),
                },
                say: keep_in_words(keep),
            })
            .collect(),
        beside: None,
    }
}

/// Every five percent, and where it is now.
fn percents(label: &str, now: Option<u8>, say: impl Fn(u8) -> String) -> Row {
    let mut steps: Vec<u8> = (0..=20).map(|step| step * 5).collect();
    if let Some(now) = now.filter(|now| !steps.contains(now)) {
        steps.push(now);
        steps.sort_unstable();
    }
    Row {
        label: label.to_string(),
        kind: Kind::Slide,
        now: now.and_then(|now| steps.iter().position(|one| *one == now)),
        choices: steps
            .into_iter()
            .map(|percent| Choice {
                label: format!("{percent}%"),
                say: say(percent),
            })
            .collect(),
        beside: None,
    }
}

fn his_volume(now: u8) -> Row {
    percents(t!("menu.volume_of_his_voice"), Some(now), |percent| {
        format!("set your voice to {percent}%")
    })
}

/// The network in a few words, from what NetworkManager lists: type, state
/// and name on each line, and how far it reaches on the last.
fn network_in_words(listed: &str) -> String {
    let (devices, reaches) = listed.split_once("==").unwrap_or((listed, ""));
    let on = devices.lines().find_map(|line| {
        let (kind, rest) = line.split_once(':')?;
        let (state, name) = rest.split_once(':')?;
        let real = ["ethernet", "wifi", "gsm"].contains(&kind);
        (real && state.starts_with("connected")).then(|| match kind {
            "wifi" => name.replace("\\:", ":"),
            "gsm" => t!("menu.mobile").to_string(),
            _ => t!("menu.by_cable").to_string(),
        })
    });
    match (on, reaches.trim()) {
        (None, _) => t!("menu.not_connected").to_string(),
        (Some(name), "none" | "limited") => t!("menu.no_internet", name = name),
        (Some(name), "portal") => t!("menu.sign_in_first", name = name),
        (Some(name), _) => t!("menu.connected", name = name),
    }
}

/// "83" and "Discharging", from the battery that a computer may not have.
fn battery_in_words(listed: &str) -> Option<String> {
    let percent = listed.lines().next()?.trim().parse::<u8>().ok()?;
    let charging = listed
        .lines()
        .nth(1)
        .is_some_and(|how| how.trim() == "Charging");
    Some(match charging {
        true => t!("menu.power_and_charging", percent = percent),
        false => t!("menu.power_and_battery", percent = percent),
    })
}

/// Where the window is, from what the desktop part keeps.
struct Window {
    side: Option<usize>,
    /// Of the height, or of the width at a side.
    share: Option<f64>,
    above: bool,
}

const SIDES: &[(&str, &str, &str)] = &[
    ("top", "menu.top", "snap to the top"),
    ("left", "menu.left", "snap to the left"),
    ("right", "menu.right", "snap to the right"),
    ("bottom", "menu.bottom", "snap to the bottom"),
    ("free", "menu.free", "unsnap"),
];

const SIZES: [(&str, &str); 3] = [
    ("menu.slim", "make this window a slim line"),
    ("menu.60", "make this window 60% of the screen"),
    ("menu.large", "make this window 90% of the screen"),
];

impl Window {
    fn read(kept: &str) -> Self {
        let value = |key: &str| {
            kept.lines().find_map(|line| {
                let (name, value) = line.strip_prefix("org.talkos.desktop ")?.split_once(' ')?;
                (name == key).then(|| value.trim().trim_matches('\'').to_string())
            })
        };
        let side = value("window-place").unwrap_or_default();
        let share = match side.as_str() {
            "left" | "right" => "width-share",
            _ => "height-share",
        };
        Self {
            side: SIDES.iter().position(|(name, _, _)| *name == side),
            share: value(share).and_then(|share| share.parse().ok()),
            above: value("window-above").as_deref() == Some("true"),
        }
    }

    fn size(&self) -> Option<usize> {
        match self.share? {
            share if share < 0.12 => Some(0),
            share if (0.57..0.63).contains(&share) => Some(1),
            share if share > 0.8 => Some(2),
            _ => None,
        }
    }

    fn section(&self) -> Section {
        let sides: Vec<(&str, &str)> = SIDES
            .iter()
            .map(|(_, name, say)| (lang::text(name), *say))
            .collect();
        let layouts = [
            (t!("menu.top"), "use the top layout"),
            (t!("menu.left"), "use the side layout"),
        ];
        let mut rows = vec![
            pick(t!("menu.layout"), &layouts, None),
            pick(t!("menu.place"), &sides, self.side),
        ];
        // A loose one is as big as it was pulled.
        if self.side.is_some_and(|side| SIDES[side].0 != "free") {
            let sizes = SIZES.map(|(name, say)| (lang::text(name), say));
            rows.push(pick(t!("menu.size"), &sizes, self.size()));
        }
        rows.push(switch(
            t!("menu.in_front_of_other_windows"),
            "don't stay on top",
            "stay on top",
            self.above,
        ));
        section(t!("menu.this_window"), rows)
    }
}

fn section(title: &str, rows: Vec<Row>) -> Section {
    Section {
        title: title.to_string(),
        rows,
    }
}

impl Assistant {
    /// What people look for in the corner of a screen.
    fn the_computer(&self) -> Vec<Row> {
        let read = self.look_up(
            "nmcli -t -f TYPE,STATE,CONNECTION device 2>/dev/null; echo ==; \
             nmcli -t -f CONNECTIVITY general 2>/dev/null",
        );
        let network = network_in_words(&read.stdout);
        let wireless = read.stdout.lines().any(|line| line.starts_with("wifi:"));
        let page = if wireless {
            "open wifi settings"
        } else {
            "open network settings"
        };
        let read = self.look_up("wpctl get-volume @DEFAULT_AUDIO_SINK@");
        let volume = read
            .stdout
            .split_whitespace()
            .find_map(|word| word.parse::<f64>().ok())
            .filter(|_| read.success());
        let muted = read.stdout.contains("MUTED");
        let banners = self.look_up("gsettings get org.gnome.desktop.notifications show-banners");
        let battery = self.look_up(
            "cat /sys/class/power_supply/BAT*/capacity /sys/class/power_supply/BAT*/status 2>/dev/null",
        );
        let power = battery_in_words(&battery.stdout);
        let mut rows = vec![row(
            t!("menu.network"),
            Kind::Link,
            &[(network.as_str(), page)],
            None,
        )];
        if let Some(volume) = volume {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let percent = (volume * 100.0).round().clamp(0.0, 100.0) as u8;
            let label = match muted {
                true => t!("menu.sound_is_off"),
                false => t!("menu.sound"),
            };
            let mut sound = percents(label, Some(percent), |percent| {
                format!("set the volume to {percent}%")
            });
            sound.beside = Some(match muted {
                true => Choice {
                    label: t!("menu.unmute").to_string(),
                    say: "unmute".to_string(),
                },
                false => Choice {
                    label: t!("menu.mute").to_string(),
                    say: "mute".to_string(),
                },
            });
            rows.push(sound);
        }
        rows.push(switch(
            t!("menu.notifications"),
            "turn on do not disturb",
            "turn off do not disturb",
            banners.stdout.trim() != "false",
        ));
        rows.push(pick(
            power.as_deref().unwrap_or(t!("menu.power")),
            &[
                (t!("menu.lock"), "lock the screen"),
                (t!("menu.sleep"), "sleep"),
                (t!("menu.log_out"), "log out"),
                (t!("menu.restart"), "restart the computer"),
                (t!("menu.shut_down"), "shut down the computer"),
            ],
            None,
        ));
        rows
    }

    pub fn menu(&self) -> Menu {
        let set = &self.settings;
        let sees = match self.how_it_sees_the_terminal() {
            None => None,
            Some(See::Always) => Some(0),
            Some(See::ThisTime) => Some(1),
            Some(See::Never) => Some(2),
        };
        let terminal = vec![
            pick(
                t!("menu.paco_can_see_it"),
                &[
                    (t!("menu.always"), "always watch my terminal"),
                    (t!("menu.just_this_time"), "see my terminal just this time"),
                    (t!("menu.never"), "never look at my terminal"),
                ],
                sees,
            ),
            commands_to_keep(set.terminal.keep),
            pick(
                t!("menu.typos_in_commands"),
                &[
                    (t!("menu.ask_first"), "always ask before you fix a typo"),
                    (
                        t!("menu.ask_before_changes"),
                        "ask about a typo only before changes",
                    ),
                    (t!("menu.just_fix"), "fix my typos without asking"),
                ],
                Some(match set.commands.typos {
                    Typos::Ask => 0,
                    Typos::Looks => 1,
                    Typos::Always => 2,
                }),
            ),
        ];
        let mut free = vec![
            switch(
                t!("menu.change_files_and_settings"),
                "ask before you change things",
                "always approve changes",
                set.commands.approved.changes,
            ),
            switch(
                t!("menu.delete_with_a_way_back"),
                "ask before you delete",
                "always approve deletes",
                set.commands.approved.deletes,
            ),
            switch(
                t!("menu.what_cant_come_back"),
                "ask before what can't come back",
                "always approve what can't come back",
                set.commands.approved.for_good,
            ),
        ];
        // Where he thinks and where he speaks are two things that look alike,
        // so they stand together and say it in the same words.
        let paco = vec![
            pick(
                t!("menu.he_thinks"),
                &[
                    (t!("menu.on_this_computer"), "local only"),
                    (t!("menu.here_first"), "local first"),
                    (t!("menu.in_the_cloud"), "use the cloud"),
                ],
                Some(match self.status().mode {
                    AiMode::Local => 0,
                    AiMode::Auto => 1,
                    AiMode::Cloud => 2,
                }),
            ),
            pick(
                t!("menu.he_speaks"),
                &[
                    (t!("menu.on_this_computer"), "use the local voice"),
                    (t!("menu.in_the_cloud"), "use the cloud voice"),
                ],
                Some(usize::from(set.voice.cloud)),
            ),
            his_volume(set.voice.volume),
            switch(
                t!("menu.paco_speaks_out_loud"),
                "be quiet",
                "speak out loud",
                set.voice.speak,
            ),
            switch(
                t!("menu.microphone"),
                "microphone off",
                "microphone on",
                set.voice.listen,
            ),
        ];
        let folders = &set.files.indexed_folders;
        let inside = match folders.as_slice() {
            [] => (t!("menu.no_folders_yet"), "read my documents folder"),
            [one] => (one.as_str(), "which folders do you read"),
            _ => (
                t!("menu.the_folders_you_chose"),
                "which folders do you read",
            ),
        };
        let known = vec![
            row(
                t!("menu.what_do_you_know_about_me"),
                Kind::Link,
                &[(t!("menu.show_it"), "what do you know about me")],
                None,
            ),
            row(t!("menu.inside_your_files"), Kind::Link, &[inside], None),
            switch(
                t!("menu.the_window_in_front_when_you"),
                "don't look at my screen",
                "look at my screen when I ask",
                set.screen.look,
            ),
        ];
        let look = Theme::load();
        let looks: Vec<(String, String)> = theme::names()
            .iter()
            .map(|name| {
                let say = format!("use the {} look", name.to_lowercase());
                (name.to_string(), say)
            })
            .collect();
        let looks: Vec<(&str, &str)> = looks
            .iter()
            .map(|(name, say)| (name.as_str(), say.as_str()))
            .collect();
        let at = theme::names().iter().position(|name| *name == look.name);
        const SIZES: [(f32, &str, &str); 5] = [
            (0.85, "85%", "smart terminal text size 85%"),
            (1.0, "100%", "smart terminal text size 100%"),
            (1.15, "115%", "smart terminal text size 115%"),
            (1.3, "130%", "smart terminal text size 130%"),
            (1.6, "160%", "smart terminal text size 160%"),
        ];
        let sizes = SIZES.map(|(_, label, say)| (label, say));
        let size = SIZES
            .iter()
            .position(|(s, _, _)| (s - look.size).abs() < 0.01);
        let looks = vec![
            pick(t!("menu.colors"), &looks, at),
            pick(t!("menu.size"), &sizes, size),
        ];
        let mut talk = vec![
            pick(
                t!("menu.newest"),
                &[
                    (t!("menu.on_top"), "newest at the top"),
                    (t!("menu.at_the_bottom"), "newest at the bottom"),
                ],
                Some(usize::from(set.window.newest_at_bottom)),
            ),
            switch(
                t!("menu.mic_button"),
                "hide the mic button",
                "show the mic button",
                set.window.mic_button,
            ),
            pick(
                t!("menu.show_the_commands_behind_it"),
                &[
                    (t!("menu.when_i_ask"), "show the commands when i ask"),
                    (t!("menu.always"), "always show the commands"),
                    (t!("menu.never"), "never show the commands"),
                ],
                Some(match set.commands.show {
                    Showing::Asked => 0,
                    Showing::Always => 1,
                    Showing::Never => 2,
                }),
            ),
        ];
        talk.push(pick(
            t!("menu.paco_brings_things_up"),
            &[
                (t!("menu.when_i_ask"), "only bring things up when I ask"),
                (t!("menu.what_matters"), "only bring up what matters"),
                (t!("menu.everything"), "bring up everything you notice"),
            ],
            Some(match set.paco.brings_up {
                BringsUp::WhenAsked => 0,
                BringsUp::WhatMatters => 1,
                BringsUp::Everything => 2,
            }),
        ));
        free.push(pick(
            t!("menu.update_and_clean_up"),
            &[
                (t!("menu.never"), "stop updating my computer by yourself"),
                (
                    t!("menu.ask_me_each_time"),
                    "ask me before you update my computer by yourself",
                ),
                (
                    t!("menu.when_im_away"),
                    "take care of my computer when I'm away",
                ),
            ],
            Some(match set.paco.housekeeping {
                Housekeeping::Off => 0,
                Housekeeping::AskFirst => 1,
                Housekeeping::EveryDay => 2,
            }),
        ));
        let snapshots = self.snapshot_state();
        if snapshots.helper {
            free.push(pick(
                t!("menu.snapshots"),
                &[
                    (t!("menu.never"), "stop making snapshots before updates"),
                    (
                        t!("menu.before_every_update"),
                        "make a snapshot before every update",
                    ),
                ],
                Some(usize::from(snapshots.on)),
            ));
        }
        let kept = self.look_up("gsettings list-recursively org.talkos.desktop 2>/dev/null");
        Menu {
            computer: self.the_computer(),
            sections: vec![
                section(t!("menu.your_terminal"), terminal),
                section(t!("menu.look"), looks),
                section(t!("menu.without_asking_first"), free),
                section(t!("menu.what_paco_knows"), known),
                section(t!("menu.paco"), paco),
                Window::read(&kept.stdout).section(),
                section(t!("menu.the_conversation"), talk),
            ],
        }
    }

    /// Picked in the menu. It is no part of the chat, and does the same as
    /// saying it there.
    pub fn picked_in_the_menu(
        &mut self,
        session: &mut Session,
        say: &str,
        progress: OnProgress,
    ) -> Reply {
        self.by_menu = true;
        let reply = self.handle(session, say, progress);
        self.by_menu = false;
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_where_the_window_is() {
        let at = Window::read(
            "org.talkos.desktop window-place 'top'\n\
             org.talkos.desktop height-share 0.59999999999999998\n\
             org.talkos.desktop width-share 0.5\n\
             org.talkos.desktop window-above false\n",
        );
        assert_eq!((at.side, at.size(), at.above), (Some(0), Some(1), false));
        // Pulled to somewhere in between, which is none of the three.
        let pulled = Window::read(
            "org.talkos.desktop window-place 'left'\norg.talkos.desktop width-share 0.4\n",
        );
        assert_eq!((pulled.side, pulled.size()), (Some(1), None));
        // Without the desktop part there is nothing to show as set.
        assert_eq!(Window::read("").side, None);
    }

    #[test]
    fn the_network_and_the_battery_in_a_few_words() {
        for (listed, says) in [
            (
                "wifi:connected:Orchard\nloopback:connected (externally):lo\n==\nfull\n",
                "Orchard",
            ),
            (
                "ethernet:connected:Wired connection 1\n==\nlimited\n",
                "Cable, no internet",
            ),
            ("wifi:disconnected:\n==\nnone\n", "Not connected"),
            ("", "Not connected"),
        ] {
            assert_eq!(network_in_words(listed), says, "{listed}");
        }
        assert_eq!(battery_in_words(""), None);
        let says = battery_in_words("83\nDischarging\n").unwrap();
        assert!(says.contains("83%") && !says.contains("charging"), "{says}");
    }

    #[test]
    fn any_number_of_commands_has_its_place_on_the_slider() {
        for keep in [Keep::Newest(500), Keep::Newest(730), Keep::NoLimit] {
            let row = commands_to_keep(keep);
            let now = &row.choices[row.now.unwrap()];
            assert_eq!(now.say, keep_in_words(keep));
        }
    }
}
