//! Paco's spoken voice.
//!
//! Off until asked for, because most people read faster. The text is always
//! there first; speech follows in the background, says the short version, and
//! stops at once when told to.

use crate::t;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::gate::Gate;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::settings::VoiceSettings;
use crate::core::tts::loudness::{Volume, USUAL};
use crate::core::tts::openai_backend::{CloudVoice, Speakers, Trouble, HOST, MODEL, RATE};

/// About fifteen seconds of speech.
const LONGEST: usize = 220;
/// After no internet, the voice here talks for this long before another try.
const REST: Duration = Duration::from_secs(120);
/// "Louder" is about the voice for this long after it was heard.
const JUST_NOW: Duration = Duration::from_secs(30);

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

/// Whether he talks, and until when he did.
#[derive(Default)]
struct Heard {
    now: AtomicBool,
    until: Mutex<Option<Instant>>,
}

impl Heard {
    fn begins(&self) {
        self.now.store(true, Ordering::Relaxed);
    }

    fn ends(&self) {
        self.now.store(false, Ordering::Relaxed);
        *self.until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// What the cloud voice read for trying out its volume, by voice and words.
/// The same two words aren't paid for again.
type Clips = Arc<Mutex<HashMap<(String, String), Vec<u8>>>>;

#[derive(Default)]
pub struct Speaker {
    /// Set to stop what is being said.
    stop: Arc<AtomicBool>,
    health: Arc<Mutex<Health>>,
    volume: Arc<Volume>,
    heard: Arc<Heard>,
    clips: Clips,
}

impl Speaker {
    /// A word or two at the volume that was just set, to hear how loud it is.
    pub fn test(
        &mut self,
        cloud: Option<CloudVoice>,
        gate: &Gate,
        text: &str,
        settings: &VoiceSettings,
    ) -> Result<(), String> {
        let Some(cloud) = cloud else {
            return self.say(text, settings);
        };
        let name = (cloud.voice.clone(), text.to_string());
        let clips = Arc::clone(&self.clips);
        let kept = clips
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&name)
            .cloned();
        let Some(clip) = kept else {
            return self.say_with(cloud, gate, text, settings, Some((clips, name)));
        };
        self.hush();
        self.stop = Arc::new(AtomicBool::new(false));
        self.volume.set(settings.volume);
        let (stop, volume) = (Arc::clone(&self.stop), Arc::clone(&self.volume));
        let heard = Arc::clone(&self.heard);
        heard.begins();
        std::thread::spawn(move || {
            if let Some(mut speakers) = Speakers::open(RATE, volume) {
                speakers.play(&clip);
                speakers.finish(|| !stop.load(Ordering::Relaxed));
            }
            heard.ends();
        });
        Ok(())
    }

    /// Start saying something, in place of whatever was being said.
    pub fn say(&mut self, text: &str, settings: &VoiceSettings) -> Result<(), String> {
        self.hush();
        let voice = Here::best(settings).ok_or(NO_VOICE)?;
        self.stop = Arc::new(AtomicBool::new(false));
        self.volume.set(settings.volume);
        let (stop, volume) = (Arc::clone(&self.stop), Arc::clone(&self.volume));
        let (heard, text) = (Arc::clone(&self.heard), text.to_string());
        heard.begins();
        std::thread::spawn(move || {
            voice.say(&text, &volume, &stop);
            heard.ends();
        });
        Ok(())
    }

    /// The volume of his voice. Heard at once, also in the middle of a word.
    pub fn set_volume(&self, percent: u8) {
        self.volume.set(percent);
    }

    /// He talks, or did a moment ago.
    pub fn was_just_heard(&self) -> bool {
        let until = *self.heard.until.lock().unwrap_or_else(|e| e.into_inner());
        self.heard.now.load(Ordering::Relaxed)
            || until.is_some_and(|until| until.elapsed() < JUST_NOW)
    }

    /// The same with the cloud voice. When that doesn't work, the voice here
    /// says it.
    pub fn say_with(
        &mut self,
        cloud: CloudVoice,
        gate: &Gate,
        text: &str,
        settings: &VoiceSettings,
        keep: Option<(Clips, (String, String))>,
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
        self.volume.set(settings.volume);
        let (volume, talks) = (Arc::clone(&self.volume), Arc::clone(&self.heard));
        let (gate, text, settings) = (gate.clone(), text.to_string(), settings.clone());
        talks.begins();
        std::thread::spawn(move || {
            let mut heard = false;
            let mut clip = Vec::new();
            let clip_to = keep.is_some().then_some(&mut clip);
            let done = aloud(&cloud, &gate, &text, (&stop, &volume), &mut heard, clip_to);
            if let Some((clips, name)) = keep.filter(|_| done.is_ok() && !clip.is_empty()) {
                let mut clips = clips.lock().unwrap_or_else(|e| e.into_inner());
                clips.insert(name, clip);
            }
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
                        let start = t!("speech.my_cloud_voice_isnt_answering_so");
                        let text = format!("{}{text}", if first { start } else { "" });
                        if let Some(voice) = Here::best(&settings) {
                            voice.say(&text, &volume, &stop);
                        }
                    }
                }
            }
            talks.ends();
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
        aloud(
            cloud,
            gate,
            text,
            (&self.stop, &self.volume),
            &mut false,
            None,
        )?;
        self.heard.ends();
        *self.health() = Health::default();
        Ok(())
    }

