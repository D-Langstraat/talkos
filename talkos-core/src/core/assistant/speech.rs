// ============================================================================
// File: talkos-core/src/core/assistant/speech.rs
// Module: The Spoken Voice
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Says Paco's answers out loud.
//
//   - Off until asked for, because most people read faster.
//   - The text is always there first. Speech follows in the background, says
//     the short version (`out_loud`), and stops at once when told to.
//   - Two kinds of voices: one in the cloud, and one on this computer (Piper,
//     eSpeak, or Ubuntu's speech service). When the cloud doesn't answer, the
//     voice here says it.
//   - What goes to the cloud passes `Gate` first, which writes it down.
//   - Each answer is said by a thread of its own, so nobody waits for it.
//     Only `try_out` waits until it is over.
// ============================================================================

use super::gate::Gate;
use super::reply::Reply;
use crate::core::exec::plan::quote;
use crate::core::settings::VoiceSettings;
use crate::core::tts::loudness::{Volume, USUAL};
use crate::core::tts::openai_backend::{CloudVoice, Speakers, Trouble, HOST, MODEL, RATE};
use crate::t;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The most bytes that are said out loud, which is about fifteen seconds of
/// speech.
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

/// How long nobody asks the cloud voice for anything.
#[derive(Clone, Copy, PartialEq)]
enum Rest {
    /// The internet was the trouble, so another try is worth it after this
    /// time.
    Until(Instant),
    /// The key or the account was the trouble. Trying again by itself would get
    /// the same answer.
    UntilTurnedOn,
}

// ============================================================================
// Initialization
// ============================================================================

/// Whether he talks, and until when he did.
#[derive(Default)]
struct Heard {
    now: AtomicBool,
    until: Mutex<Option<Instant>>,
}

impl Heard {
    /// Notes that he starts to talk.
    fn begins(&self) {
        self.now.store(true, Ordering::Relaxed);
    }

    /// Notes that he stopped talking, and when.
    fn ends(&self) {
        self.now.store(false, Ordering::Relaxed);
        *self.until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
}

/// The sound that the cloud voice made for trying out its volume, by the name
/// of the voice and the words. It is kept so that the same few words aren't
/// paid for again.
type Clips = Arc<Mutex<HashMap<(String, String), Vec<u8>>>>;

/// Says things out loud, one at a time. There is one of these for the whole
/// assistant.
///
/// `Arc` lets the thread that talks share these fields with the assistant.
#[derive(Default)]
pub struct Speaker {
    /// Set to stop what is being said.
    stop: Arc<AtomicBool>,
    health: Arc<Mutex<Health>>,
    volume: Arc<Volume>,
    heard: Arc<Heard>,
    clips: Clips,
}

// ============================================================================
// Public API
// ============================================================================

impl Speaker {
    /// Says a word or two at the volume that was just set, to hear how loud it
    /// is. `cloud` is the cloud voice when that one is in use.
    ///
    /// What the cloud voice said once for this is kept and played again.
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

    /// Starts to say `text` with the voice on this computer, in place of
    /// whatever was being said. Returns an error when there is no voice.
    pub fn say(&mut self, text: &str, settings: &VoiceSettings) -> Result<(), String> {
        self.hush();
        let voice = Here::best(settings).ok_or(NO_VOICE)?;
        // A new flag for the new words. The old thread keeps the old one, which
        // `hush` has just set, so it stops and these words go on.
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

    /// Sets the volume of his voice, in percent. It is heard at once, also in
    /// the middle of a word.
    pub fn set_volume(&self, percent: u8) {
        self.volume.set(percent);
    }

    /// Starts to say `text` with the cloud voice. When that doesn't work, or
    /// didn't a moment ago, the voice here says it.
    ///
    /// `gate` lets the text out and writes that down. `keep` is where the sound
    /// goes when it should be kept for the next time, with its name there.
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
                // It works, so everything about an earlier trouble is
                // forgotten.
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
                    // Lets others at it again, because talking takes a while.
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

    /// Returns how the cloud voice is doing, locked for as long as the result
    /// is used. A lock that a crashed thread left behind is taken anyway.
    fn health(&self) -> std::sync::MutexGuard<'_, Health> {
        self.health.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns what went wrong with the cloud voice, once for each trouble.
    pub fn trouble(&self) -> Option<Trouble> {
        self.health().trouble.take()
    }

    /// Says something with the cloud voice and waits until it is over. Returns
    /// what went wrong, if something did. A success ends any rest.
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

    /// Stops in the middle of a word. Without anything being said, nothing
    /// happens.
    pub fn hush(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Speaker {
    /// Stops talking when the assistant goes away.
    fn drop(&mut self) {
        self.hush();
    }
}

// ============================================================================
// Internal Helpers: The Cloud Voice
// ============================================================================

/// Says `text` with the cloud voice, and returns when it was heard.
///
/// The text is written to the ledger, sent, and played as the sound comes in.
/// `heard` becomes true as soon as something was played, so that the caller
/// knows after an error whether to start over. `clip` gets a copy of the
/// sound, when there is one.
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

// ============================================================================
// Internal Helpers: The Voice Here
// ============================================================================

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
    ///
    /// Returns None when there is none of them.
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
            // The text comes in as `$1`, and `--` before it keeps a text that
            // begins with a dash from being read as an option.
            return Some(Self::Sound(format!(
                "exec {} --stdout -- \"$1\"",
                named(espeak)
            )));
        }
        program("spd-say").map(Self::Service)
    }

    /// Says `text` and returns when it was said, or when `stop` is set.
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
                // The speech service takes a loudness from -100 to 100. The
                // usual volume is as loud as it goes, and more than that isn't
                // possible.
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

/// Starts a program without input and without its errors, or returns None when
/// that fails.
///
/// It gets a process group of its own. That way `silence` can stop it together
/// with everything that it started.
fn start(mut command: Command) -> Option<Child> {
    command.stdin(Stdio::null()).stderr(Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn().ok()
}

/// Plays the sound file that a program writes, while it writes it. Returns
/// when all of it was heard or `stop` is set, and the program is gone.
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

/// Reads the start of a sound file (WAV), up to where the sound is, and
/// returns how many samples a second it has. Returns None when it isn't one
/// channel of 16 bits.
///
/// Such a file is made of parts, each with a name of four letters and its
/// size. "fmt " says how the sound is stored, and "data" is the sound.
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
            // Byte 2 is the number of channels after the kind of file, and byte
            // 14 the number of bits.
            let plain = part[2..4] == [1, 0] && part[14..16] == [16, 0];
            rate = plain.then(|| u32::from_le_bytes([part[4], part[5], part[6], part[7]]));
        }
    }
}

/// Waits until a program has ended, and stops it when `stop` is set.
fn wait_for(mut child: Child, stop: &AtomicBool) {
    while matches!(child.try_wait(), Ok(None)) {
        if stop.load(Ordering::Relaxed) {
            return silence(child);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Stops a program that still talks, and waits until it is gone.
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
    // Without this it would stay in the list of processes after its end.
    let _ = child.wait();
}

/// Returns the path of a program, or None when it isn't in one of the folders
/// of PATH.
fn program(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// Returns what is said out loud of a reply: the first sentence or two, and
/// never code or output.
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

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// A long reply is cut, code is left out, and so are the signs for bold
    /// text and the details.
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

    /// Stopping when nothing is said does no harm.
    #[test]
    fn hushing_silence_is_fine() {
        Speaker::default().hush();
    }
}

// END OF FILE
