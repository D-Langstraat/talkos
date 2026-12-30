// ============================================================================
// File: talkos-core/src/core/assistant/in_use.rs
// Module: Camera and Microphone (assistant)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Which app has the camera or the microphone right now.
//
//   - Asked at the source each time: the sound system (PipeWire) for the
//     microphone, and for the camera also whoever holds it open.
//   - Limit: nothing is kept about it, so a question about yesterday gets
//     that as an answer.
// ============================================================================

use super::engine::Assistant;
use super::everyday::together;
use super::reply::Reply;
use crate::t;
use serde_json::Value;

/// What someone asks about. Both can be true at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Wish {
    camera: bool,
    mic: bool,
    /// About earlier, not about now.
    earlier: bool,
}

/// Reads a question about who uses the camera or the microphone. None for
/// everything else, also for orders like "open the camera".
pub(super) fn understand(text: &str) -> Option<Wish> {
    let low = text.to_lowercase().replace(['\'', '’'], "");
    let words: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |any: &[&str]| words.iter().any(|w| any.contains(w));
    if words.is_empty() || words.len() > 14 {
        return None;
    }
    let camera = has(&["camera", "webcam", "cam", "cameras"]);
    let mic = has(&["mic", "microphone", "mics", "mike"])
        || has(&["listening"]) && !has(&["you", "to", "music"]);
    if !camera && !mic {
        return None;
    }
    let asks = [
        "is", "are", "what", "whats", "which", "who", "whos", "has", "does", "did", "show", "any",
        "anything", "anyone",
    ];
    if !asks.contains(&words[0]) {
        return None;
    }
    let used = has(&[
        "using",
        "used",
        "use",
        "uses",
        "access",
        "accessing",
        "accessed",
        "has",
        "have",
        "open",
        "opened",
        "recording",
        "recorded",
        "watching",
        "listening",
        "listened",
        "hearing",
        "on",
        "active",
        "running",
        "watched",
        "turned",
    ]);
    // His own button and his own ears have their own answer.
    let his = has(&["you", "your", "paco", "talkos", "button", "icon"]);
    // "Is the mic on" is about Paco's own microphone, as long as nothing says
    // that apps are meant.
    let on_the_mic = mic && !camera && has(&["on"]) && !has(&["using", "right", "now", "app"]);
    if !used || his || on_the_mic {
        return None;
    }
    let earlier = has(&[
        "used",
        "yesterday",
        "today",
        "earlier",
        "recorded",
        "opened",
        "accessed",
        "watched",
        "listened",
        "last",
        "ever",
        "did",
        "been",
    ]) && !has(&["being", "now", "currently"]);
    Some(Wish {
        camera,
        mic,
        earlier,
    })
}

/// Returns the names of the programs that record, sorted, each one once.
///
/// `dump` is what `pw-dump` printed, as JSON, and `class` is the kind of
/// recording: sound or picture. Recording the computer's own sound isn't the
/// microphone, so that is left out.
fn who_records(dump: &str, class: &str) -> Vec<String> {
    let all: Value = serde_json::from_str(dump).unwrap_or_default();
    let mut names = Vec::new();
    for one in all.as_array().into_iter().flatten() {
        let about = &one["info"]["props"];
        // The mark comes as true or as the text "true", depending on the
        // program.
        let own_sound = match &about["stream.capture.sink"] {
            Value::Bool(yes) => *yes,
            Value::String(yes) => yes == "true",
            _ => false,
        };
        if about["media.class"] != class || own_sound {
            continue;
        }
        let name = ["application.name", "node.name"]
            .iter()
            .find_map(|key| about[*key].as_str());
        names.extend(name.map(str::to_string));
    }
    names.sort();
    names.dedup();
    names
}

impl Assistant {
    /// Looks now and returns the answer, with a button to mute when something
    /// uses the microphone.
    pub(super) fn who_uses(&self, wish: Wish) -> Reply {
        let dump = self
            .look_up("pw-dump --no-colors 2>/dev/null || pw-dump")
            .stdout;
        let mut lines = Vec::new();
        let mut any = false;
        if wish.camera {
            let there = self.look_up("ls /dev/video* 2>/dev/null").stdout;
            let mut who = who_records(&dump, "Stream/Input/Video");
            // Apps that open the camera themselves, without the sound system. The
            // sound system holds it for others, so it is no app of its own.
            let hold = self.look_up(
                "for pid in $(fuser /dev/video* 2>/dev/null); do cat /proc/$pid/comm; done | sort -u",
            );
            let sound = ["pipewire", "wireplumber"];
            who.extend(
                hold.stdout
                    .lines()
                    .map(str::trim)
                    .filter(|name| !name.is_empty() && !sound.contains(name))
                    .map(str::to_string),
            );
            who.dedup_by_key(|name| name.to_lowercase());
            any |= !who.is_empty();
            lines.push(match who.as_slice() {
                [] if there.trim().is_empty() => t!("in_use.no_camera").to_string(),
                [] => t!("in_use.camera_free").to_string(),
                some => t!("in_use.camera", who = together(some)),
            });
        }
        if wish.mic {
            let who = who_records(&dump, "Stream/Input/Audio");
            any |= !who.is_empty();
            lines.push(match who.as_slice() {
                [] => t!("in_use.mic_free").to_string(),
                some => t!("in_use.mic", who = together(some)),
            });
        }
        if wish.earlier {
            lines.push(t!("in_use.only_now").to_string());
        }
        let reply = Reply::say(lines.join(" "));
        match any && wish.mic {
            true => reply.choice(t!("in_use.mute"), "mute my microphone"),
            false => reply,
        }
    }
}

// ============================================================================
// Testing
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Proves that questions about others are read, and that orders and
    /// questions about Paco's own ears are not.
    #[test]
    fn asking_who_watches_or_listens() {
        let wish = |camera, mic, earlier| {
            Some(Wish {
                camera,
                mic,
                earlier,
            })
        };
        for (text, wanted) in [
            ("is my camera on?", wish(true, false, false)),
            (
                "which app is using my microphone?",
                wish(false, true, false),
            ),
            (
                "is anyone watching me through the webcam",
                wish(true, false, false),
            ),
            (
                "what's using the camera and mic right now",
                wish(true, true, false),
            ),
            ("did anything use my camera today", wish(true, false, true)),
            ("has any app used the mic", wish(false, true, true)),
            ("is anything listening", wish(false, true, false)),
            ("is the mic on", None),
            ("are you listening", None),
            ("open the camera", None),
            ("turn off the camera", None),
            ("mute my microphone", None),
            ("which camera should I buy", None),
            ("does this laptop have a camera button", None),
        ] {
            assert_eq!(understand(text), wanted, "{text}");
        }
    }

    /// Proves that a recorder of the computer's own sound is left out, and that
    /// text that is no JSON gives nothing.
    #[test]
    fn a_recorder_of_the_computers_own_sound_is_not_listening() {
        let dump = r#"[
            {"info": {"props": {"media.class": "Audio/Sink", "node.name": "speakers"}}},
            {"info": {"props": {"media.class": "Stream/Input/Audio", "application.name": "Calls"}}},
            {"info": {"props": {"media.class": "Stream/Input/Audio", "application.name": "Recorder",
                "stream.capture.sink": true}}},
            {"info": null}
        ]"#;
        assert_eq!(who_records(dump, "Stream/Input/Audio"), ["Calls"]);
        assert!(who_records("not that", "Stream/Input/Audio").is_empty());
    }
}

// END OF FILE
