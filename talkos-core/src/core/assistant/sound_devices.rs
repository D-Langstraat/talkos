//! "Play the sound through the headphones", "use the USB microphone": which of
//! the devices that are there the sound goes to, and which one listens.

use super::again::CHATTER;
use super::engine::{Assistant, OnProgress, Session};
use super::reply::Reply;
use crate::core::exec::plan::{Plan, Undo};
use crate::t;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Wish {
    /// Where it comes out, and not where it goes in.
    out: bool,
    /// What they call the device. Empty for "which ones are there".
    name: Vec<String>,
}

/// What such a device is called when nothing else says that sound is meant.
const OUT: &[&str] = &[
    "headphones",
    "headphone",
    "headset",
    "earphones",
    "earbuds",
    "speakers",
    "speaker",
    "hdmi",
    "soundbar",
    "airpods",
];
const MIC: &[&str] = &["microphone", "microphones", "mic", "mics"];
const SOUND: &[&str] = &["sound", "audio", "sounds"];
const DEVICES: &[&str] = &["device", "devices", "output", "outputs", "input", "inputs"];
const VERBS: &[&str] = &[
    "use", "switch", "play", "send", "put", "move", "route", "change", "set", "pick", "choose",
    "select", "record", "output", "direct", "have", "make", "listen", "hear",
];
const TOWARDS: &[&str] = &[
    "through", "thru", "to", "on", "over", "via", "from", "with", "out",
];

pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
        .filter(|w| !w.is_empty() && !CHATTER.contains(w))
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let out = !has(MIC) && !has(&["input", "inputs"]);
    // "Which sound outputs are there", "list my microphones".
    let lists = ["which", "what", "list", "show"].contains(&words[0]);
    let plural = has(&["devices", "outputs", "inputs", "microphones", "mics"]);
    if lists && plural && (has(SOUND) || has(MIC)) {
        let name = Vec::new();
        return Some(Wish { out, name });
    }
    // Louder and quieter, on and off, and the icon in the bar are others.
    let others = [
        "volume", "louder", "quieter", "loud", "quiet", "up", "down", "off", "mute", "unmute",
        "icon", "bar", "button", "corner", "left", "right", "percent", "test", "when", "if",
        "every", "until", "why", "how", "what", "which", "is", "are", "does", "did", "should",
        "don't", "dont", "not", "never", "song", "songs", "music", "album", "playlist", "video",
        "film", "movie", "theme", "alert", "effects", "call", "zoom",
    ];
    // More than one part, or a wish told as a story, is for who reads it whole.
    let in_parts = low.contains([',', ';', ':']) || low.trim_end_matches('.').contains(". ");
    if has(&others) || in_parts || !VERBS.contains(&words[0]) {
        return None;
    }
    let small = [
        "the", "my", "a", "an", "this", "that", "those", "these", "of", "for", "as", "one", "ones",
    ];
    let named = |from: &[&str]| -> Vec<String> {
        let says_what = |w: &&&str| {
            !small.contains(*w)
                && ![SOUND, MIC, DEVICES, VERBS, TOWARDS]
                    .iter()
                    .any(|all| all.contains(*w))
        };
        from.iter()
            .filter(says_what)
            .map(|w| (*w).to_string())
            .collect()
    };
    let name = if out {
        if has(SOUND) || has(&["output"]) {
            // What stands behind the sound says where to: "send the audio to
            // the TV". "Use the headphones for sound" has it before.
            let at = words
                .iter()
                .position(|w| SOUND.contains(w) || *w == "output")?;
            let behind = named(&words[at + 1..]);
            let goes = words[at + 1..].iter().any(|w| TOWARDS.contains(w));
            match (goes && !behind.is_empty(), words[0] == "use") {
                (true, _) => behind,
                (false, true) => named(&words[..at]),
                _ => return None,
            }
        } else {
            // "Switch to the headphones" and not a word more.
            let name = named(&words);
            let device = |w: &String| OUT.contains(&w.as_str());
            let around = |w: &String| {
                device(w)
                    || [
                        "usb",
                        "bluetooth",
                        "built-in",
                        "laptop",
                        "monitor",
                        "tv",
                        "external",
                    ]
                    .contains(&w.as_str())
            };
            let switches = has(&["use", "switch", "change"]);
            if !switches || !name.iter().any(device) || !name.iter().all(around) {
                return None;
            }
            name
        }
    } else {
        named(&words)
    };
    (!name.is_empty() && name.len() <= 4).then_some(Wish { out, name })
}

