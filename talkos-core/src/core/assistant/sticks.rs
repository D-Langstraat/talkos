//! Sticks and drives, taken out safely: "eject the usb".

use std::path::PathBuf;

use super::engine::Assistant;
use super::reply::Reply;
use crate::core::exec::plan::quote;

/// The name of the drive, or nothing when only "the stick" was said.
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
            [] if there.is_empty() => Reply::say("There's no stick or drive connected."),
            [] => Reply::sorry(format!("I see no drive called {said}.")),
            [one] => {
                let name = name(one);
                let done =
                    self.run_quietly(&format!("gio mount -e {}", quote(&one.to_string_lossy())));
                match done.success() {
                    true => Reply::say(format!("You can take \"{name}\" out now.")),
                    false => Reply::sorry(format!(
                        "\"{name}\" is still in use. Close what you opened from it, and ask me again."
                    ))
                    .details(done.stderr),
                }
            }
            several => {
                let mut reply = Reply::ask_back("Which one?");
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
