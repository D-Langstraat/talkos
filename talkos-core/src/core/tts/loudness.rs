// ============================================================================
// File: talkos-core/src/core/tts/loudness.rs
// Module: Loudness of the Voice
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// How loud a voice comes out.
//
//   - The problem: voices arrive at very different levels. The cloud one is
//     far softer than music, eSpeak is louder.
//   - The way: the level of what is really spoken is measured while it comes
//     in, and brought to the same place, that of ordinary music. The setting
//     of the person goes on top.
//   - No crackle: nothing gets past the limiter, so louder never means a
//     sound that is cut off at the top.
//   - How it fits in: Speakers in openai_backend.rs sends every sound through
//     a Leveler: the cloud voice, Piper and eSpeak. The speech service of
//     Ubuntu plays by itself and does not come through here.
//   - dB: a scale where 0 is the loudest there is and everything else is
//     below zero. 6 dB less is half the height of the wave.
//   - Limits: 16-bit sound with one channel.
// ============================================================================

use std::sync::atomic::{AtomicU8, Ordering};

/// As loud as ordinary music.
pub const USUAL: u8 = 70;
/// What one step up or down is.
pub const STEP: u8 = 10;

/// Where speech goes when the setting is at `USUAL`, in dB below full.
const TARGET: f32 = -14.5;
/// What nothing gets louder than, just below full.
const CEILING: f32 = 0.89;
/// Softer than this is a pause or a breath, not speech.
const PAUSE: f32 = -50.0;
/// Speech has loud and soft parts. What is this much below the loud ones
/// doesn't count.
const SOFT: f32 = 12.0;
/// A voice usually comes in at about this, which is what the first word is
/// brought up from.
const EXPECTED: f32 = -26.0;
/// How far a voice may be lifted, or brought down.
const MOST_UP: f32 = 24.0;
/// The other end of that.
const MOST_DOWN: f32 = -18.0;

// ============================================================================
// Public API: The Setting
// ============================================================================

/// The volume of Paco's voice, from 0 to 100. A change is heard while he is
/// talking.
///
/// It is an atomic number, so one thread can change it while another one plays
/// sound, without a lock.
#[derive(Debug)]
pub struct Volume(AtomicU8);

impl Default for Volume {
    /// Returns the volume that a voice has when nobody changed it.
    fn default() -> Self {
        Self(AtomicU8::new(USUAL))
    }
}

impl Volume {
    /// Sets the volume. More than 100 counts as 100.
    pub fn set(&self, percent: u8) {
        self.0.store(percent.min(100), Ordering::Relaxed);
    }

    /// Returns the volume from 0 to 100.
    pub fn get(&self) -> u8 {
        self.0.load(Ordering::Relaxed)
    }
}

// ============================================================================
// Internal Helpers: Numbers for Loudness
// ============================================================================

/// Returns what every sample is multiplied by for a setting from 0 to 100. Ears
/// hear steps in dB, so the setting is turned into dB first.
fn factor(percent: u8) -> f32 {
    if percent == 0 {
        return 0.0;
    }
    let up = f32::from(percent) - f32::from(USUAL);
    // Above the usual the limiter has less and less to give.
    from_db(if up > 0.0 { up * 0.25 } else { up * 0.4 })
}

/// Returns the factor for a change in dB: 0 is 1.0, and 20 is 10.0.
fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Returns the dB for a level between 0 and 1. The 1e-6 is there because
/// silence has no logarithm.
fn to_db(level: f32) -> f32 {
    20.0 * level.max(1e-6).log10()
}

// ============================================================================
// Public API: The Leveler
// ============================================================================

/// Takes a voice in pieces and gives it back at the right level. One of these
/// is for one voice, from its first piece to its last.
pub struct Leveler {
    /// How many samples get looked at together, 10 ms of them.
    block: usize,
    /// Bytes that didn't fill a block yet.
    rest: Vec<u8>,
    /// The levels of what was spoken so far, in dB.
    spoken: Vec<f32>,
    /// What the voice is lifted by now, in dB.
    lift: f32,
    /// One block is held back, so that a peak is known before it comes.
    held: Option<Vec<f32>>,
    /// What the limiter is at.
    limit: f32,
}

impl Leveler {
    /// Returns a leveler for sound with `rate` samples a second.
    pub fn new(rate: u32) -> Self {
        Self {
            block: (rate as usize / 100).max(1),
            rest: Vec::new(),
            spoken: Vec::new(),
            lift: TARGET - EXPECTED,
            held: None,
            limit: 1.0,
        }
    }

