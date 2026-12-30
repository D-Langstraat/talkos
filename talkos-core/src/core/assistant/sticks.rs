// ============================================================================
// File: talkos-core/src/core/assistant/sticks.rs
// Module: Sticks and Drives (taking them out)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Takes sticks and drives out safely: "eject the usb".
//
//   - How: `gio mount -e` writes what is still on its way and lets go of the
//     drive, like the button in the file manager.
//   - Which one: with no name said, any drive that is connected fits. When
//     several fit, the reply asks.
//   - Folders of the network and of a virtual machine's host are no sticks,
//     and are left out.
// ============================================================================

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::t;
use std::path::PathBuf;

/// Returns the name of the drive that should come out. The name is empty when
/// only "the stick" was said. Returns None when it is about something else.
pub(super) fn understand(text: &str) -> Option<String> {
    let low = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let low = low.trim_end_matches(" please").trim_end_matches(" safely");
    const START: &[&str] = &[
        "eject ",
        "unmount ",
        "safely remove ",
        "unplug ",
        "disconnect ",
        "remove ",
        "take out ",
    ];
    const DRIVE: &[&str] = &[
        "usb", "stick", "drive", "disk", "disc", "flash", "thumb", "sd", "card", "dvd", "cd",
        "external", "hard",
    ];
    let rest = START.iter().find_map(|start| low.strip_prefix(start))?;
    let words: Vec<&str> = rest.split_whitespace().collect();
    // "Remove" and "disconnect" are said of many things, so with those a word
    // for a drive has to follow.
    let certain =
        low.starts_with("eject ") || low.starts_with("unmount ") || low.starts_with("safely ");
    let names_a_drive = words.iter().any(|w| DRIVE.contains(w));
    if words.len() > 5 || !certain && !names_a_drive {
        return None;
    }
    let small = ["the", "my", "this", "that", "a"];
    let name: Vec<&str> = words
        .into_iter()
        .filter(|w| !DRIVE.contains(w) && !small.contains(w))
        .collect();
    Some(name.join(" "))
}

impl Assistant {
    /// Takes out the drive whose name has `said` in it, and says whether that
    /// worked. An empty `said` fits every drive.
    pub(super) fn take_out(&mut self, said: &str) -> Reply {
        let there: Vec<PathBuf> = (self.parts.drives)()
            .into_iter()
            .filter(|place| !place.ends_with("gvfs") && !place.ends_with("hgfs"))
            .collect();
        let name = |place: &PathBuf| {
            place
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        let fitting: Vec<&PathBuf> = there
            .iter()
            .filter(|place| name(place).to_lowercase().contains(said))
            .collect();
        match fitting.as_slice() {
            [] if there.is_empty() => Reply::say(t!("sticks.theres_no_stick_or_drive_connected")),
            [] => Reply::sorry(t!("sticks.i_see_no_drive_called", said = said)),
            [one] => {
                let name = name(one);
                let done =
                    self.run_quietly(&format!("gio mount -e {}", quote(&one.to_string_lossy())));
                // Some drives complain about something after it, and what
                // counts is whether it is still there.
                let is_out = || !(self.parts.drives)().contains(one);
                match done.success() || is_out() {
                    true => Reply::say(t!("sticks.you_can_take_out_now", name = name)),
                    false => Reply::sorry(t!("sticks.is_still_in_use_close_what", name = name))
                        .details(done.stderr),
                }
            }
            several => {
                let mut reply = Reply::ask_back(t!("sticks.which_one"));
                for place in several {
                    reply = reply.choice(name(place), format!("eject {}", name(place)));
                }
                reply
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Drives are understood with and without a name, and removing other things
    /// is not taken for this.
    #[test]
    fn a_stick_is_taken_out_and_nothing_else() {
        for (said, name) in [
            ("eject the usb", ""),
            ("safely remove my usb drive", ""),
            ("eject Blue Stick", "blue"),
            ("take out the sd card", ""),
        ] {
            assert_eq!(understand(said).as_deref(), Some(name), "{said}");
        }
        for said in [
            "remove the clock",
            "disconnect wifi",
            "remove bread from my list",
        ] {
            assert_eq!(understand(said), None, "{said}");
        }
    }
}

// END OF FILE