/// One of the devices that are there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Device {
    id: u32,
    name: String,
    /// The one in use.
    now: bool,
}

/// `wpctl status` lists them under "Sinks:" and "Sources:", each like
/// " │  *   49. Built-in Audio Analog Stereo   [vol: 0.40]".
fn there(status: &str, out: bool) -> Vec<Device> {
    let wanted = if out { "Sinks:" } else { "Sources:" };
    let mut all = Vec::new();
    let (mut audio, mut here) = (false, false);
    for line in status.lines() {
        if !line.starts_with([' ', '\u{2502}', '\u{251c}', '\u{2514}']) && !line.is_empty() {
            audio = line.trim() == "Audio";
        }
        let bare = line.trim_start_matches([' ', '\u{2502}', '\u{251c}', '\u{2514}', '\u{2500}']);
        if bare.trim_end().ends_with(':') {
            here = audio && bare.trim_end() == wanted;
            continue;
        }
        if !here {
            continue;
        }
        let now = bare.starts_with('*');
        let bare = bare.trim_start_matches('*').trim();
        let Some((id, name)) = bare.split_once(". ") else {
            continue;
        };
        let name = name.split("[vol").next().unwrap_or(name).trim().to_string();
        if let Ok(id) = id.parse() {
            all.push(Device { id, name, now });
        }
    }
    all
}

/// The devices that fit what they called it best.
fn fitting<'a>(all: &'a [Device], name: &[String]) -> Vec<&'a Device> {
    // The same thing, the way drivers write it.
    const SAME: &[(&str, &[&str])] = &[
        ("headphones", &["headphone", "headset"]),
        ("headphone", &["headphone", "headset"]),
        ("earphones", &["headphone", "headset"]),
        ("earbuds", &["headphone", "headset", "buds"]),
        ("headset", &["headset", "headphone"]),
        ("speakers", &["speaker", "built-in", "analog"]),
        ("speaker", &["speaker", "built-in", "analog"]),
        ("laptop", &["built-in"]),
        ("internal", &["built-in"]),
        ("tv", &["tv", "hdmi", "displayport"]),
        ("monitor", &["monitor", "hdmi", "displayport"]),
        ("screen", &["hdmi", "displayport"]),
    ];
    let points = |device: &Device| -> usize {
        let low = device.name.to_lowercase();
        // "One" is not in "microphone": a word begins where a word begins.
        let says = |word: &str| {
            let mut at = low.match_indices(word);
            at.any(|(i, _)| !low[..i].ends_with(char::is_alphanumeric))
        };
        let hits = |word: &String| {
            let same = SAME.iter().find(|(say, _)| say == word);
            let ways = same.map_or(&[][..], |(_, ways)| ways);
            // The first way is the nearest one.
            let nth = ways.iter().position(|way| says(way));
            match (says(word), nth) {
                (true, _) | (_, Some(0)) => 3,
                (_, Some(_)) => 1,
                _ => 0,
            }
        };
        name.iter().map(hits).sum()
    };
    let best = all.iter().map(points).max().unwrap_or_default();
    let fits = all
        .iter()
        .filter(|device| best > 0 && points(device) == best);
    fits.collect()
}

fn asks_for(out: bool, device: &Device) -> String {
    match out {
        true => format!("play the sound through {}", device.name),
        false => format!("use the microphone {}", device.name),
    }
}

