//! Paco's spoken voice.
//!
//! Off until asked for, because most people read faster. The text is always
//! there first; speech follows in the background, says the short version, and
//! stops at once when told to.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::settings::VoiceSettings;

/// About fifteen seconds of speech.
const LONGEST: usize = 220;

#[derive(Default)]
pub struct Speaker {
    speaking: Option<Child>,
}

impl Speaker {
    /// Start saying something, in place of whatever was being said.
    pub fn say(&mut self, text: &str, settings: &VoiceSettings) -> Result<(), String> {
        self.hush();
        let command = command(settings).ok_or(
            "There's no voice on this computer. Ubuntu's comes with: sudo apt install speech-dispatcher",
        )?;
        let mut bash = Command::new("bash");
        // The text goes in as an argument and is never part of the script.
        bash.args([
            "--noprofile",
            "--norc",
            "-c",
            &command,
            "talkos-voice",
            text,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut bash, 0);
        self.speaking = Some(bash.spawn().map_err(|e| e.to_string())?);
        Ok(())
    }

    /// Stop in the middle of a word.
    pub fn hush(&mut self) {
        let Some(mut child) = self.speaking.take() else {
            return;
        };
        if matches!(child.try_wait(), Ok(None)) {
            // SAFETY: plain system call. The child leads its own group and has
            // not been waited for, so the id still belongs to it.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGTERM);
            }
            // Speech Dispatcher does the talking in a process of its own.
            if let Some(spd) = program("spd-say") {
                let _ = Command::new(spd).arg("--cancel").status();
            }
        }
        let _ = child.wait();
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.hush();
    }
}

/// The best voice there is: the user's own Piper voice, Ubuntu's speech
/// service, or the plain eSpeak one.
fn command(settings: &VoiceSettings) -> Option<String> {
    if !settings.piper_voice.is_empty() {
        if let Some(piper) = program("piper") {
            return Some(format!(
                "printf %s \"$1\" | {} --model {} --output_file - | {}",
                quote(&piper.display().to_string()),
                quote(
                    &crate::core::paths::expand_home(&settings.piper_voice)
                        .display()
                        .to_string()
                ),
                if program("pw-play").is_some() {
                    "pw-play -"
                } else {
                    "aplay -q -"
                },
            ));
        }
    }
    if program("spd-say").is_some() {
        return Some("exec spd-say --wait -- \"$1\"".into());
    }
    let espeak = program("espeak-ng").or_else(|| program("espeak"))?;
    Some(format!(
        "exec {} -- \"$1\"",
        quote(&espeak.display().to_string())
    ))
}

fn program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// What is said out loud: the first sentence or two, and never code or output.
pub fn out_loud(reply: &Reply) -> String {
    let text = reply.text.split("```").next().unwrap_or_default();
    let mut said = String::new();
    for sentence in text.split_inclusive(['.', '?', '!', '\n']) {
        if !said.is_empty() && said.len() + sentence.len() > LONGEST {
            break;
        }
        said.push_str(sentence);
    }
    let said: String = said.chars().filter(|c| !"*_`#".contains(*c)).collect();
    crate::core::text::shorten(said.trim(), LONGEST * 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_the_short_version() {
        let long = "First point. ".repeat(40);
        let said = out_loud(&Reply::say(long));
        assert!(said.len() <= LONGEST, "{}", said.len());
        let code = Reply::say("Use this:\n```\nrm -rf x\n```");
        assert_eq!(out_loud(&code), "Use this:");
        assert_eq!(
            out_loud(&Reply::say("**Done.**").details("long output")),
            "Done."
        );
    }

    #[test]
    fn hushing_silence_is_fine() {
        Speaker::default().hush();
    }
}
