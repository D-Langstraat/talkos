//! Paco's spoken voice.
//!
//! Off until asked for, because most people read faster. The text is always
//! there first; speech follows in the background, says the short version, and
//! stops at once when told to.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::gate::Gate;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::settings::VoiceSettings;
use crate::core::tts::openai_backend::{CloudVoice, Speakers, Trouble, HOST, MODEL};

/// About fifteen seconds of speech.
const LONGEST: usize = 220;
/// After no internet, the voice here talks for this long before another try.
const REST: Duration = Duration::from_secs(120);

/// How the cloud voice is doing.
#[derive(Default)]
struct Health {
    /// What went wrong, until someone was told.
    trouble: Option<Trouble>,
    /// The user knows already.
    told: bool,
    /// Nobody asks it for anything until then.
    rests: Option<Rest>,
}

#[derive(Clone, Copy, PartialEq)]
enum Rest {
    Until(Instant),
    UntilTurnedOn,
}

#[derive(Default)]
pub struct Speaker {
    speaking: Option<Child>,
    /// Set to stop what the cloud voice is saying.
    stop: Arc<AtomicBool>,
    health: Arc<Mutex<Health>>,
}

impl Speaker {
    /// Start saying something, in place of whatever was being said.
    pub fn say(&mut self, text: &str, settings: &VoiceSettings) -> Result<(), String> {
        self.hush();
        self.speaking = Some(say_here(text, settings)?);
        Ok(())
    }

    /// The same with the cloud voice. When that doesn't work, the voice here
    /// says it.
    pub fn say_with(
        &mut self,
        cloud: CloudVoice,
        gate: &Gate,
        text: &str,
        settings: &VoiceSettings,
    ) -> Result<(), String> {
        let resting = match self.health().rests {
            Some(Rest::Until(time)) => Instant::now() < time,
            Some(Rest::UntilTurnedOn) => true,
            None => false,
        };
        if resting {
            return self.say(text, settings);
        }
        self.hush();
        self.stop = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&self.stop);
        let health = Arc::clone(&self.health);
        let (gate, text, settings) = (gate.clone(), text.to_string(), settings.clone());
        std::thread::spawn(move || {
            let mut heard = false;
            let done = aloud(&cloud, &gate, &text, &stop, &mut heard);
            let mut health = health.lock().unwrap_or_else(|e| e.into_inner());
            match done {
                Ok(()) => *health = Health::default(),
                Err(Trouble::Stopped) => {}
                Err(trouble) => {
                    health.rests = Some(if trouble.stays() {
                        Rest::UntilTurnedOn
                    } else {
                        Rest::Until(Instant::now() + REST)
                    });
                    let first = !health.told;
                    health.told = true;
                    if first {
                        health.trouble = Some(trouble);
                    }
                    drop(health);
                    // Half a sentence twice is worse than half a sentence.
                    if !heard {
                        let start = "My cloud voice isn't answering, so you get this one. ";
                        let text = format!("{}{text}", if first { start } else { "" });
                        if let Ok(child) = say_here(&text, &settings) {
                            wait_for(child, &stop);
                        }
                    }
                }
            }
        });
        Ok(())
    }

    fn health(&self) -> std::sync::MutexGuard<'_, Health> {
        self.health.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What went wrong with the cloud voice, once.
    pub fn trouble(&self) -> Option<Trouble> {
        self.health().trouble.take()
    }

    /// Say something with the cloud voice and wait for how it went.
    pub fn try_out(&mut self, cloud: &CloudVoice, gate: &Gate, text: &str) -> Result<(), Trouble> {
        self.hush();
        self.stop = Arc::new(AtomicBool::new(false));
        aloud(cloud, gate, text, &self.stop, &mut false)?;
        *self.health() = Health::default();
        Ok(())
    }

    /// Stop in the middle of a word.
    pub fn hush(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(child) = self.speaking.take() {
            silence(child);
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.hush();
    }
}

/// Written to the ledger, sent, and played as it comes.
fn aloud(
    cloud: &CloudVoice,
    gate: &Gate,
    text: &str,
    stop: &AtomicBool,
    heard: &mut bool,
) -> Result<(), Trouble> {
    let (text, permit) = gate.aloud(HOST, MODEL, text).map_err(Trouble::Other)?;
    let go_on = || !stop.load(Ordering::Relaxed);
    let mut speakers: Option<Speakers> = None;
    cloud.read_aloud(&permit, &text, &mut |sound| {
        if !go_on() {
            return false;
        }
        if !sound.is_empty() {
            // Without speakers there is nothing to hear, and it still counts
            // as an answer.
            if speakers.is_none() {
                speakers = Speakers::open();
            }
            if let Some(speakers) = speakers.as_mut() {
                *heard |= speakers.play(sound);
            }
        }
        true
    })?;
    if let Some(speakers) = speakers {
        speakers.finish(go_on);
    }
    Ok(())
}

/// Start the best voice on this computer.
fn say_here(text: &str, settings: &VoiceSettings) -> Result<Child, String> {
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
    bash.spawn().map_err(|e| e.to_string())
}

fn wait_for(mut child: Child, stop: &AtomicBool) {
    while matches!(child.try_wait(), Ok(None)) {
        if stop.load(Ordering::Relaxed) {
            return silence(child);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn silence(mut child: Child) {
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
    let said = said.replace("°F", " degrees").replace("°C", " degrees");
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