    /// Takes the next piece of sound and returns what is ready of it.
    ///
    /// `sound` holds samples of 16 bits, little end first, one channel. It may end
    /// in the middle of a sample. `percent` is the setting. What comes back is up
    /// to two blocks behind, and the rest comes later.
    pub fn take(&mut self, sound: &[u8], percent: u8) -> Vec<u8> {
        self.rest.extend_from_slice(sound);
        let size = self.block * 2;
        // Only whole blocks go on. Dividing and multiplying rounds down to
        // them.
        let whole = self.rest.len() / size * size;
        let ready: Vec<u8> = self.rest.drain(..whole).collect();
        let mut out = Vec::with_capacity(whole);
        for block in ready.chunks(size) {
            self.block(block, percent, &mut out);
        }
        out
    }

    /// Returns the last piece, when no more sound comes.
    pub fn end(&mut self, percent: u8) -> Vec<u8> {
        let mut rest = std::mem::take(&mut self.rest);
        rest.truncate(rest.len() / 2 * 2);
        let mut out = Vec::new();
        if !rest.is_empty() {
            self.block(&rest, percent, &mut out);
        }
        if let Some(held) = self.held.take() {
            self.write(&held, 1.0, &mut out);
        }
        out
    }

    /// Brings one block to the right level, and writes the block before it to
    /// `out`.
    fn block(&mut self, sound: &[u8], percent: u8, out: &mut Vec<u8>) {
        let mut samples: Vec<f32> = sound
            .as_chunks::<2>()
            .0
            .iter()
            // A sample is a number from -32768 to 32767. From here on it is
            // between -1 and 1.
            .map(|two| f32::from(i16::from_le_bytes(*two)) / 32768.0)
            .collect();
        // The mean of the squares is the power of the block. Its root is the
        // level, which is close to how loud it sounds.
        let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
        let before = self.lift;
        self.hear(to_db(power.sqrt()));
        // From the lift before to the one now, so that no step is heard.
        let (from, to) = (from_db(before), from_db(self.lift));
        let (own, many) = (factor(percent), samples.len() as f32);
        for (i, sample) in samples.iter_mut().enumerate() {
            *sample *= (from + (to - from) * i as f32 / many) * own;
        }
        // The block before could not be written until now: only this one says
        // how far the sound has to be down by its end.
        let next = need(&samples);
        if let Some(held) = self.held.replace(samples) {
            self.write(&held, next, out);
        }
    }

    /// Takes in the level of one more block, in dB, and moves the lift toward where
    /// it has to go. A pause changes nothing.
    fn hear(&mut self, level: f32) {
        if level < PAUSE {
            return;
        }
        self.spoken.push(level);
        let loudest = self.spoken.iter().copied().fold(PAUSE, f32::max);
        // The mean is taken of the power and not of the dB, because a mean of
        // dB would give the soft parts too much weight.
        let counted = self.spoken.iter().filter(|l| **l > loudest - SOFT);
        let (sum, many) = counted.fold((0.0, 0.0), |(sum, many), l| {
            (sum + 10f32.powf(l / 10.0), many + 1.0)
        });
        // The first tenths of a second say little.
        // `sure` goes from 0 to 1 over the first blocks. Until then the level
        // is partly the expected one and partly the measured one.
        let sure = (many / 12.0f32).min(1.0);
        let level = 10.0 * (sum / many).log10() * sure + EXPECTED * (1.0 - sure);
        let wanted = (TARGET - level).clamp(MOST_DOWN, MOST_UP);
        // Quickly at first, and hardly at all once it is known.
        self.lift += (wanted - self.lift)
            * match many {
                many if many < 25.0 => 0.3,
                many if many < 60.0 => 0.15,
                _ => 0.03,
            };
    }

    /// Writes a block to `out`, never above the ceiling.
    ///
    /// `next` is what the block after it needs. The sound goes down in time for
    /// that peak, and slowly up again.
    fn write(&mut self, samples: &[f32], next: f32, out: &mut Vec<u8>) {
        let here = need(samples);
        // `from` is the gain at the start of the block and `to` the one at its
        // end. It may only rise by 2 percent in a block, which nobody hears.
        let from = self.limit.min(here);
        let to = here.min(next).min(from * 1.02);
        let many = samples.len() as f32;
        for (i, sample) in samples.iter().enumerate() {
            let gain = from + (to - from) * i as f32 / many;
            let level = (sample * gain).clamp(-CEILING, CEILING);
            out.extend(((level * 32767.0) as i16).to_le_bytes());
        }
        self.limit = to;
    }
}