    /// Stop in the middle of a word.
    pub fn hush(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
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
    (stop, volume): (&AtomicBool, &Arc<Volume>),
    heard: &mut bool,
    mut clip: Option<&mut Vec<u8>>,
) -> Result<(), Trouble> {
    let (text, permit) = gate.aloud(HOST, MODEL, text).map_err(Trouble::Other)?;
    let go_on = || !stop.load(Ordering::Relaxed);
    let mut speakers: Option<Speakers> = None;
    cloud.read_aloud(&permit, &text, &mut |sound| {
        if !go_on() {
            return false;
        }
        if !sound.is_empty() {
            if let Some(clip) = clip.as_deref_mut() {
                clip.extend_from_slice(sound);
            }
            // Without speakers there is nothing to hear, and it still counts
            // as an answer.
            if speakers.is_none() {
                speakers = Speakers::open(RATE, Arc::clone(volume));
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

const NO_VOICE: &str =
    "There's no voice on this computer yet. One comes with: sudo apt install espeak-ng";

/// The voice on this computer.
enum Here {
    /// A script that gives the sound of its first argument, to be played at
    /// the right level.
    Sound(String),
    /// Ubuntu's speech service plays by itself, so it can only be told how
    /// loud.
    Service(PathBuf),
}

impl Here {
    /// The best there is: the user's own Piper voice, the plain eSpeak one,
    /// or whatever Ubuntu's speech service has.
    fn best(settings: &VoiceSettings) -> Option<Self> {
        let named = |path: PathBuf| quote(&path.display().to_string());
        if !settings.piper_voice.is_empty() {
            if let Some(piper) = program("piper") {
                let voice = crate::core::paths::expand_home(&settings.piper_voice);
                return Some(Self::Sound(format!(
                    "printf %s \"$1\" | {} --model {} --output_file -",
                    named(piper),
                    named(voice),
                )));
            }
        }
        if let Some(espeak) = program("espeak-ng").or_else(|| program("espeak")) {
            return Some(Self::Sound(format!(
                "exec {} --stdout -- \"$1\"",
                named(espeak)
            )));
        }
        program("spd-say").map(Self::Service)
    }

    /// Say it, and come back when it was said or `stop` is set.
    fn say(&self, text: &str, volume: &Arc<Volume>, stop: &AtomicBool) {
        match self {
            Self::Sound(script) => {
                // The text goes in as an argument and is never part of the
                // script.
                let mut bash = Command::new("bash");
                bash.args(["--noprofile", "--norc", "-c", script, "talkos-voice", text]);
                bash.stdout(Stdio::piped());
                if let Some(child) = start(bash) {
                    play(child, volume, stop);
                }
            }
            Self::Service(spd) => {
                let of_usual = f32::from(volume.get().min(USUAL)) / f32::from(USUAL);
                let how_loud = (of_usual * 200.0) as i32 - 100;
                let mut say = Command::new(spd);
                say.args(["--wait", "-i", &how_loud.to_string(), "--", text]);
                say.stdout(Stdio::null());
                if let Some(child) = start(say) {
                    wait_for(child, stop);
                }
            }
        }
    }
}

fn start(mut command: Command) -> Option<Child> {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().ok()
}

/// Play the sound file that a program writes, while it writes it.
fn play(mut child: Child, volume: &Arc<Volume>, stop: &AtomicBool) {
    let go_on = || !stop.load(Ordering::Relaxed);
    if let Some(mut sound) = child.stdout.take() {
        let speakers = rate_of(&mut sound).and_then(|r| Speakers::open(r, Arc::clone(volume)));
        if let Some(mut speakers) = speakers {
            // About a tenth of a second, so that "be quiet" is at once.
            let mut piece = [0u8; 4096];
            let mut all = false;
            while go_on() {
                match sound.read(&mut piece) {
                    Ok(0) | Err(_) => {
                        all = true;
                        break;
                    }
                    Ok(many) => {
                        if !speakers.play(&piece[..many]) {
                            break;
                        }
                    }
                }
            }
            if all {
                speakers.finish(go_on);
            }
        }
    }
    silence(child);
}

/// Read the start of a sound file, up to where the sound is. `None` when it
/// isn't one channel of 16 bits.
fn rate_of(sound: &mut impl Read) -> Option<u32> {
    let mut start = [0u8; 12];
    sound.read_exact(&mut start).ok()?;
    if !start.starts_with(b"RIFF") {
        return None;
    }
    let mut rate = None;
    loop {
        let mut head = [0u8; 8];
        sound.read_exact(&mut head).ok()?;
        if head.starts_with(b"data") {
            return rate;
        }
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let mut part = vec![0u8; size.min(4096) as usize];
        sound.read_exact(&mut part).ok()?;
        if head.starts_with(b"fmt ") && part.len() >= 16 {
            let plain = part[2..4] == [1, 0] && part[14..16] == [16, 0];
            rate = plain.then(|| u32::from_le_bytes([part[4], part[5], part[6], part[7]]));
        }
    }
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

fn program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// What is said out loud: the first sentence or two, and never code or output.
pub fn out_loud(reply: &Reply) -> String {
    let text = reply.aloud.as_deref().unwrap_or(&reply.text);
    let text = text.split("```").next().unwrap_or_default();
    let mut said = String::new();
    for sentence in text.split_inclusive(['.', '?', '!', '\n']) {
        if !said.is_empty() && said.len() + sentence.len() > LONGEST {
            break;
        }
        said.push_str(sentence);
    }
    let said = super::aloud::aloud(&said);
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