impl Assistant {
    pub(super) fn sound_device(
        &mut self,
        session: &mut Session,
        wish: &Wish,
        progress: OnProgress,
    ) -> Reply {
        let status = self.look_up("wpctl status").stdout;
        let all = there(&status, wish.out);
        let Some(first) = all.first() else {
            return Reply::sorry(match wish.out {
                true => t!("sound_devices.no_way_out"),
                false => t!("sound_devices.no_mic"),
            });
        };
        let now = all.iter().find(|device| device.now);
        let fits = match all.len() {
            // Nothing to choose, whatever they call it.
            1 if !wish.name.is_empty() => {
                return Reply::say(t!("sound_devices.only_one", name = first.name));
            }
            _ => fitting(&all, &wish.name),
        };
        let [device] = fits[..] else {
            let asked = match (wish.name.is_empty(), wish.out) {
                (true, true) => t!("sound_devices.these_play").to_string(),
                (true, false) => t!("sound_devices.these_listen").to_string(),
                _ => t!("sound_devices.which_one", name = wish.name.join(" ")),
            };
            let others = all.iter().filter(|device| !device.now);
            let mut reply = Reply::say(asked);
            if let Some(now) = now {
                reply.text.push(' ');
                reply
                    .text
                    .push_str(&t!("sound_devices.now", name = now.name));
            }
            for device in others {
                reply = reply.choice(device.name.as_str(), asks_for(wish.out, device));
            }
            return reply;
        };
        if device.now {
            return Reply::say(t!("sound_devices.is_that_already", name = device.name));
        }
        let set = |device: &Device| format!("wpctl set-default {}", device.id);
        let mut plan = Plan::new(
            t!("sound_devices.let_me", name = device.name),
            vec![set(device)],
        );
        plan.undo = now.map(|before| Undo {
            done: match wish.out {
                true => t!("sound_devices.plays", name = device.name),
                false => t!("sound_devices.listens", name = device.name),
            },
            commands: vec![set(before)],
        });
        self.propose(session, plan, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "PipeWire 'pipewire-0' [1.6.2, kim@desk, cookie:1]
 \u{2514}\u{2500} Clients:
        33. WirePlumber

Audio
 \u{251c}\u{2500} Devices:
 \u{2502}      41. Built-in Audio                      [alsa]
 \u{2502}
 \u{251c}\u{2500} Sinks:
 \u{2502}  *   49. Built-in Audio Analog Stereo        [vol: 0.40]
 \u{2502}      52. HDMI / DisplayPort 1 Output         [vol: 1.00]
 \u{2502}      60. Oak Audio USB Headphones            [vol: 0.80]
 \u{2502}
 \u{251c}\u{2500} Sources:
 \u{2502}  *   50. Built-in Audio Analog Stereo        [vol: 1.00]
 \u{2502}      61. Finch USB Microphone                [vol: 1.00]
 \u{2502}
 \u{2514}\u{2500} Streams:

Video
 \u{251c}\u{2500} Sources:
 \u{2502}  *   70. Webcam (V4L2)
";

    #[test]
    fn what_is_there_is_read() {
        let names =
            |out| -> Vec<String> { there(STATUS, out).into_iter().map(|one| one.name).collect() };
        assert_eq!(names(true).len(), 3);
        assert_eq!(
            names(false),
            ["Built-in Audio Analog Stereo", "Finch USB Microphone"]
        );
        assert!(there(STATUS, true)[0].now);
    }

    #[test]
    fn what_they_call_it_finds_it() {
        for (text, id) in [
            ("play the sound through the headphones", 60),
            ("send the audio to my tv", 52),
            ("switch to the speakers", 49),
            ("use the usb headphones for sound", 60),
            ("use the usb microphone", 61),
            ("switch the mic to the built-in one", 50),
            ("play the sound through HDMI / DisplayPort 1 Output", 52),
        ] {
            let wish = understand(text).unwrap_or_else(|| panic!("{text}"));
            let all = there(STATUS, wish.out);
            let ids: Vec<u32> = fitting(&all, &wish.name).iter().map(|one| one.id).collect();
            assert_eq!(ids, [id], "{text}");
        }
        let which = understand("which sound outputs are there").unwrap();
        assert!(which.out && which.name.is_empty());
    }

    #[test]
    fn other_wishes_about_sound_are_left_alone() {
        for text in [
            "turn the sound off",
            "put the sound icon on the left",
            "set the volume to 40",
            "play the sound of rain",
            "mute my microphone",
            "play something on the speakers",
            "which headphones should i buy",
            "why is there no sound from my headphones",
            "switch to the web desktop",
            "use the big font",
        ] {
            assert_eq!(understand(text), None, "{text}");
        }
    }
}