/// Returns the factor that brings a block below the ceiling, or 1 if it is
/// there already.
fn need(samples: &[f32]) -> f32 {
    let peak = samples.iter().fold(0f32, |peak, s| peak.max(s.abs()));
    if peak > CEILING {
        CEILING / peak
    } else {
        1.0
    }
}

// ============================================================================
// Public API: Measuring
// ============================================================================

/// Returns the level of what is spoken in a sound, in dB below full. For
/// looking at what came out. Pauses do not count, as in the leveler.
pub fn level_of(sound: &[u8], rate: u32) -> f32 {
    let mut ears = Leveler::new(rate);
    let size = ears.block * 2;
    for block in sound.chunks_exact(size) {
        let power = block
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| (f32::from(i16::from_le_bytes(*two)) / 32768.0).powi(2))
            .sum::<f32>()
            / ears.block as f32;
        let level = to_db(power.sqrt());
        if level > PAUSE {
            ears.spoken.push(level);
        }
    }
    let loudest = ears.spoken.iter().copied().fold(PAUSE, f32::max);
    let counted: Vec<f32> = ears
        .spoken
        .iter()
        .filter(|l| **l > loudest - SOFT)
        .map(|l| 10f32.powf(l / 10.0))
        .collect();
    10.0 * (counted.iter().sum::<f32>() / counted.len().max(1) as f32).log10()
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 24_000;

    /// Returns something like speech: syllables with a sharp start, and pauses.
    /// `level` is how loud, up to 1, and `seconds` how long.
    fn voice(level: f32, seconds: usize) -> Vec<u8> {
        let mut sound = Vec::new();
        for i in 0..RATE as usize * seconds {
            let time = i as f32 / RATE as f32;
            let syllable = (time * 4.0).fract();
            let shape = if syllable < 0.7 {
                (-syllable * 3.0).exp()
            } else {
                0.0
            };
            let tone = (time * 140.0 * std::f32::consts::TAU).sin().powi(5)
                + 0.3 * (time * 1900.0 * std::f32::consts::TAU).sin();
            sound.extend(((tone * shape * level * 32767.0) as i16).to_le_bytes());
        }
        sound
    }

    /// Returns the sound after it went through a leveler at this setting.
    fn leveled(sound: &[u8], percent: u8) -> Vec<u8> {
        let mut leveler = Leveler::new(RATE);
        // In odd pieces, as they come over the internet.
        let mut out: Vec<u8> = sound
            .chunks(777)
            .flat_map(|piece| leveler.take(piece, percent))
            .collect();
        out.extend(leveler.end(percent));
        out
    }

    /// Returns the highest point of the sound, from 0 to 1.
    fn peak(sound: &[u8]) -> f32 {
        sound
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| f32::from(i16::from_le_bytes(*two).unsigned_abs()) / 32768.0)
            .fold(0.0, f32::max)
    }

    /// Voices of very different levels end up close to the target, and nothing
    /// is above the ceiling.
    #[test]
    fn a_soft_voice_and_a_loud_one_come_out_the_same() {
        for level in [0.03, 0.1, 0.3, 0.7] {
            let sound = voice(level, 6);
            let out = leveled(&sound, USUAL);
            assert_eq!(out.len(), sound.len());
            // The first second is where it still finds out.
            let level = level_of(&out[RATE as usize * 2..], RATE);
            assert!((level - TARGET).abs() < 2.5, "{level}");
            assert!(peak(&out) <= CEILING + 0.01);
        }
    }

    /// A higher setting is always louder, the ceiling holds at every one, and 0
    /// is silence.
    #[test]
    fn the_setting_is_heard_and_never_crackles() {
        let sound = voice(0.1, 6);
        let mut last = -90.0;
        for percent in [20, 40, 70, 100] {
            let out = leveled(&sound, percent);
            let level = level_of(&out[RATE as usize * 2..], RATE);
            assert!(level > last + 1.0, "{percent}: {level} after {last}");
            assert!(peak(&out) <= CEILING + 0.01, "{percent}");
            last = level;
        }
        assert_eq!(peak(&leveled(&sound, 0)), 0.0);
    }

    /// The soft noise in a pause is not lifted to where it can be heard.
    #[test]
    fn a_pause_stays_a_pause() {
        let mut sound = voice(0.1, 2);
        sound.extend((0..RATE).flat_map(|i| (((i % 7) as i16) - 3).to_le_bytes()));
        let out = leveled(&sound, USUAL);
        assert!(peak(&out[out.len() - RATE as usize..]) < 0.01);
    }
}

// END OF FILE
